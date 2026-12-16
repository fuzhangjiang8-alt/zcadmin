//! OIDC 发现、令牌交换与 JWKS 验签（从 `oidc` 拆出，控制单文件 ≤ 300 行）。

use base64::Engine;
use chrono::{Duration, Utc};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;
use crate::oidc::{
    hash_token, verifier_aad, Discovery, Provider, Transaction, TRANSACTION_TTL_SECS,
};
use crate::state::AppState;
use crate::tenant::TenantTx;

/// 共享 HTTP 客户端（发现/令牌/JWKS 复用连接池，禁止每次登录新建 3 次）。
pub(crate) fn shared_client() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default()
    })
}

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration as StdDuration, Instant};

/// Discovery 缓存：按 issuer，TTL 1 小时。
fn discovery_cache() -> &'static Mutex<HashMap<String, (Discovery, Instant)>> {
    static C: std::sync::OnceLock<Mutex<HashMap<String, (Discovery, Instant)>>> =
        std::sync::OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 拉取发现文档（带 1 小时内存缓存；SSRF 校验 + 禁重定向）。
pub async fn discover(issuer: &str) -> Result<Discovery, AppError> {
    let base = issuer.trim().trim_end_matches('/');
    {
        let cache = discovery_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((doc, fetched)) = cache.get(base) {
            if fetched.elapsed() < StdDuration::from_secs(3600) {
                return Ok(doc.clone());
            }
        }
    }
    let url = format!("{base}/.well-known/openid-configuration");
    crate::ssrf::validate_webhook_url_async(&url)
        .await
        .map_err(AppError::Validation)?;
    let doc: Discovery = shared_client()
        .get(&url)
        .send()
        .await
        .map_err(|e| AppError::Internal(e.into()))?
        .error_for_status()
        .map_err(|e| AppError::Validation(format!("IdP 发现文档不可用: {e}")))?
        .json()
        .await
        .map_err(|e| AppError::Validation(format!("IdP 发现文档无效: {e}")))?;
    if doc.issuer.trim_end_matches('/') != base {
        return Err(AppError::Validation("发现文档 issuer 与配置不一致".into()));
    }
    discovery_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(base.to_string(), (doc.clone(), Instant::now()));
    Ok(doc)
}

/// 加载提供方（启用且租户匹配）。
pub async fn load_provider(
    pool: &PgPool,
    tenant_id: Uuid,
    provider_id: Option<Uuid>,
) -> Result<Provider, AppError> {
    let mut tx = TenantTx::begin_tenant(pool, tenant_id).await?;
    let row: Option<Provider> = match provider_id {
        Some(pid) => sqlx::query_as(
            "SELECT * FROM sys.sys_oidc_provider WHERE tenant_id = $1 AND id = $2 AND enabled AND deleted_at IS NULL",
        )
        .bind(tenant_id)
        .bind(pid)
        .fetch_optional(&mut *tx)
        .await?,
        None => sqlx::query_as(
            "SELECT * FROM sys.sys_oidc_provider WHERE tenant_id = $1 AND enabled AND deleted_at IS NULL \
             ORDER BY created_at LIMIT 1",
        )
        .bind(tenant_id)
        .fetch_optional(&mut *tx)
        .await?,
    };
    tx.commit().await?;
    row.ok_or(AppError::NotFound)
}

/// 已启用提供方列表（登录页展示用，不含密钥）。
pub async fn list_enabled_providers(
    pool: &PgPool,
    tenant_id: Uuid,
) -> Result<Vec<(Uuid, String)>, AppError> {
    let mut tx = TenantTx::begin_tenant(pool, tenant_id).await?;
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, name FROM sys.sys_oidc_provider \
         WHERE tenant_id = $1 AND enabled AND deleted_at IS NULL ORDER BY created_at",
    )
    .bind(tenant_id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(rows.into_iter().collect())
}

/// 发起授权：建事务并返回授权 URL。
pub async fn begin_login(
    state: &AppState,
    tenant_id: Uuid,
    provider_id: Option<Uuid>,
    redirect_uri: &str,
    redirect_after: Option<&str>,
) -> Result<String, AppError> {
    let provider = load_provider(&state.db, tenant_id, provider_id).await?;
    let discovery = discover(&provider.issuer).await?;
    let state_token = crate::crypto::random_token(24);
    let nonce = crate::crypto::random_token(16);
    let verifier = crate::crypto::random_token(32);
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(Sha256::digest(verifier.as_bytes()));
    let sealed_verifier = crate::secret_field::seal_value(
        &state.crypto,
        &verifier,
        &verifier_aad(tenant_id, provider.id),
    )
    .map_err(|e| AppError::Internal(e.into()))?;
    let expires = Utc::now() + Duration::seconds(TRANSACTION_TTL_SECS);
    let mut tx = TenantTx::begin_tenant(&state.db, tenant_id).await?;
    sqlx::query(
        "INSERT INTO sys.sys_oidc_transaction \
         (id, tenant_id, provider_id, state_hash, nonce, code_verifier_enc, redirect_uri, redirect_after, expires_at, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $2)",
    )
    .bind(Uuid::now_v7())
    .bind(tenant_id)
    .bind(provider.id)
    .bind(hash_token(&state_token))
    .bind(&nonce)
    .bind(sealed_verifier)
    .bind(redirect_uri)
    .bind(redirect_after)
    .bind(expires)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    let mut url = reqwest::Url::parse(&discovery.authorization_endpoint)
        .map_err(|e| AppError::Validation(format!("授权端点无效: {e}")))?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &provider.client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("scope", "openid profile email")
        .append_pair("state", &state_token)
        .append_pair("nonce", &nonce)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256");
    Ok(url.to_string())
}

/// 消费事务（state 一次性）：过期或不存在返回 None。
pub async fn consume_transaction(
    pool: &PgPool,
    state_token: &str,
) -> Result<Option<Transaction>, AppError> {
    let digest = hash_token(state_token);
    let found: Option<Transaction> = sqlx::query_as(
        "SELECT tenant_id, provider_id, nonce, code_verifier_enc, redirect_uri, redirect_after, expires_at \
         FROM sys.sys_oidc_transaction WHERE state_hash = $1 AND deleted_at IS NULL",
    )
    .bind(&digest)
    .fetch_optional(pool)
    .await?;
    sqlx::query("DELETE FROM sys.sys_oidc_transaction WHERE state_hash = $1")
        .bind(&digest)
        .execute(pool)
        .await?;
    Ok(found.filter(|t| t.expires_at > Utc::now()))
}

/// 用授权码换取 id_token（client_secret 后端保管，不经浏览器）。
pub async fn exchange_code(
    provider: &Provider,
    client_secret: &str,
    discovery: &Discovery,
    code: &str,
    redirect_uri: &str,
    verifier: &str,
) -> Result<String, AppError> {
    crate::ssrf::validate_webhook_url_async(&discovery.token_endpoint)
        .await
        .map_err(AppError::Validation)?;
    let client = shared_client();
    // reqwest 未启用 form 特性时，手动用 form_urlencoded 编码请求体。
    let mut url =
        reqwest::Url::parse("http://placeholder/").map_err(|e| AppError::Internal(e.into()))?;
    url.query_pairs_mut()
        .append_pair("grant_type", "authorization_code")
        .append_pair("code", code)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("code_verifier", verifier);
    let body = url.query().unwrap_or_default().to_string();
    let resp = client
        .post(&discovery.token_endpoint)
        .basic_auth(&provider.client_id, Some(client_secret))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|e| AppError::Internal(e.into()))?;
    if !resp.status().is_success() {
        return Err(AppError::Unauthorized);
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|e| AppError::Internal(e.into()))?;
    body["id_token"]
        .as_str()
        .map(str::to_string)
        .ok_or(AppError::Unauthorized)
}

pub use crate::oidc_jwks::verify_id_token;
