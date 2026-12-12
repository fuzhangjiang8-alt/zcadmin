//! MFA 登录挑战与第二段发会话（从 `auth_mfa` 拆出，控制单文件 ≤ 300 行）。
//!
//! 边界：状态/enrollment 在 `auth_mfa`；本模块只负责挑战令牌生命周期、
//! TOTP/恢复码校验与正式会话签发。

use chrono::{DateTime, Duration, Utc};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::auth_mfa::{
    open_secret, Challenge, MfaState, VerifiedIdentity, CHALLENGE_MAX_ATTEMPTS, CHALLENGE_TTL_SECS,
};

pub use crate::auth_mfa_session::issue_session;
use crate::crypto::Crypto;
use crate::error::AppError;
use crate::tenant::TenantTx;

fn hash_token(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// 签发登录挑战（清理该用户旧挑战，保证同一时刻至多一个有效）。
pub async fn issue_challenge(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
    kind: &str,
) -> Result<(String, DateTime<Utc>), AppError> {
    let token = crate::crypto::random_token(32);
    let expires = Utc::now() + Duration::seconds(CHALLENGE_TTL_SECS);
    let mut tx = TenantTx::begin_tenant(pool, tenant_id).await?;
    sqlx::query("DELETE FROM sys.sys_mfa_challenge WHERE tenant_id = $1 AND user_id = $2")
        .bind(tenant_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO sys.sys_mfa_challenge \
         (id, tenant_id, user_id, token_hash, kind, expires_at, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $3)",
    )
    .bind(Uuid::now_v7())
    .bind(tenant_id)
    .bind(user_id)
    .bind(hash_token(&token))
    .bind(kind)
    .bind(expires)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok((token, expires))
}

/// 按令牌查挑战（表无 RLS，与 session 同理：只能以摘要精确命中）。
pub async fn lookup_challenge(
    pool: &sqlx::PgPool,
    token: &str,
) -> Result<Option<(String, Challenge)>, AppError> {
    let row: Option<(Uuid, Uuid, String, DateTime<Utc>, i32)> = sqlx::query_as(
        "SELECT tenant_id, user_id, kind, expires_at, attempts FROM sys.sys_mfa_challenge \
         WHERE token_hash = $1 AND deleted_at IS NULL",
    )
    .bind(hash_token(token))
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(tenant_id, user_id, kind, expires_at, attempts)| {
        (
            token.to_string(),
            Challenge {
                tenant_id,
                user_id,
                kind,
                expires_at,
                attempts,
            },
        )
    }))
}

/// 删除挑战（成功消费/过期清理共用）。
pub async fn consume_challenge(pool: &sqlx::PgPool, token: &str) -> Result<(), AppError> {
    sqlx::query("DELETE FROM sys.sys_mfa_challenge WHERE token_hash = $1")
        .bind(hash_token(token))
        .execute(pool)
        .await?;
    Ok(())
}

/// 失败计数 +1；达到上限则作废挑战。返回是否仍可重试。
pub async fn bump_attempts(
    pool: &sqlx::PgPool,
    token: &str,
    current: i32,
) -> Result<bool, AppError> {
    let next = current + 1;
    if next >= CHALLENGE_MAX_ATTEMPTS {
        consume_challenge(pool, token).await?;
        return Ok(false);
    }
    sqlx::query("UPDATE sys.sys_mfa_challenge SET attempts = $2 WHERE token_hash = $1")
        .bind(hash_token(token))
        .bind(next)
        .execute(pool)
        .await?;
    Ok(true)
}

async fn verify_totp_identity(
    tx: &mut sqlx::PgConnection,
    crypto: &Crypto,
    ch: &Challenge,
    code: &str,
) -> Result<Option<VerifiedIdentity>, AppError> {
    #[derive(sqlx::FromRow)]
    struct UserMfaRow {
        username: String,
        is_super: bool,
        mfa_secret_enc: Option<String>,
        mfa_last_step: Option<i64>,
        mfa_enabled: bool,
        must_change_password: bool,
    }
    let row: Option<UserMfaRow> = sqlx::query_as(
        "SELECT username, is_super, mfa_secret_enc, mfa_last_step, mfa_enabled, must_change_password \
         FROM sys.sys_user WHERE id = $1 AND tenant_id = $2 AND status = 'active' AND deleted_at IS NULL",
    )
    .bind(ch.user_id)
    .bind(ch.tenant_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    if !row.mfa_enabled {
        return Ok(None);
    }
    let (username, is_super, must_change) =
        (row.username.clone(), row.is_super, row.must_change_password);
    let state = MfaState {
        enabled: row.mfa_enabled,
        secret_enc: row.mfa_secret_enc.clone(),
        last_step: row.mfa_last_step,
        enabled_at: None,
        required: false,
    };
    let secret = open_secret(crypto, &state, ch.tenant_id, ch.user_id)?;
    let Some(step) =
        crate::totp::verify_code(&secret, code, Utc::now().timestamp(), state.last_step)
    else {
        return Ok(None);
    };
    let done = sqlx::query(
        "UPDATE sys.sys_user SET mfa_last_step = $1, updated_at = now() \
         WHERE id = $2 AND tenant_id = $3 AND (mfa_last_step IS NULL OR mfa_last_step < $1)",
    )
    .bind(step)
    .bind(ch.user_id)
    .bind(ch.tenant_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if done == 0 {
        return Ok(None);
    }
    Ok(Some(VerifiedIdentity {
        tenant_id: ch.tenant_id,
        user_id: ch.user_id,
        username,
        is_super,
        must_change_password: must_change,
    }))
}

async fn verify_recovery_identity(
    tx: &mut sqlx::PgConnection,
    ch: &Challenge,
    code: &str,
) -> Result<Option<VerifiedIdentity>, AppError> {
    let rows: Vec<(Uuid, String, bool, String, String, bool)> = sqlx::query_as(
        "SELECT r.id, u.username, u.is_super, r.salt, r.code_hash, u.must_change_password \
         FROM sys.sys_user_mfa_recovery_code r \
         JOIN sys.sys_user u ON u.id = r.user_id AND u.tenant_id = r.tenant_id \
         WHERE r.tenant_id = $1 AND r.user_id = $2 AND r.used_at IS NULL AND r.deleted_at IS NULL \
           AND u.mfa_enabled AND u.status = 'active' AND u.deleted_at IS NULL",
    )
    .bind(ch.tenant_id)
    .bind(ch.user_id)
    .fetch_all(&mut *tx)
    .await?;
    for (id, username, is_super, salt, hash, must_change) in rows {
        if crate::totp::verify_recovery_code(code, &salt, &hash) {
            sqlx::query(
                "UPDATE sys.sys_user_mfa_recovery_code SET used_at = now() WHERE id = $1 AND used_at IS NULL",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?;
            return Ok(Some(VerifiedIdentity {
                tenant_id: ch.tenant_id,
                user_id: ch.user_id,
                username,
                is_super,
                must_change_password: must_change,
            }));
        }
    }
    Ok(None)
}

/// 第二段校验：6 位数字按 TOTP，其余按恢复码。成功返回身份（挑战由调用方消费）。
pub async fn verify_second_factor(
    pool: &sqlx::PgPool,
    crypto: &Crypto,
    ch: &Challenge,
    code: &str,
) -> Result<Option<VerifiedIdentity>, AppError> {
    let trimmed = code.trim();
    let mut tx = TenantTx::begin_tenant(pool, ch.tenant_id).await?;
    let identity = if trimmed.len() == 6 && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        verify_totp_identity(&mut tx, crypto, ch, trimmed).await?
    } else {
        verify_recovery_identity(&mut tx, ch, trimmed).await?
    };
    if identity.is_some() {
        tx.commit().await?;
    }
    Ok(identity)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn challenge_token_hash_is_hex_and_stable() {
        let h = hash_token("abc");
        assert_eq!(h.len(), 64);
        assert_eq!(h, hash_token("abc"));
        assert_ne!(h, hash_token("abd"));
    }
}
