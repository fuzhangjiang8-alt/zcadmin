//! MFA 核心（S7）：状态、挑战令牌、TOTP enrollment 与第二段登录发会话。
//!
//! HTTP 处理在 `auth_mfa_api`；本模块只做可复用逻辑。
//!
//! # 登录两段式
//!
//! 密码通过且（已启用 MFA，或租户策略要求）→ 不发会话，签发 5 分钟挑战令牌；
//! 第二段 `POST /api/auth/mfa/verify` 校验 TOTP/恢复码成功后才建正式会话。
//! 策略要求但未启用时挑战类型为 `setup`，只能走 enrollment（见 api 模块）。

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::crypto::Crypto;
use crate::error::AppError;
use crate::tenant::TenantTx;

pub use crate::auth_mfa_challenge::{
    bump_attempts, consume_challenge, issue_challenge, issue_session, lookup_challenge,
    verify_second_factor,
};

/// 挑战有效期（秒）。
pub const CHALLENGE_TTL_SECS: i64 = 300;
/// 挑战最大尝试次数。
pub const CHALLENGE_MAX_ATTEMPTS: i32 = 5;

/// 用户 MFA 状态（登录门控与状态接口共用）。
#[derive(Debug, Clone)]
pub struct MfaState {
    /// 是否已启用并完成 enrollment。
    pub enabled: bool,
    /// 加密后的种子（待confirm或已启用）。
    pub secret_enc: Option<String>,
    /// 最近用过的验证码步号（防重放）。
    pub last_step: Option<i64>,
    /// 启用时间。
    pub enabled_at: Option<DateTime<Utc>>,
    /// 当前租户/管理员策略是否要求启用。
    pub required: bool,
}

/// 登录挑战。
#[derive(Debug, Clone)]
pub struct Challenge {
    /// 租户 id。
    pub tenant_id: Uuid,
    /// 用户 id。
    pub user_id: Uuid,
    /// verify | setup。
    pub kind: String,
    /// 过期时间。
    pub expires_at: DateTime<Utc>,
    /// 已尝试次数。
    pub attempts: i32,
}

/// enrollment 开始结果（种子只在此刻返回一次）。
#[derive(Debug, Clone)]
pub struct EnrollStart {
    /// base32 种子（供无扫码环境手动录入）。
    pub secret_b32: String,
    /// otpauth URL（供扫码）。
    pub otpauth_url: String,
}

/// 第二段登录通过后的身份（发会话所需）。
#[derive(Debug, Clone)]
pub struct VerifiedIdentity {
    /// 租户 id。
    pub tenant_id: Uuid,
    /// 用户 id。
    pub user_id: Uuid,
    /// 用户名。
    pub username: String,
    /// 是否超级管理员。
    pub is_super: bool,
    /// 是否必须改密（登录第一段已按策略落库）。
    pub must_change_password: bool,
}

fn secret_aad(tenant_id: Uuid, user_id: Uuid) -> String {
    crate::secret_field::aad(tenant_id, "sys_user.mfa_secret_enc", user_id)
}

/// 加载 MFA 状态与租户策略要求。
pub async fn load_state(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    user_id: Uuid,
    is_super: bool,
) -> Result<MfaState, AppError> {
    #[derive(sqlx::FromRow)]
    struct StateRow {
        mfa_enabled: bool,
        mfa_secret_enc: Option<String>,
        mfa_last_step: Option<i64>,
        mfa_enabled_at: Option<DateTime<Utc>>,
        mfa_required: bool,
        mfa_required_for_admins: bool,
    }
    let row: Option<StateRow> = sqlx::query_as(
        "SELECT u.mfa_enabled, u.mfa_secret_enc, u.mfa_last_step, u.mfa_enabled_at, \
                    t.mfa_required, t.mfa_required_for_admins \
             FROM sys.sys_user u JOIN sys.sys_tenant t ON t.id = u.tenant_id \
             WHERE u.id = $1 AND u.tenant_id = $2 AND u.deleted_at IS NULL",
    )
    .bind(user_id)
    .bind(tenant_id)
    .fetch_optional(&mut *conn)
    .await?;
    let row = row.ok_or(AppError::Unauthorized)?;
    Ok(MfaState {
        enabled: row.mfa_enabled,
        secret_enc: row.mfa_secret_enc,
        last_step: row.mfa_last_step,
        enabled_at: row.mfa_enabled_at,
        required: row.mfa_required || (row.mfa_required_for_admins && is_super),
    })
}

/// 解密种子；未开始 enrollment 时返回校验错误。
pub fn open_secret(
    crypto: &Crypto,
    state: &MfaState,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<Vec<u8>, AppError> {
    let enc = state
        .secret_enc
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::Validation("尚未开始 MFA 设置".into()))?;
    crypto
        .open(enc, &secret_aad(tenant_id, user_id))
        .map_err(|_| AppError::Internal(anyhow::anyhow!("MFA 种子解密失败")))
}

/// 开始 enrollment：生成新种子并以待启用状态存库（含轮换未完成 enroll 的旧种子）。
pub async fn start_enrollment(
    pool: &sqlx::PgPool,
    crypto: &Crypto,
    tenant_id: Uuid,
    user_id: Uuid,
    username: &str,
) -> Result<EnrollStart, AppError> {
    let mut tx = TenantTx::begin_tenant(pool, tenant_id).await?;
    let state = load_state(&mut tx, tenant_id, user_id, false).await?;
    if state.enabled {
        return Err(AppError::Validation(
            "MFA 已启用，请先关闭后再重新设置".into(),
        ));
    }
    let secret = crate::totp::generate_secret();
    let sealed = crypto
        .seal(&secret, &secret_aad(tenant_id, user_id))
        .map_err(|_| AppError::Internal(anyhow::anyhow!("MFA 种子加密失败")))?;
    sqlx::query(
        "UPDATE sys.sys_user SET mfa_secret_enc = $1, mfa_last_step = NULL, \
         mfa_enabled = false, mfa_enabled_at = NULL, updated_at = now(), version = version + 1 \
         WHERE id = $2 AND tenant_id = $3",
    )
    .bind(sealed)
    .bind(user_id)
    .bind(tenant_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let b32 = crate::totp::base32_encode(&secret);
    Ok(EnrollStart {
        otpauth_url: crate::totp::otpauth_url("ZCAdmin", username, &b32),
        secret_b32: b32,
    })
}

/// 确认 enrollment：校验首个验证码 → 启用 → 生成恢复码（明文只返回这一次）。
pub async fn confirm_enrollment(
    pool: &sqlx::PgPool,
    crypto: &Crypto,
    tenant_id: Uuid,
    user_id: Uuid,
    code: &str,
) -> Result<Vec<String>, AppError> {
    let mut tx = TenantTx::begin_tenant(pool, tenant_id).await?;
    let state = load_state(&mut tx, tenant_id, user_id, false).await?;
    if state.enabled {
        return Err(AppError::Validation("MFA 已启用".into()));
    }
    let secret = open_secret(crypto, &state, tenant_id, user_id)?;
    let step = crate::totp::verify_code(&secret, code, Utc::now().timestamp(), state.last_step)
        .ok_or_else(|| AppError::Validation("验证码错误或已过期".into()))?;
    sqlx::query(
        "UPDATE sys.sys_user SET mfa_enabled = true, mfa_enabled_at = now(), mfa_last_step = $1, \
         updated_at = now(), version = version + 1 WHERE id = $2 AND tenant_id = $3",
    )
    .bind(step)
    .bind(user_id)
    .bind(tenant_id)
    .execute(&mut *tx)
    .await?;
    let codes = store_recovery_codes(&mut tx, tenant_id, user_id).await?;
    tx.commit().await?;
    Ok(codes)
}

/// 替换恢复码并返回明文（已启用 MFA 的用户在 fresh-auth 下调用）。
pub async fn regenerate_recovery_codes(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<Vec<String>, AppError> {
    let mut tx = TenantTx::begin_tenant(pool, tenant_id).await?;
    let state = load_state(&mut tx, tenant_id, user_id, false).await?;
    if !state.enabled {
        return Err(AppError::Validation("MFA 未启用".into()));
    }
    let codes = store_recovery_codes(&mut tx, tenant_id, user_id).await?;
    tx.commit().await?;
    Ok(codes)
}

async fn store_recovery_codes(
    tx: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<Vec<String>, AppError> {
    sqlx::query("DELETE FROM sys.sys_user_mfa_recovery_code WHERE tenant_id = $1 AND user_id = $2")
        .bind(tenant_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    let generated = crate::totp::generate_recovery_codes(crate::totp::RECOVERY_CODE_COUNT);
    for (_, salt, hash) in &generated {
        sqlx::query(
            "INSERT INTO sys.sys_user_mfa_recovery_code \
             (id, tenant_id, user_id, code_hash, salt, created_by) VALUES ($1, $2, $3, $4, $5, $3)",
        )
        .bind(Uuid::now_v7())
        .bind(tenant_id)
        .bind(user_id)
        .bind(hash)
        .bind(salt)
        .execute(&mut *tx)
        .await?;
    }
    Ok(generated.into_iter().map(|(plain, _, _)| plain).collect())
}

/// 关闭 MFA 并清除种子与恢复码（调用方须已通过 fresh-auth 校验）。
pub async fn disable_mfa(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<(), AppError> {
    let mut tx = TenantTx::begin_tenant(pool, tenant_id).await?;
    sqlx::query(
        "UPDATE sys.sys_user SET mfa_enabled = false, mfa_secret_enc = NULL, mfa_last_step = NULL, \
         mfa_enabled_at = NULL, updated_at = now(), version = version + 1 WHERE id = $1 AND tenant_id = $2",
    )
    .bind(user_id)
    .bind(tenant_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM sys.sys_user_mfa_recovery_code WHERE tenant_id = $1 AND user_id = $2")
        .bind(tenant_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// 未使用的恢复码数量。
pub async fn remaining_recovery_codes(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<i64, AppError> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM sys.sys_user_mfa_recovery_code \
         WHERE tenant_id = $1 AND user_id = $2 AND used_at IS NULL AND deleted_at IS NULL",
    )
    .bind(tenant_id)
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await?)
}
