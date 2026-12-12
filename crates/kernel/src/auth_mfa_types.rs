//! MFA 接口 DTO（从 `auth_mfa_api` 拆出，控制单文件 ≤ 300 行）。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// MFA 状态。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MfaStatusResponse {
    /// 是否已启用。
    pub enabled: bool,
    /// 是否处于「已生成种子但未确认」状态。
    pub setup_pending: bool,
    /// 启用时间。
    pub enrolled_at: Option<DateTime<Utc>>,
    /// 租户策略是否要求启用。
    pub required: bool,
    /// 剩余可用恢复码数。
    pub recovery_codes_remaining: i64,
}

/// enrollment 开始响应（种子只返回这一次）。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EnrollStartResponse {
    /// base32 种子（手动录入用）。
    pub secret: String,
    /// otpauth URL（扫码用）。
    pub otpauth_url: String,
}

/// enrollment 确认请求。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EnrollConfirmRequest {
    /// 当前验证码（6 位）。
    pub code: String,
}

/// enrollment 确认响应（恢复码明文只返回这一次）。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EnrollConfirmResponse {
    /// 一次性恢复码列表。
    pub recovery_codes: Vec<String>,
}

/// setup 挑战请求体（策略强制未 enrollment 时使用）。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetupChallengeRequest {
    /// 登录第一段返回的挑战令牌。
    pub challenge_token: String,
}

/// setup 确认请求体。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EnrollConfirmSetupRequest {
    /// 登录第一段返回的挑战令牌。
    pub challenge_token: String,
    /// 当前验证码（6 位）。
    pub code: String,
}

/// 第二段登录请求。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MfaVerifyRequest {
    /// 登录第一段返回的挑战令牌。
    pub challenge_token: String,
    /// TOTP 验证码或恢复码。
    pub code: String,
}
