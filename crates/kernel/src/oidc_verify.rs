//! OIDC 发现、令牌交换与 JWKS 验签（从 `oidc` 拆出，控制单文件 ≤ 300 行）。

use base64::Engine;
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;
use crate::oidc::{
    hash_token, verifier_aad, Claims, Discovery, Provider, Transaction, TRANSACTION_TTL_SECS,
};
use crate::state::AppState;
use crate::tenant::TenantTx;

/// 拉取发现文档（SSRF 校验 + 5s 超时 + 禁重定向）。
pub async fn discover(issuer: &str) -> Result<Discovery, AppError> {
    let base = issuer.trim().trim_end_matches('/');
    let url = format!("{base}/.well-known/openid-configuration");
    crate::ssrf::validate_webhook_url_async(&url)
        .await
        .map_err(AppError::Validation)?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| AppError::Internal(e.into()))?;
    let doc: Discovery = client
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
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| AppError::Internal(e.into()))?;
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

#[derive(Deserialize)]
struct Jwks {
    keys: Vec<Jwk>,
}

#[derive(Deserialize)]
struct Jwk {
    kid: Option<String>,
    n: String,
    e: String,
}

/// 验签 id_token（RS256 + JWKS），并校验 iss/aud/exp/nonce。
pub async fn verify_id_token(
    discovery: &Discovery,
    client_id: &str,
    id_token: &str,
    expected_nonce: &str,
) -> Result<Claims, AppError> {
    crate::ssrf::validate_webhook_url_async(&discovery.jwks_uri)
        .await
        .map_err(AppError::Validation)?;
    let header = jsonwebtoken::decode_header(id_token).map_err(|_| AppError::Unauthorized)?;
    let kid = header.kid.clone().ok_or(AppError::Unauthorized)?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| AppError::Internal(e.into()))?;
    let jwks: Jwks = client
        .get(&discovery.jwks_uri)
        .send()
        .await
        .map_err(|e| AppError::Internal(e.into()))?
        .error_for_status()
        .map_err(|_| AppError::Unauthorized)?
        .json()
        .await
        .map_err(|_| AppError::Unauthorized)?;
    let jwk = jwks
        .keys
        .iter()
        .find(|k| k.kid.as_deref() == Some(kid.as_str()))
        .ok_or(AppError::Unauthorized)?;
    let key = jsonwebtoken::DecodingKey::from_rsa_components(&jwk.n, &jwk.e)
        .map_err(|_| AppError::Unauthorized)?;
    let mut validation = jsonwebtoken::Validation::new(jsonwebtoken::Algorithm::RS256);
    validation.set_audience(&[client_id]);
    validation.set_issuer(&[discovery.issuer.trim_end_matches('/')]);
    let data = jsonwebtoken::decode::<Claims>(id_token, &key, &validation)
        .map_err(|_| AppError::Unauthorized)?;
    let claims = data.claims;
    let nonce_ok = claims
        .nonce
        .as_deref()
        .is_some_and(|n| crate::crypto::constant_time_eq(n.as_bytes(), expected_nonce.as_bytes()));
    if !nonce_ok || claims.sub.trim().is_empty() {
        return Err(AppError::Unauthorized);
    }
    Ok(claims)
}
