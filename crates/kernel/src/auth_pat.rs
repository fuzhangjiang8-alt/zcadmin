//! 个人访问令牌（PAT）与应用凭据（AppCredential）解析（控制单文件 ≤ 300 行）。
//!
//! 关键安全约束：
//! - 统一提取 `ClientMeta` 可信来源 IP 与 `User-Agent` 注入 `CurrentUser`，保障开放 API 审计溯源完整；
//! - `last_used_at` 采用 60 秒节流条件更新，避免高并发只读调用在单凭据行上产生排他锁争用；
//! - 应用凭据可选 HMAC 签名校验委托给 `auth_pat_hmac`。

use axum::http::{header, request::Parts};
use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::auth_identity::{load_data_scope, load_permissions, scope_matches};
use crate::auth_pat_hmac::verify_optional_hmac;
use crate::error::AppError;
use crate::state::AppState;
use crate::tenant::TenantTx;

type ApiTokenRow = (
    Uuid,
    String,
    Option<Uuid>,
    String,
    bool,
    Vec<String>,
    bool,
    DateTime<Utc>,
);

/// 从请求上下文提取可信客户端 IP 与 User-Agent，供审计日志溯源。
fn request_meta(parts: &Parts) -> (Option<String>, Option<String>) {
    let ip = parts
        .extensions
        .get::<crate::client_ip::ClientMeta>()
        .and_then(|meta| meta.ip.clone());
    let ua = parts
        .headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.chars().take(512).collect::<String>())
        .filter(|s| !s.is_empty());
    (ip, ua)
}

/// 解析个人访问令牌（`zc.{tenant}.{secret}`）为当前用户。
pub(crate) async fn resolve_api_token(
    state: &AppState,
    token: &str,
    parts: &Parts,
) -> Result<CurrentUser, AppError> {
    let mut iter = token.split('.');
    if iter.next() != Some("zc") {
        return Err(AppError::Unauthorized);
    }
    let tenant_id = iter
        .next()
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or(AppError::Unauthorized)?;
    let secret = iter.next().ok_or(AppError::Unauthorized)?;
    if secret.is_empty() || iter.next().is_some() {
        return Err(AppError::Unauthorized);
    }
    let hash = hash_api_token(token);
    let mut tx = TenantTx::begin_tenant(&state.db, tenant_id).await?;
    let row: Option<ApiTokenRow> = sqlx::query_as(
        r#"
        SELECT u.id, u.username, u.dept_id, u.status, u.is_super, t.scopes,
               u.must_change_password, t.created_at
        FROM sys.sys_api_token t
        JOIN sys.sys_user u ON u.id = t.user_id
        JOIN sys.sys_tenant tn ON tn.id = t.tenant_id
        WHERE t.tenant_id = $1 AND t.token_hash = $2
          AND t.revoked_at IS NULL
          AND (t.expires_at IS NULL OR t.expires_at > now())
          AND u.deleted_at IS NULL
          AND tn.status = 'active' AND tn.deleted_at IS NULL
        "#,
    )
    .bind(tenant_id)
    .bind(&hash)
    .fetch_optional(&mut *tx)
    .await?;
    let (user_id, username, dept_id, status, is_super, scopes, must_change, token_created_at) =
        row.ok_or(AppError::Unauthorized)?;
    if status != "active" {
        return Err(AppError::Unauthorized);
    }
    let permissions = resolve_effective_perms(&mut tx, user_id, is_super, &scopes).await?;
    let data_scope = if is_super {
        "all".to_string()
    } else {
        load_data_scope(&mut tx, user_id).await?
    };
    sqlx::query(
        "UPDATE sys.sys_api_token SET last_used_at = now()
         WHERE tenant_id = $1 AND token_hash = $2
           AND (last_used_at IS NULL OR last_used_at < now() - interval '60 seconds')",
    )
    .bind(tenant_id)
    .bind(&hash)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let (ip, user_agent) = request_meta(parts);
    Ok(CurrentUser {
        user_id,
        tenant_id,
        dept_id,
        data_scope,
        username,
        permissions,
        session_id: None,
        must_change_password: must_change,
        authenticated_at: token_created_at,
        stepped_up_at: None,
        ip,
        user_agent,
    })
}

/// 解析应用凭据（`zcapp.{tenant}.{app_id}.{secret}`）。
pub(crate) async fn resolve_app_credential(
    state: &AppState,
    token: &str,
    parts: &Parts,
) -> Result<CurrentUser, AppError> {
    let mut iter = token.split('.');
    if iter.next() != Some("zcapp") {
        return Err(AppError::Unauthorized);
    }
    let tenant_id = iter
        .next()
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or(AppError::Unauthorized)?;
    let app_id = iter.next().ok_or(AppError::Unauthorized)?;
    let secret = iter.next().ok_or(AppError::Unauthorized)?;
    if app_id.is_empty() || secret.is_empty() || iter.next().is_some() {
        return Err(AppError::Unauthorized);
    }
    type Row = (
        Uuid,
        String,
        Vec<String>,
        DateTime<Utc>,
        String,
        Option<Uuid>,
        String,
        bool,
        bool,
    );
    let hash = hash_api_token(token);
    let mut tx = TenantTx::begin_tenant(&state.db, tenant_id).await?;
    let row: Option<Row> = sqlx::query_as(
        r#"
        SELECT c.user_id, c.secret_enc, c.scopes, c.created_at,
               u.username, u.dept_id, u.status, u.is_super, u.must_change_password
        FROM sys.sys_app_credential c
        JOIN sys.sys_user u ON u.id = c.user_id
        JOIN sys.sys_tenant tn ON tn.id = c.tenant_id
        WHERE c.tenant_id = $1 AND c.app_id = $2 AND c.secret_hash = $3
          AND c.enabled AND c.deleted_at IS NULL
          AND (c.expires_at IS NULL OR c.expires_at > now())
          AND u.deleted_at IS NULL
          AND tn.status = 'active' AND tn.deleted_at IS NULL
        "#,
    )
    .bind(tenant_id)
    .bind(app_id)
    .bind(&hash)
    .fetch_optional(&mut *tx)
    .await?;
    let (user_id, secret_enc, scopes, created_at, username, dept_id, status, is_super, must_change) =
        row.ok_or(AppError::Unauthorized)?;
    if status != "active" {
        return Err(AppError::Unauthorized);
    }
    // 应用凭据一律不得绑定超级管理员（新建/轮换已禁止；历史凭据或绑定后被提权者在此 fail-closed）。
    if is_super {
        return Err(AppError::Forbidden);
    }
    verify_optional_hmac(state, tenant_id, user_id, app_id, &secret_enc, parts)?;

    let permissions = resolve_effective_perms(&mut tx, user_id, is_super, &scopes).await?;
    let data_scope = if is_super {
        "all".to_string()
    } else {
        load_data_scope(&mut tx, user_id).await?
    };
    sqlx::query(
        "UPDATE sys.sys_app_credential SET last_used_at = now()
         WHERE tenant_id = $1 AND app_id = $2 AND secret_hash = $3
           AND (last_used_at IS NULL OR last_used_at < now() - interval '60 seconds')",
    )
    .bind(tenant_id)
    .bind(app_id)
    .bind(&hash)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let (ip, user_agent) = request_meta(parts);
    Ok(CurrentUser {
        user_id,
        tenant_id,
        dept_id,
        data_scope,
        username,
        permissions,
        session_id: None,
        must_change_password: must_change,
        authenticated_at: created_at,
        stepped_up_at: None,
        ip,
        user_agent,
    })
}

async fn resolve_effective_perms(
    tx: &mut TenantTx,
    user_id: Uuid,
    is_super: bool,
    scopes: &[String],
) -> Result<Vec<String>, AppError> {
    let mut permissions = if is_super {
        vec!["*".to_string()]
    } else {
        load_permissions(tx, user_id).await?
    };
    if !scopes.is_empty() {
        permissions = if is_super {
            scopes.to_vec()
        } else {
            permissions
                .into_iter()
                .filter(|p| scopes.iter().any(|scope| scope_matches(scope, p)))
                .collect()
        };
    }
    Ok(permissions)
}

/// API 令牌摘要（与会话令牌同一 SHA-256 十六进制摘要）。
pub fn hash_api_token(token: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
