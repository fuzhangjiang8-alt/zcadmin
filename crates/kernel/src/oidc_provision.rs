//! OIDC 身份解析与 JIT 开通（从 `oidc` 拆出，控制单文件 ≤ 300 行）。

use uuid::Uuid;

use crate::auth_mfa::VerifiedIdentity;
use crate::error::AppError;
use crate::oidc::{Claims, Provider};
use crate::state::AppState;
use crate::tenant::TenantTx;

type IdentityRow = (Uuid, String, bool, bool);

async fn bind_identity(
    tx: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    user_id: Uuid,
    provider_id: Uuid,
    subject: &str,
    email: Option<&str>,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO sys.sys_user_identity (id, tenant_id, user_id, provider, subject, email, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $3) ON CONFLICT (provider, subject) DO NOTHING",
    )
    .bind(Uuid::now_v7())
    .bind(tenant_id)
    .bind(user_id)
    .bind(provider_id.to_string())
    .bind(subject)
    .bind(email)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

fn sanitize_username(raw: &str) -> String {
    let cleaned: String = raw
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '.' || c == '_' || c == '-');
    let base = if trimmed.is_empty() {
        "sso-user"
    } else {
        trimmed
    };
    base.chars().take(24).collect()
}

/// 解析身份：已有绑定 → 已验证邮箱匹配绑定 → JIT 开通；都没有则拒绝。
pub async fn resolve_or_provision(
    state: &AppState,
    provider: &Provider,
    claims: &Claims,
) -> Result<VerifiedIdentity, AppError> {
    // 邮箱域名白名单（P1-3）：配置了白名单且 claims 带邮箱时，域名不在名单直接拒绝。
    if !provider.allowed_email_domains.is_empty() {
        if let Some(email) = claims.email.as_deref() {
            let domain = email.rsplit('@').next().unwrap_or("").to_ascii_lowercase();
            let allowed = provider
                .allowed_email_domains
                .iter()
                .any(|d| d.trim().eq_ignore_ascii_case(&domain));
            if !allowed {
                return Err(AppError::Unauthorized);
            }
        }
    }
    let provider_key = provider.id.to_string();
    let mut tx = TenantTx::begin_tenant(&state.db, provider.tenant_id).await?;
    let by_identity: Option<IdentityRow> = sqlx::query_as(
        "SELECT u.id, u.username, u.is_super, u.must_change_password \
         FROM sys.sys_user_identity i JOIN sys.sys_user u ON u.id = i.user_id \
         WHERE i.provider = $1 AND i.subject = $2 AND u.tenant_id = $3 \
           AND u.status = 'active' AND u.deleted_at IS NULL AND i.deleted_at IS NULL",
    )
    .bind(&provider_key)
    .bind(&claims.sub)
    .bind(provider.tenant_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((user_id, username, is_super, must_change)) = by_identity {
        tx.commit().await?;
        return Ok(VerifiedIdentity {
            tenant_id: provider.tenant_id,
            user_id,
            username,
            is_super,
            must_change_password: must_change,
        });
    }

    // 已验证邮箱匹配已有账号 → 自动绑定（仅当提供方开启开关；超管账号永不自动绑定）
    if provider.auto_bind_email && claims.email_verified == Some(true) {
        if let Some(email) = claims.email.as_deref().filter(|s| !s.trim().is_empty()) {
            let by_email: Option<IdentityRow> = sqlx::query_as(
                "SELECT id, username, is_super, must_change_password FROM sys.sys_user \
                 WHERE tenant_id = $1 AND lower(email) = lower($2) AND status = 'active' AND deleted_at IS NULL",
            )
            .bind(provider.tenant_id)
            .bind(email)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some((user_id, username, is_super, must_change)) = by_email {
                if is_super {
                    // 硬红线：超管须在已登录状态下显式绑定（带 Step-Up），拒绝自动绑定防接管。
                    return Err(AppError::Forbidden);
                }
                bind_identity(
                    &mut tx,
                    provider.tenant_id,
                    user_id,
                    provider.id,
                    &claims.sub,
                    Some(email),
                )
                .await?;
                tx.commit().await?;
                return Ok(VerifiedIdentity {
                    tenant_id: provider.tenant_id,
                    user_id,
                    username,
                    is_super,
                    must_change_password: must_change,
                });
            }
        }
    }

    if !provider.jit_provision {
        return Err(AppError::Unauthorized);
    }
    let display_name = claims
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("SSO 用户")
        .to_string();
    let local = claims
        .preferred_username
        .as_deref()
        .or_else(|| claims.email.as_deref().and_then(|e| e.split('@').next()))
        .unwrap_or("sso-user");
    let base = sanitize_username(local);
    // 统一席位配额（P1-3）：JIT 与管理台建号/导入共用同一把租户行锁。
    crate::user_quota::acquire_seat(&mut tx, provider.tenant_id).await?;
    let mut created: Option<IdentityRow> = None;
    for attempt in 0..5 {
        let username = if attempt == 0 {
            base.clone()
        } else {
            format!("{base}-{}", &crate::crypto::random_token(3)[..6])
        };
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM sys.sys_user WHERE tenant_id = $1 AND username = $2 AND deleted_at IS NULL)",
        )
        .bind(provider.tenant_id)
        .bind(&username)
        .fetch_one(&mut *tx)
        .await?;
        if exists {
            continue;
        }
        let user_id = Uuid::now_v7();
        let hash = crate::password::hash_password_async(crate::crypto::random_token(32)).await?;
        sqlx::query(
            "INSERT INTO sys.sys_user \
             (id, tenant_id, username, display_name, password_hash, email, status, created_by, must_change_password) \
             VALUES ($1, $2, $3, $4, $5, $6, 'active', $1, false)",
        )
        .bind(user_id)
        .bind(provider.tenant_id)
        .bind(&username)
        .bind(&display_name)
        .bind(hash)
        .bind(claims.email.as_deref())
        .execute(&mut *tx)
        .await?;
        bind_identity(
            &mut tx,
            provider.tenant_id,
            user_id,
            provider.id,
            &claims.sub,
            claims.email.as_deref(),
        )
        .await?;
        if let Some(role_id) = provider.default_role_id {
            sqlx::query(
                "INSERT INTO sys.sys_user_role (user_id, role_id) \
                 SELECT $1, id FROM sys.sys_role WHERE id = $2 AND tenant_id = $3 AND deleted_at IS NULL \
                 ON CONFLICT DO NOTHING",
            )
            .bind(user_id)
            .bind(role_id)
            .bind(provider.tenant_id)
            .execute(&mut *tx)
            .await?;
        }
        created = Some((user_id, username, false, false));
        break;
    }
    let Some((user_id, username, is_super, must_change)) = created else {
        return Err(AppError::Internal(anyhow::anyhow!("JIT 用户名生成失败")));
    };
    tx.commit().await?;
    Ok(VerifiedIdentity {
        tenant_id: provider.tenant_id,
        user_id,
        username,
        is_super,
        must_change_password: must_change,
    })
}
