//! 多维度接口限流（P1-4）：固定窗口、进程内计数、双层桶。
//!
//! - `login`：IP 桶（默认 120/min，企业 NAT 共用出口不误伤）+ (租户,用户名) 桶（默认 10/min）；
//! - `heavy`：主体桶（会话 Cookie / Bearer 指纹，默认 30/min）+ IP 兜底桶（主体上限 ×10）。
//!   同 IP 不同登录用户互不抢占主体额度；未认证请求回退 IP 桶。
//!
//! 阈值统一来自 [`crate::config::RateLimitConfig`]，启动时经 [`install`] 安装快照，
//! 热路径零环境变量读取。客户端 IP 只取 `ClientMeta`（禁止直读 XFF）。
//! 多实例各自计数（实际阈值 = 单实例 × 实例数），全局精确限流需另行 ADR 选型。

use axum::body::Body;
use axum::http::{header, Request};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// 固定窗口长度。
const WINDOW: Duration = Duration::from_secs(60);

/// 启动期安装的阈值快照。
#[derive(Debug, Clone, Copy)]
struct Limits {
    login_ip: u32,
    login_account: u32,
    heavy_principal: u32,
    heavy_ip: u32,
}

fn limits() -> Limits {
    static LIMITS: OnceLock<Limits> = OnceLock::new();
    *LIMITS.get_or_init(|| Limits {
        login_ip: 120,
        login_account: 10,
        heavy_principal: 30,
        heavy_ip: 300,
    })
}

/// 由 `app::build` 在启动时调用（幂等，首次安装生效）。
pub fn install(cfg: &crate::config::RateLimitConfig) {
    static LIMITS: OnceLock<Limits> = OnceLock::new();
    let _ = LIMITS.set(Limits {
        login_ip: cfg.login_per_min.max(1),
        login_account: cfg.login_account_per_min.max(1),
        heavy_principal: cfg.heavy_per_min.max(1),
        heavy_ip: cfg.heavy_per_min.saturating_mul(10).max(1),
    });
}

/// 单桶计数。
struct Bucket {
    window_start: Instant,
    count: u32,
}

static BUCKETS: OnceLock<Mutex<HashMap<String, Bucket>>> = OnceLock::new();

/// 尝试占用一个名额：放行返回 `None`，超限返回窗口剩余秒数（Retry-After）。
fn try_acquire(
    map: &mut HashMap<String, Bucket>,
    key: &str,
    now: Instant,
    limit: u32,
) -> Option<u64> {
    let bucket = map.entry(key.to_string()).or_insert(Bucket {
        window_start: now,
        count: 0,
    });
    if now.duration_since(bucket.window_start) >= WINDOW {
        bucket.window_start = now;
        bucket.count = 0;
    }
    if bucket.count >= limit {
        let elapsed = now.duration_since(bucket.window_start).as_secs();
        return Some(WINDOW.as_secs().saturating_sub(elapsed).max(1));
    }
    bucket.count += 1;
    None
}

/// 依次检查多层桶（任一超限即整体拒绝），返回 Retry-After 秒数。
fn check_keys(keys: &[(String, u32)], now: Instant) -> Option<u64> {
    let map = BUCKETS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    if guard.len() > 10_000 {
        guard.retain(|_, b| now.duration_since(b.window_start) < WINDOW);
    }
    for (key, limit) in keys {
        if let Some(retry) = try_acquire(&mut guard, key, now, *limit) {
            return Some(retry);
        }
    }
    None
}

fn client_ip(req: &Request<Body>) -> String {
    req.extensions()
        .get::<crate::client_ip::ClientMeta>()
        .and_then(|meta| meta.ip.clone())
        .unwrap_or_else(|| "unknown".to_string())
}

/// 主体指纹：会话 Cookie 或 Bearer 令牌的 SHA-256 前缀（不存明文凭据）。
fn principal_fingerprint(req: &Request<Body>) -> Option<String> {
    let raw = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::to_owned)
        .or_else(|| {
            req.headers()
                .get(header::COOKIE)
                .and_then(|v| v.to_str().ok())
                .and_then(|cookies| {
                    cookies.split(';').find_map(|c| {
                        let c = c.trim();
                        c.strip_prefix("zcadmin_token=").map(str::to_owned)
                    })
                })
        })?;
    let hex: String = Sha256::digest(raw.as_bytes())
        .iter()
        .take(12)
        .map(|b| format!("{b:02x}"))
        .collect();
    Some(hex)
}

fn reject(class: &str, retry_after: u64) -> Response {
    metrics::counter!("rate_limited_total", "class" => class.to_owned()).increment(1);
    let mut response = crate::error::AppError::RateLimited.into_response();
    if let Ok(value) = axum::http::HeaderValue::from_str(&retry_after.to_string()) {
        response.headers_mut().insert(header::RETRY_AFTER, value);
    }
    response
}

/// 登录限流：IP 桶 + (租户,用户名) 桶。用户名从 JSON 请求体提取（小体缓冲后重建）。
pub async fn login(req: Request<Body>, next: Next) -> Response {
    let lim = limits();
    let ip = client_ip(&req);
    let mut acct_key: Option<String> = None;
    let mut req = req;
    if req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("application/json"))
    {
        let (parts, body) = req.into_parts();
        match axum::body::to_bytes(body, 8192).await {
            Ok(bytes) => {
                if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                    let username = value.get("username").and_then(|v| v.as_str()).unwrap_or("");
                    let tenant = value
                        .get("tenant")
                        .or_else(|| value.get("tenantCode"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if !username.is_empty() {
                        acct_key = Some(format!("login-acct|{tenant}|{username}"));
                    }
                }
                req = axum::http::Request::from_parts(parts, Body::from(bytes));
            }
            Err(_) => {
                // 超过 8 KiB 的登录体不予缓冲提取账号维度（IP 桶仍生效），以空体继续交由 handler 报错。
                req = axum::http::Request::from_parts(parts, Body::empty());
            }
        }
    }
    let mut keys = vec![(format!("login-ip|{ip}"), lim.login_ip)];
    if let Some(k) = acct_key {
        keys.push((k, lim.login_account));
    }
    if let Some(retry) = check_keys(&keys, Instant::now()) {
        tracing::warn!(ip = %ip, "登录请求被限流");
        return reject("login", retry);
    }
    next.run(req).await
}

/// 登录辅助接口限流（验证码开关查询与签发）：独立 IP 桶，不占用登录尝试额度。
pub async fn captcha(req: Request<Body>, next: Next) -> Response {
    let lim = limits();
    let ip = client_ip(&req);
    if let Some(retry) = check_keys(
        &[(format!("captcha-ip|{ip}"), lim.login_ip)],
        Instant::now(),
    ) {
        tracing::warn!(ip = %ip, "验证码接口被限流");
        return reject("captcha", retry);
    }
    next.run(req).await
}

/// 高成本接口限流：主体桶 + IP 兜底桶。
pub async fn heavy(req: Request<Body>, next: Next) -> Response {
    let lim = limits();
    let ip = client_ip(&req);
    // 桶键必须互不相同：同一键重复检查会重复递增并叠加收紧。
    // 已认证：主体桶（30）+ IP 兜底桶（300）；未认证：独立匿名 IP 桶（30）。
    let keys = match principal_fingerprint(&req) {
        Some(fp) => vec![
            (format!("heavy-principal|{fp}"), lim.heavy_principal),
            (format!("heavy-ip|{ip}"), lim.heavy_ip),
        ],
        None => vec![(format!("heavy-ip-anon|{ip}"), lim.heavy_principal)],
    };
    if let Some(retry) = check_keys(&keys, Instant::now()) {
        tracing::warn!(ip = %ip, "高成本请求被限流");
        return reject("heavy", retry);
    }
    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_within_limit_and_blocks_after() {
        let mut map = HashMap::new();
        let t0 = Instant::now();
        for _ in 0..3 {
            assert!(try_acquire(&mut map, "1.2.3.4", t0, 3).is_none());
        }
        assert_eq!(try_acquire(&mut map, "1.2.3.4", t0, 3), Some(60));
        assert!(try_acquire(&mut map, "5.6.7.8", t0, 3).is_none());
    }

    #[test]
    fn window_resets_after_expiry() {
        let mut map = HashMap::new();
        let t0 = Instant::now();
        assert!(try_acquire(&mut map, "ip", t0, 1).is_none());
        assert!(try_acquire(&mut map, "ip", t0, 1).is_some());
        assert!(try_acquire(&mut map, "ip", t0 + WINDOW, 1).is_none());
    }

    #[test]
    fn login_and_heavy_buckets_are_independent() {
        let mut map = HashMap::new();
        let t0 = Instant::now();
        assert!(try_acquire(&mut map, "login|1.2.3.4", t0, 1).is_none());
        assert!(try_acquire(&mut map, "login|1.2.3.4", t0, 1).is_some());
        assert!(try_acquire(&mut map, "heavy|1.2.3.4", t0, 1).is_none());
    }

    #[test]
    fn retry_after_counts_down_within_window() {
        let mut map = HashMap::new();
        let t0 = Instant::now();
        assert!(try_acquire(&mut map, "ip", t0, 1).is_none());
        assert_eq!(
            try_acquire(&mut map, "ip", t0 + Duration::from_secs(45), 1),
            Some(15)
        );
    }
}
