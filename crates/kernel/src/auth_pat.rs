//! 个人访问令牌（PAT）解析（从 `auth` 拆出，控制单文件 ≤ 300 行）。

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::auth_identity::{load_data_scope, load_permissions, scope_matches};
use crate::error::AppError;
use crate::state::AppState;
use crate::tenant::TenantTx;

/// 解析个人访问令牌为当前用户。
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

pub(crate) async fn resolve_api_token(
    state: &AppState,
    token: &str,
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
    let (
        user_id,
        username,
        dept_id,
        status,
        is_super,
        scopes,
        must_change_password,
        token_created_at,
    ) = row.ok_or(AppError::Unauthorized)?;
    if status != "active" {
        return Err(AppError::Unauthorized);
    }
    let mut permissions = if is_super {
        vec!["*".to_string()]
    } else {
        load_permissions(&mut tx, user_id).await?
    };
    if !scopes.is_empty() {
        permissions = if is_super {
            scopes.clone()
        } else {
            permissions
                .into_iter()
                .filter(|p| scopes.iter().any(|scope| scope_matches(scope, p)))
                .collect()
        };
    }
    let data_scope = if is_super {
        "all".to_string()
    } else {
        load_data_scope(&mut tx, user_id).await?
    };
    sqlx::query(
        "UPDATE sys.sys_api_token SET last_used_at = now()
         WHERE tenant_id = $1 AND token_hash = $2",
    )
    .bind(tenant_id)
    .bind(&hash)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(CurrentUser {
        user_id,
        tenant_id,
        dept_id,
        data_scope,
        username,
        permissions,
        session_id: None,
        must_change_password,
        authenticated_at: token_created_at,
        stepped_up_at: None,
        ip: None,
        user_agent: None,
    })
}

/// 解析应用凭据（`zcapp.{tenant}.{app_id}.{secret}`）。
///
/// 新鲜度（可选）：请求头 `x-app-timestamp`（unix 秒）+ `x-app-signature`
/// （HMAC-SHA256(secret, app_id\\n timestamp\\n METHOD\\n path) 十六进制小写）。
/// 两者须同时出现；只带 Bearer 与 PAT 同级（适合内网固定调用方）。
pub(crate) async fn resolve_app_credential(
    state: &crate::state::AppState,
    token: &str,
    parts: &axum::http::request::Parts,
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

    // 可选 HMAC 新鲜度校验：防令牌被盗后长期重放（5 分钟窗口）。
    let ts_hdr = parts.headers.get("x-app-timestamp");
    let sig_hdr = parts.headers.get("x-app-signature");
    if ts_hdr.is_some() || sig_hdr.is_some() {
        let (Some(ts_raw), Some(sig_raw)) = (ts_hdr, sig_hdr) else {
            return Err(AppError::Unauthorized);
        };
        let ts: i64 = ts_raw
            .to_str()
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .ok_or(AppError::Unauthorized)?;
        if (Utc::now().timestamp() - ts).abs() > 300 {
            return Err(AppError::Unauthorized);
        }
        let plain_secret = crate::secret_field::open_value(
            &state.crypto,
            &secret_enc,
            &crate::secret_field::aad(tenant_id, "sys_app_credential.secret", user_id),
        )
        .map_err(|_| AppError::Unauthorized)?;
        // 嵌套路由下 parts.uri 已剥离挂载前缀，签名必须以客户端请求的完整路径为准。
        let full_path = parts
            .extensions
            .get::<axum::extract::OriginalUri>()
            .map(|u| u.0.path().to_string())
            .unwrap_or_else(|| parts.uri.path().to_string());
        let signing = format!("{app_id}\n{ts}\n{}\n{}", parts.method, full_path);
        let expected = hmac_hex(plain_secret.as_bytes(), signing.as_bytes());
        let provided = sig_raw.to_str().unwrap_or("").trim().to_ascii_lowercase();
        if !crate::crypto::constant_time_eq(expected.as_bytes(), provided.as_bytes()) {
            return Err(AppError::Unauthorized);
        }
    }

    let mut permissions = if is_super {
        vec!["*".to_string()]
    } else {
        load_permissions(&mut tx, user_id).await?
    };
    if !scopes.is_empty() {
        permissions = if is_super {
            scopes.clone()
        } else {
            permissions
                .into_iter()
                .filter(|p| scopes.iter().any(|scope| scope_matches(scope, p)))
                .collect()
        };
    }
    let data_scope = if is_super {
        "all".to_string()
    } else {
        load_data_scope(&mut tx, user_id).await?
    };
    sqlx::query(
        "UPDATE sys.sys_app_credential SET last_used_at = now() \
         WHERE tenant_id = $1 AND app_id = $2 AND secret_hash = $3",
    )
    .bind(tenant_id)
    .bind(app_id)
    .bind(&hash)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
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
        ip: None,
        user_agent: None,
    })
}

fn hmac_hex(key: &[u8], data: &[u8]) -> String {
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    let mut mac = match <Hmac<Sha256> as Mac>::new_from_slice(key) {
        Ok(mac) => mac,
        Err(_) => return String::new(),
    };
    mac.update(data);
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// PAT 摘要（与会话令牌同一 SHA-256 十六进制摘要）。
pub fn hash_api_token(token: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
