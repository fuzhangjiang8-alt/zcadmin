//! JWKS 拉取缓存与 id_token 验签（从 `oidc_verify` 拆出，控制单文件 <= 300 行，P1-3）。

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration as StdDuration, Instant};

use serde::Deserialize;

use crate::error::AppError;
use crate::oidc::{Claims, Discovery};
use crate::oidc_verify::shared_client;

/// JWKS 缓存：按 jwks_uri，TTL 15 分钟；未知 kid 时由调用方强制刷新（最小冷却 30 秒）。
fn jwks_cache() -> &'static Mutex<HashMap<String, (Jwks, Instant)>> {
    static C: std::sync::OnceLock<Mutex<HashMap<String, (Jwks, Instant)>>> =
        std::sync::OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

async fn fetch_jwks(uri: &str, force: bool) -> Result<Jwks, AppError> {
    {
        let cache = jwks_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((jwks, fetched)) = cache.get(uri) {
            let age = fetched.elapsed();
            if age < StdDuration::from_secs(900) && !(force && age >= StdDuration::from_secs(30)) {
                return Ok(jwks.clone());
            }
        }
    }
    let doc: Jwks = shared_client()
        .get(uri)
        .send()
        .await
        .map_err(|e| AppError::Internal(e.into()))?
        .error_for_status()
        .map_err(|_| AppError::Unauthorized)?
        .json()
        .await
        .map_err(|_| AppError::Unauthorized)?;
    jwks_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(uri.to_string(), (doc.clone(), Instant::now()));
    Ok(doc)
}

#[derive(Debug, Clone, Deserialize)]
struct Jwks {
    keys: Vec<Jwk>,
}

#[derive(Debug, Clone, Deserialize)]
struct Jwk {
    kid: Option<String>,
    #[serde(default)]
    kty: Option<String>,
    #[serde(default)]
    n: Option<String>,
    #[serde(default)]
    e: Option<String>,
    #[serde(default)]
    x: Option<String>,
    #[serde(default)]
    y: Option<String>,
}

/// 验签 id_token（RS256/RS384/ES256 + JWKS 缓存），并校验 iss/aud/exp/nonce。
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
    let alg = header.alg;
    let mut jwks = fetch_jwks(&discovery.jwks_uri, false).await?;
    let found = jwks
        .keys
        .iter()
        .find(|k| k.kid.as_deref() == Some(kid.as_str()));
    if found.is_none() {
        // 未知 kid：强制刷新一次（内部最小冷却 30 秒，防 IdP 轮换窗口与滥用刷新）。
        jwks = fetch_jwks(&discovery.jwks_uri, true).await?;
    }
    let jwk = jwks
        .keys
        .iter()
        .find(|k| k.kid.as_deref() == Some(kid.as_str()))
        .ok_or(AppError::Unauthorized)?;
    // kty 与算法族一致性（防算法混淆）：EC 仅 ES256、RSA 仅 RS 系列。
    if let Some(kty) = jwk.kty.as_deref() {
        let ok = matches!((kty, alg), ("EC", jsonwebtoken::Algorithm::ES256))
            || (kty == "RSA"
                && matches!(
                    alg,
                    jsonwebtoken::Algorithm::RS256
                        | jsonwebtoken::Algorithm::RS384
                        | jsonwebtoken::Algorithm::RS512
                ));
        if !ok {
            return Err(AppError::Unauthorized);
        }
    }
    let key = match alg {
        jsonwebtoken::Algorithm::RS256
        | jsonwebtoken::Algorithm::RS384
        | jsonwebtoken::Algorithm::RS512 => {
            let (n, e) = (
                jwk.n.as_deref().ok_or(AppError::Unauthorized)?,
                jwk.e.as_deref().ok_or(AppError::Unauthorized)?,
            );
            jsonwebtoken::DecodingKey::from_rsa_components(n, e)
                .map_err(|_| AppError::Unauthorized)?
        }
        jsonwebtoken::Algorithm::ES256 => {
            let (x, y) = (
                jwk.x.as_deref().ok_or(AppError::Unauthorized)?,
                jwk.y.as_deref().ok_or(AppError::Unauthorized)?,
            );
            jsonwebtoken::DecodingKey::from_ec_components(x, y)
                .map_err(|_| AppError::Unauthorized)?
        }
        _ => return Err(AppError::Unauthorized),
    };
    let mut validation = jsonwebtoken::Validation::new(alg);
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
