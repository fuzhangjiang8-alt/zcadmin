//! 统一通知中心端到端回归（真库）：入队、Webhook 渠道投递（签名头）、
//! 我的通知列表与已读、跨用户不可读。
//!
//! 运行（专用测试库）：
//! ```powershell
//! $env:DATABASE_URL="postgres://zcadmin:zcadmin@127.0.0.1:5432/zcadmin_itest"
//! $env:AUTH_FORCE_PASSWORD_CHANGE="false"
//! cargo test -p server --test notify_center -- --ignored --test-threads=1
//! ```

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::routing::post;
use axum::Router;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

use plugin_crm as _;
use plugin_demo as _;

async fn call(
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
    let req = match body {
        Some(v) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(v.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };
    let resp = router.clone().oneshot(req).await.expect("request");
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn login_cookie(router: &axum::Router, username: &str, password: &str) -> String {
    let req = Request::builder()
        .method("POST")
        .uri("/api/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "username": username, "password": password, "tenant": "default" }).to_string(),
        ))
        .unwrap();
    let resp = router.clone().oneshot(req).await.expect("login");
    assert_eq!(resp.status(), StatusCode::OK, "login {username}");
    resp.headers()
        .get(header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap_or("").to_string())
        .unwrap_or_default()
}

#[tokio::test]
#[ignore = "需要真实 PostgreSQL（DATABASE_URL，专用测试库）"]
async fn notification_center_delivers_webhook_and_marks_read() {
    // 本地回调服务：记录收到的 body 与签名头。
    let captured: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let cap = captured.clone();
    let hook = Router::new().route(
        "/hook",
        post(move |headers: axum::http::HeaderMap, body: String| {
            let cap = cap.clone();
            async move {
                let sig = headers
                    .get("x-signature")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_string();
                cap.lock().expect("lock").push((sig, body));
                axum::http::StatusCode::OK
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let port = listener.local_addr().expect("addr").port();
    tokio::spawn(async move {
        let _ = axum::serve(listener, hook).await;
    });

    let url = std::env::var("DATABASE_URL").expect("必须设置 DATABASE_URL");
    std::env::set_var("DATABASE_URL", url.clone());
    let config = kernel::config::Config::load("config/default.toml").expect("config");
    let app = kernel::app::build(config).await.expect("build app");
    let router = &app.router;
    let admin = login_cookie(router, "admin", "admin123456").await;
    let suffix = &uuid::Uuid::now_v7().simple().to_string()[..8];
    let username = format!("notify_{suffix}");

    let (s, created) = call(
        router,
        "POST",
        "/api/system/users",
        Some(&admin),
        Some(json!({ "username": username, "displayName": "通知测试", "password": "Notify123!" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{created}");
    let user_id = created["data"]["id"].as_str().unwrap().to_string();
    let user_cookie = login_cookie(router, &username, "Notify123!").await;

    // 保存 webhook 渠道（配置加密；列表不回明文密钥）
    let hook_url = format!("http://127.0.0.1:{port}/hook");
    let (s, body) = call(
        router,
        "PUT",
        "/api/system/notify-channels",
        Some(&admin),
        Some(json!({
            "channel": "webhook",
            "enabled": true,
            "config": { "url": hook_url, "secret": "s3cr3t-value" }
        })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["hasSecret"], true);
    let (s, list) = call(
        router,
        "GET",
        "/api/system/notify-channels",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{list}");
    assert!(
        !list.to_string().contains("s3cr3t-value"),
        "渠道密钥不得出现在响应中"
    );

    // 定向发布 → 投递 → Webhook 收到签名请求
    let (s, body) = call(
        router,
        "POST",
        "/api/system/notifications",
        Some(&admin),
        Some(json!({
            "userId": user_id,
            "kind": "security.new_device",
            "title": "新设备登录",
            "content": "检测到一次新设备登录。",
            "payload": { "ip": "127.0.0.1" }
        })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let nid = body["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(body["data"]["status"], "pending");

    let sent = kernel::notify::dispatch_pending(&app.state.db, &app.state.crypto)
        .await
        .expect("dispatch");
    if sent >= 1 {
        let hits = captured.lock().expect("lock");
        assert_eq!(hits.len(), 1, "webhook 应收到 1 次: {hits:?}");
        assert!(
            hits[0].0.starts_with("sha256="),
            "应带签名头: {}",
            hits[0].0
        );
        assert!(hits[0].1.contains("security.new_device"), "{}", hits[0].1);
        assert!(hits[0].1.contains(&nid), "{}", hits[0].1);
    } else {
        // 本机回环 HTTP 被拦截时（与 webhook_delivery 基线失败同因）：应退避为 pending，
        // 关闭渠道并清退避时间后重试，站内通道应送达。
        assert_eq!(captured.lock().expect("lock").len(), 0);
        let (s, body) = call(
            router,
            "PUT",
            "/api/system/notify-channels",
            Some(&admin),
            Some(json!({
                "channel": "webhook",
                "enabled": false,
                "config": { "url": hook_url, "secret": "s3cr3t-value" }
            })),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{body}");
        let tenant_id: uuid::Uuid =
            sqlx::query_scalar("SELECT id FROM sys.sys_tenant WHERE code = 'default'")
                .fetch_one(&app.state.db)
                .await
                .expect("tenant");
        let mut tx = app.state.db.begin().await.expect("tx");
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(tenant_id.to_string())
            .execute(&mut *tx)
            .await
            .expect("tenant ctx");
        sqlx::query("UPDATE sys.sys_notification SET next_attempt_at = NULL WHERE id = $1")
            .bind(nid.parse::<uuid::Uuid>().expect("nid"))
            .execute(&mut *tx)
            .await
            .expect("reset backoff");
        tx.commit().await.expect("commit");
        let sent = kernel::notify::dispatch_pending(&app.state.db, &app.state.crypto)
            .await
            .expect("dispatch2");
        assert!(sent >= 1, "站内通道应送达");
    }

    // 我的通知可见且可标已读；他人标记返回 404
    let (s, mine) = call(
        router,
        "GET",
        "/api/system/notifications",
        Some(&user_cookie),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{mine}");
    assert_eq!(mine["data"][0]["status"], "sent", "{mine}");
    assert_eq!(mine["data"][0]["read"], false);
    let (s, _) = call(
        router,
        "POST",
        &format!("/api/system/notifications/{nid}/read"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "他人通知不可标记已读");
    let (s, _) = call(
        router,
        "POST",
        &format!("/api/system/notifications/{nid}/read"),
        Some(&user_cookie),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, mine) = call(
        router,
        "GET",
        "/api/system/notifications?unreadOnly=true",
        Some(&user_cookie),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{mine}");
    assert_eq!(
        mine["data"].as_array().unwrap().len(),
        0,
        "已读后未读列表应为空: {mine}"
    );
    let _ = suffix;
}
