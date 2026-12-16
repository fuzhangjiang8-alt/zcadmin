//! 应用凭据（AppCredential）可选 HMAC 签名校验与防重放缓存（从 `auth_pat` 拆出，控制单文件 ≤ 300 行）。
//!
//! - v1 兼容签名：`HMAC-SHA256(secret, "{app_id}\n{ts}\n{METHOD}\n{full_path}")`；
//! - v2 增强签名：`HMAC-SHA256(secret, "v2\n{app_id}\n{ts}\n{nonce}\n{METHOD}\n{full_path}\n{sorted_query}\n{body_sha256}")`，
//!   覆盖查询参数排序防篡改、请求体摘要绑定与 10 分钟 Nonce 一次性消费防重放。

use axum::http::request::Parts;
use chrono::Utc;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use uuid::Uuid;

use crate::error::AppError;
use crate::state::AppState;

const NONCE_WINDOW: Duration = Duration::from_secs(600);
static NONCE_CACHE: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();

/// 校验可选的 HMAC 请求新鲜度签名（未携带任何签名头时放行，保持内网 Bearer 直调兼容）。
pub(crate) fn verify_optional_hmac(
    state: &AppState,
    tenant_id: Uuid,
    user_id: Uuid,
    app_id: &str,
    secret_enc: &str,
    parts: &Parts,
) -> Result<(), AppError> {
    let ts_hdr = parts.headers.get("x-app-timestamp");
    let sig_hdr = parts.headers.get("x-app-signature");
    let nonce_hdr = parts.headers.get("x-app-nonce");
    let ver_hdr = parts
        .headers
        .get("x-app-sign-version")
        .and_then(|v| v.to_str().ok());
    if ts_hdr.is_none() && sig_hdr.is_none() && nonce_hdr.is_none() && ver_hdr.is_none() {
        return Ok(());
    }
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
        secret_enc,
        &crate::secret_field::aad(tenant_id, "sys_app_credential.secret", user_id),
    )
    .map_err(|_| AppError::Unauthorized)?;

    let orig_uri = parts
        .extensions
        .get::<axum::extract::OriginalUri>()
        .map(|u| &u.0)
        .unwrap_or(&parts.uri);
    let full_path = orig_uri.path();
    let is_v2 = ver_hdr == Some("v2") || nonce_hdr.is_some();
    // Nonce 仅在验签通过后才登记：先登记会让伪造请求提前烧掉受害方 Nonce（拒绝服务）。
    let mut nonce_key: Option<String> = None;
    let signing = if is_v2 {
        let nonce = nonce_hdr
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|n| (8..=128).contains(&n.len()) && n.chars().all(|c| c.is_ascii_graphic()))
            .ok_or(AppError::Unauthorized)?;
        nonce_key = Some(format!("{tenant_id}|{app_id}|{nonce}"));
        let query = canonical_query(orig_uri.query());
        // 优先用中间件对真实请求体计算的摘要；仅无中间件注入时回退请求头声明（兼容测试直调）。
        let body_sha = parts
            .extensions
            .get::<AppBodySha256>()
            .map(|e| e.0.clone())
            .unwrap_or_else(|| {
                parts
                    .headers
                    .get("x-app-content-sha256")
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.trim().to_ascii_lowercase())
                    .unwrap_or_default()
            });
        format!(
            "v2\n{app_id}\n{ts}\n{nonce}\n{}\n{full_path}\n{query}\n{body_sha}",
            parts.method
        )
    } else {
        format!("{app_id}\n{ts}\n{}\n{full_path}", parts.method)
    };
    let expected = hmac_hex(plain_secret.as_bytes(), signing.as_bytes());
    let provided = sig_raw.to_str().unwrap_or("").trim().to_ascii_lowercase();
    if !crate::crypto::constant_time_eq(expected.as_bytes(), provided.as_bytes()) {
        return Err(AppError::Unauthorized);
    }
    // 验签通过后才登记 Nonce 并在同一临界区判重，防止伪造请求烧号与并发重放穿透。
    if let Some(key) = nonce_key {
        if !consume_nonce(&key, Instant::now()) {
            return Err(AppError::Unauthorized);
        }
    }
    Ok(())
}

/// 服务端计算的请求体 SHA-256（十六进制），由中间件注入扩展。
#[derive(Clone)]
pub(crate) struct AppBodySha256(pub String);

/// v2 签名请求体摘要中间件：仅当请求带 v2/nonce 头时缓冲请求体（上限 4 MiB）、计算
/// 真实 SHA-256 并注入 [`AppBodySha256`] 扩展后重建请求；其余请求零开销透传。
/// 超限返回校验错误。注意：无此中间件的路径（如单元测试直调 extractor）才回退请求头声明值。
pub(crate) async fn inject_body_sha(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let is_v2 = req
        .headers()
        .get("x-app-sign-version")
        .and_then(|v| v.to_str().ok())
        == Some("v2")
        || req.headers().contains_key("x-app-nonce");
    if !is_v2 {
        return next.run(req).await;
    }
    let (mut parts, body) = req.into_parts();
    let bytes = match axum::body::to_bytes(body, 4 * 1024 * 1024).await {
        Ok(b) => b,
        Err(_) => {
            return crate::error::AppError::Validation("v2 签名请求体超过 4 MiB 上限".into())
                .into_response()
        }
    };
    use sha2::{Digest, Sha256};
    let hex: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    parts.extensions.insert(AppBodySha256(hex));
    let rebuilt = axum::extract::Request::from_parts(parts, axum::body::Body::from(bytes));
    next.run(rebuilt).await
}

/// 规范化排序 URL Query 参数，防止签名请求在传输途中被篡改分页或过滤条件。
pub(crate) fn canonical_query(raw: Option<&str>) -> String {
    let Some(q) = raw.filter(|s| !s.is_empty()) else {
        return String::new();
    };
    let mut pairs: Vec<&str> = q.split('&').filter(|p| !p.is_empty()).collect();
    pairs.sort_unstable();
    pairs.join("&")
}

/// 登记并校验 10 分钟窗口内的一次性 Nonce；重复出现立即返回 `false`。
pub(crate) fn consume_nonce(key: &str, now: Instant) -> bool {
    let cache = NONCE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if guard.len() >= 50_000 {
        guard.retain(|_, seen| now.saturating_duration_since(*seen) < NONCE_WINDOW);
    }
    if let Some(prev) = guard.get(key) {
        if now.saturating_duration_since(*prev) < NONCE_WINDOW {
            return false;
        }
    }
    guard.insert(key.to_string(), now);
    true
}

fn hmac_hex(key: &[u8], data: &[u8]) -> String {
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    let Ok(mut mac) = <Hmac<Sha256> as Mac>::new_from_slice(key) else {
        return String::new();
    };
    mac.update(data);
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{canonical_query, consume_nonce};
    use std::time::{Duration, Instant};

    #[test]
    fn canonical_query_sorts_parameters_deterministically() {
        assert_eq!(canonical_query(None), "");
        assert_eq!(canonical_query(Some("")), "");
        assert_eq!(
            canonical_query(Some("size=20&page=1&keyword=abc")),
            "keyword=abc&page=1&size=20"
        );
    }

    #[test]
    fn nonce_replay_is_rejected_within_window_and_allowed_after_expiry() {
        let t0 = Instant::now();
        let key = format!("test-nonce-{}", uuid::Uuid::now_v7());
        assert!(consume_nonce(&key, t0), "首次使用应放行");
        assert!(
            !consume_nonce(&key, t0 + Duration::from_secs(10)),
            "窗口内重放必须拒绝"
        );
        assert!(
            consume_nonce(&key, t0 + Duration::from_secs(601)),
            "超过 10 分钟窗口后应允许重新登记"
        );
    }
}
