//! 集成测试共享夹具（供 smoke 等测试复用）。

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use serde_json::Value;
use tower::ServiceExt;

/// 发起一次请求并返回 (状态码, JSON 响应体)。
pub async fn call(
    router: &axum::Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(c) = cookie {
        builder = builder.header(header::COOKIE, c);
    }
    let request = match body {
        Some(v) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(v.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };

    let response = router.clone().oneshot(request).await.expect("request");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .expect("body");
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, json)
}

/// 在告警列表里按 `action` 精确查找告警 id。
///
/// # 为什么要有界翻页
///
/// 开发库会累积历史告警（反复跑测试、其他用例也会写入）。如果只看第一页，
/// 新告警会随着历史数据增长被挤出窗口，表现为「代码没坏但测试红了」。
/// 这里按 `created_at DESC` 翻页查找，最多 20 页（200 条）——足够覆盖本次运行，
/// 又不会在异常情况下无限循环。
///
/// 同时保留了对**列表接口**的覆盖（而不是直接查库），因为它本身也在被测范围内。
pub async fn find_alert_id(router: &axum::Router, cookie: &str, action: &str) -> String {
    const PAGE_SIZE: usize = 10;
    const MAX_PAGES: usize = 20;

    for page in 1..=MAX_PAGES {
        let uri = format!("/api/system/audit-alerts?page={page}&size={PAGE_SIZE}");
        let (status, body) = call(router, "GET", &uri, Some(cookie), None).await;
        assert_eq!(status, StatusCode::OK, "audit alerts failed: {body}");

        let Some(items) = body["data"]["data"].as_array() else {
            panic!("告警列表结构异常: {body}");
        };
        if let Some(id) = items
            .iter()
            .find(|a| a["action"].as_str() == Some(action))
            .and_then(|a| a["id"].as_str())
        {
            return id.to_string();
        }
        // 数据不足一页说明已经到底，不必继续翻
        if items.len() < PAGE_SIZE {
            break;
        }
    }
    panic!("告警未生成：在前 {MAX_PAGES} 页中找不到 action={action}");
}

pub async fn call_bearer(router: &axum::Router, uri: &str, token: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("GET")
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let response = router.clone().oneshot(request).await.expect("request");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .expect("body");
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, json)
}
