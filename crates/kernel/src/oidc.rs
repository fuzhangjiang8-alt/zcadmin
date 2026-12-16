//! OIDC 单点登录核心（S8）：发现、PKCE 事务、令牌交换、JWKS 验签、身份解析/JIT。
//!
//! HTTP 处理在 `oidc_api`（公开流程）与 `oidc_admin_api`（提供方配置）。
//! 安全要点：state 摘要存库一次性消费；nonce 校验；id_token 验签含 iss/aud/exp；
//! client_secret 与 PKCE verifier 均信封加密；出站请求禁重定向并做 SSRF 校验。

use chrono::{DateTime, Utc};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::FromRow;
use uuid::Uuid;

use crate::crypto::Crypto;
use crate::error::AppError;
pub use crate::oidc_provision::resolve_or_provision;
pub use crate::oidc_verify::{
    begin_login, consume_transaction, discover, exchange_code, list_enabled_providers,
    load_provider, verify_id_token,
};

/// 授权事务有效期（秒）。
pub const TRANSACTION_TTL_SECS: i64 = 600;

/// IdP 提供方配置（内部行）。
#[derive(Debug, Clone, FromRow)]
pub struct Provider {
    /// id。
    pub id: Uuid,
    /// 租户 id。
    pub tenant_id: Uuid,
    /// 显示名。
    pub name: String,
    /// issuer URL。
    pub issuer: String,
    /// client_id。
    pub client_id: String,
    /// client_secret 密文。
    pub client_secret_enc: String,
    /// 是否启用。
    pub enabled: bool,
    /// 是否允许 JIT 开通账号。
    pub jit_provision: bool,
    /// JIT 默认角色。
    pub default_role_id: Option<Uuid>,
    /// 允许登录/绑定的邮箱域名白名单（空 = 不限；0084）。
    pub allowed_email_domains: Vec<String>,
    /// 是否允许已验证邮箱自动绑定本地普通账号（0084；超管永不自动绑定）。
    pub auto_bind_email: bool,
}

/// 发现文档（只取必要端点）。
#[derive(Debug, Clone, Deserialize)]
pub struct Discovery {
    /// issuer（须与配置一致）。
    pub issuer: String,
    /// 授权端点。
    pub authorization_endpoint: String,
    /// 令牌端点。
    pub token_endpoint: String,
    /// JWKS 端点。
    pub jwks_uri: String,
}

/// id_token 声明（只取必要字段）。
#[derive(Debug, Deserialize)]
pub struct Claims {
    /// 主体（IdP 内唯一）。
    pub sub: String,
    /// 邮箱。
    pub email: Option<String>,
    /// 邮箱是否已验证。
    #[serde(default)]
    pub email_verified: Option<bool>,
    /// 显示名。
    pub name: Option<String>,
    /// 首选用户名。
    pub preferred_username: Option<String>,
    /// nonce（验签后比对）。
    pub nonce: Option<String>,
}

/// 已消费的授权事务。
#[derive(Debug, FromRow)]
pub struct Transaction {
    /// 租户 id。
    pub tenant_id: Uuid,
    /// 提供方 id。
    pub provider_id: Uuid,
    /// nonce。
    pub nonce: String,
    /// PKCE verifier 密文。
    pub code_verifier_enc: String,
    /// 回调地址（交换令牌时原样带回）。
    pub redirect_uri: String,
    /// 登录成功后的站内路径。
    pub redirect_after: Option<String>,
    /// 过期时间。
    pub expires_at: DateTime<Utc>,
}

pub(crate) fn hash_token(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub(crate) fn verifier_aad(tenant_id: Uuid, provider_id: Uuid) -> String {
    crate::secret_field::aad(
        tenant_id,
        "sys_oidc_transaction.code_verifier_enc",
        provider_id,
    )
}

fn secret_aad(tenant_id: Uuid, provider_id: Uuid) -> String {
    crate::secret_field::aad(
        tenant_id,
        "sys_oidc_provider.client_secret_enc",
        provider_id,
    )
}

/// 加密 client_secret 供入库（管理接口调用）。
pub fn seal_client_secret(
    crypto: &Crypto,
    tenant_id: Uuid,
    provider_id: Uuid,
    secret: &str,
) -> Result<String, AppError> {
    crate::secret_field::seal_value(crypto, secret, &secret_aad(tenant_id, provider_id))
        .map_err(|e| AppError::Internal(e.into()))
}

/// 解密 client_secret（令牌交换专用，不对外暴露）。
pub fn client_secret(crypto: &Crypto, provider: &Provider) -> Result<String, AppError> {
    crate::secret_field::open_value(
        crypto,
        &provider.client_secret_enc,
        &secret_aad(provider.tenant_id, provider.id),
    )
    .map_err(|_| AppError::Internal(anyhow::anyhow!("client_secret 解密失败")))
}

/// 解密 PKCE verifier（回调交换令牌专用）。
pub fn code_verifier(crypto: &Crypto, tx_row: &Transaction) -> Result<String, AppError> {
    crate::secret_field::open_value(
        crypto,
        &tx_row.code_verifier_enc,
        &verifier_aad(tx_row.tenant_id, tx_row.provider_id),
    )
    .map_err(|_| AppError::Internal(anyhow::anyhow!("PKCE verifier 解密失败")))
}
