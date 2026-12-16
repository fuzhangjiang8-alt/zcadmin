//! 中间件装配辅助：CORS 策略与生效并发上限（从 `app` 拆出，控制单文件行数）。

use crate::config::Config;
use anyhow::Context;
use axum::http::{header, HeaderName, HeaderValue, Method};
use tower_http::cors::{AllowOrigin, CorsLayer};

/// 计算实际生效的并发上限。
///
/// 配置为 0（未设置）时按 CPU 核数推导：每核 8 个并发，下限 32、上限 1024。
/// 这个值的意义是「保护进程」，不是「追求吞吐」——真正的吞吐上限由连接池决定。
pub(crate) fn effective_concurrency(configured: usize) -> usize {
    if configured > 0 {
        return configured;
    }
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    (cores * 8).clamp(32, 1024)
}

/// 构造 CORS 策略。
///
/// 必须 `allow_credentials(true)`，否则浏览器不会带上会话 Cookie。
/// 注意：开启凭证后**不能**使用 `*` 通配源，必须是显式白名单。
pub(crate) fn build_cors(config: &Config) -> anyhow::Result<CorsLayer> {
    let mut origins = Vec::with_capacity(config.server.cors_origins.len());
    for origin in &config.server.cors_origins {
        let value = origin
            .parse::<HeaderValue>()
            .with_context(|| format!("非法的 CORS 源: {origin}"))?;
        origins.push(value);
    }
    anyhow::ensure!(!origins.is_empty(), "server.cors_origins 不能为空");

    Ok(CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_credentials(true)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            header::ACCEPT,
            // 预留：若将来启用双提交 CSRF token（当前用 Origin/Sec-Fetch-Site 校验），
            // 前端必须能带这个头，否则预检会失败。
            HeaderName::from_static("x-csrf-token"),
            HeaderName::from_static("x-request-id"),
        ]))
}
