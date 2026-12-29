//! IoT 和 IM 的正式迁移、会话、权限及租户隔离回归。只在一次性 sqlx 测试库运行。
#![cfg(all(feature = "plugin-iot", feature = "plugin-im"))]

use axum::{
    body::{to_bytes, Body},
    http::{header, Request},
    Router,
};
use kernel::{config::Config, plugin::Plugin, session::Session, tenant::TenantTx, AppState};
use serde_json::{json, Value};
use sqlx::{migrate::Migrator, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

#[path = "iot_im/control.rs"]
mod control;
#[path = "iot_im/origin.rs"]
mod origin;

static KERNEL: Migrator = sqlx::migrate!("../../crates/kernel/migrations");

// 建立独立租户与两套真实路由，不使用生产配置。
async fn prepare(pool: &PgPool) -> (AppState, Router, Uuid, Uuid) {
    let mut routes = Router::new();
    kernel::db::ensure_schema(pool, "sys").await.unwrap();
    kernel::db::run_migrations(pool, "sys", &KERNEL)
        .await
        .unwrap();
    for plugin in [&plugin_iot::IotPlugin as &dyn Plugin, &plugin_im::ImPlugin] {
        let id = plugin.meta().id;
        kernel::db::ensure_schema(pool, id).await.unwrap();
        kernel::db::run_migrations(pool, id, plugin.migrations().unwrap())
            .await
            .unwrap();
        routes = routes.nest(&format!("/{id}"), plugin.routes());
    }
    let a = Uuid::now_v7();
    let b = Uuid::now_v7();
    sqlx::query("INSERT INTO sys.sys_tenant(id,code,name,status) VALUES ($1,'plant','plant','active'),($2,'other','other','active')")
        .bind(a).bind(b).execute(pool).await.unwrap();
    let mut cfg = Config::default();
    cfg.storage.local_dir = std::env::temp_dir()
        .join(format!("zc-iot-im-{a}"))
        .display()
        .to_string();
    let state = AppState::new(pool.clone(), cfg).unwrap();
    (state.clone(), routes.with_state(state), a, b)
}

/// 创建带范围权限的真实会话，供 Router 构造认证请求。
async fn login(
    state: &AppState,
    tenant: Uuid,
    user: Uuid,
    scope: &str,
    permissions: &[&str],
) -> String {
    let mut tx = TenantTx::begin_tenant(&state.db, tenant)
        .await
        .expect("tenant tx");
    sqlx::query("INSERT INTO sys.sys_user (id, tenant_id, username, display_name, password_hash) VALUES ($1, $2, $3, 'Plugin test', 'unused')")
        .bind(user).bind(tenant).bind(user.to_string()).execute(&mut *tx).await.expect("user");
    tx.commit().await.expect("commit");
    let now = sqlx::types::chrono::Utc::now();
    state
        .sessions
        .create(
            Session {
                id: Uuid::now_v7(),
                user_id: user,
                tenant_id: tenant,
                dept_id: None,
                data_scope: scope.into(),
                username: user.to_string(),
                permissions: permissions.iter().map(|p| p.to_string()).collect(),
                must_change_password: false,
                created_at: now,
                last_seen_at: now,
                authenticated_at: now,
                stepped_up_at: None,
                expires_at: now + std::time::Duration::from_secs(600),
                ip: None,
                user_agent: None,
            },
            false,
        )
        .await
        .expect("session")
}

// 用真实 Cookie 请求并验证状态码，包括无权限、不可见和冲突。
async fn call(router: &Router, token: &str, path: &str, payload: Value, status: u16) -> Value {
    call_from(router, token, path, payload, status, "test-client").await
}

/// 使用指定的请求来源，保留原始登录会话环境。
async fn call_from(
    router: &Router,
    token: &str,
    path: &str,
    payload: Value,
    status: u16,
    agent: &str,
) -> Value {
    let req = if payload.is_null() {
        Request::get(path)
    } else {
        Request::post(path)
    };
    let req = req
        .header(header::USER_AGENT, agent)
        .header(header::COOKIE, format!("zcadmin_token={token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap();
    let res = router.clone().oneshot(req).await.unwrap();
    let got = res.status();
    let bytes = to_bytes(res.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(got, status, "{path} {}", String::from_utf8_lossy(&bytes));
    let v: Value = serde_json::from_slice(&bytes).unwrap();
    v["data"].clone()
}

#[sqlx::test(migrations = false)]
#[ignore = "需要专用 PG 测试库和建库权限"]
async fn monitor_cycle(pool: PgPool) {
    let (state, r, t, other) = prepare(&pool).await;
    let a = login(&state, t, Uuid::now_v7(), "self", &["iot:*"]).await;
    let b = login(&state, t, Uuid::now_v7(), "self", &["iot:*"]).await;
    let c = login(&state, other, Uuid::now_v7(), "all", &["*"]).await;
    let view = login(&state, t, Uuid::now_v7(), "all", &["iot:device:list"]).await;
    let payload = json!({"code":"t-01","name":"机房","metric":"温度","unit":"°C","upper_limit":80});
    let id = call(&r, &a, "/iot/devices", payload.clone(), 200).await;
    call(&r, &a, "/iot/devices", payload, 409).await;
    let path = format!("/iot/devices/{}/readings", id.as_str().unwrap());
    let sample = |value| json!({"request_id":Uuid::now_v7(),"value":value});
    for who in [&b, &c] {
        call(&r, who, &path, Value::Null, 404).await;
        call(&r, who, &path, sample(1), 404).await;
    }
    call(&r, &view, &path, sample(81), 403).await;
    let first = sample(81);
    let (x, y) = tokio::join!(
        call(&r, &a, &path, first.clone(), 200),
        call(&r, &a, &path, first.clone(), 200)
    );
    assert_eq!(x, y);
    let ack = format!(
        "/iot/devices/{}/alarms/{}/ack",
        id.as_str().unwrap(),
        x.as_str().unwrap()
    );
    call(&r, &a, &ack, json!({}), 200).await;
    call(&r, &a, &path, sample(82), 200).await;
    let url = "/iot/devices?alarms=true&page=1&q=t-01";
    let d = call(&r, &a, url, Value::Null, 200).await;
    assert_eq!(d["items"][0]["alarm_id"], x);
    assert!(d["items"][0]["ack_at"].is_string());
    call(&r, &a, &path, sample(80), 200).await;
    assert_eq!(
        call(&r, &a, url, Value::Null, 200).await["items"],
        json!([])
    );
    call(&r, &a, &path, sample(85), 200).await;
    call(&r, &a, &ack, json!({}), 409).await;
    call(&r, &a, &path, first, 200).await;
    let rows = call(&r, &a, &path, Value::Null, 200).await;
    assert_eq!(rows.as_array().unwrap().len(), 4);
    assert_eq!(rows[0]["event"], "raised");
    assert_eq!(rows[1]["event"], "cleared");
    let history = "/iot/alarms?status=cleared";
    for who in [&b, &c] {
        assert_eq!(
            call(&r, who, history, Value::Null, 200).await["items"],
            json!([])
        );
    }
    let old = call(&r, &view, history, Value::Null, 200).await;
    assert_eq!(old["items"][0]["alarm_id"], x);
    assert_eq!(old["items"][0]["cleared_at"], rows[1]["created_at"]);
    assert!(old["items"][0]["ack_at"].is_string());
    let active = call(&r, &a, "/iot/alarms?status=pending", Value::Null, 200).await;
    assert_eq!(active["items"][0]["alarm_id"], rows[0]["id"]);
    call(&r, &a, "/iot/alarms?status=invalid", Value::Null, 422).await;
}

#[sqlx::test(migrations = false)]
#[ignore = "需要专用 PG 测试库和建库权限"]
async fn private_messages(pool: PgPool) {
    let (state, r, t, other) = prepare(&pool).await;
    let (alice, bob) = (Uuid::now_v7(), Uuid::now_v7());
    let a = login(&state, t, alice, "all", &["im:*"]).await;
    let b = login(&state, t, bob, "self", &["im:*"]).await;
    let stranger = login(&state, t, Uuid::now_v7(), "all", &["*"]).await;
    let outside = login(&state, other, Uuid::now_v7(), "all", &["*"]).await;
    let view = login(&state, t, Uuid::now_v7(), "all", &["im:message:list"]).await;
    let to_b = format!("/im/peers/{bob}/messages");
    let to_a = format!("/im/peers/{alice}/messages");
    let message = |s: &str| json!({"client_id":Uuid::now_v7(),"body":s});
    let msg = message("私聊内容");
    call(&r, &view, "/im/peers?directory=true", Value::Null, 403).await;
    let peers = call(
        &r,
        &a,
        &format!("/im/peers?directory=true&q={bob}"),
        Value::Null,
        200,
    )
    .await;
    assert_eq!(peers["items"][0]["id"], json!(bob));
    call(&r, &view, &to_b, msg.clone(), 403).await;
    call(&r, &outside, &to_b, msg.clone(), 404).await;
    call(&r, &b, &to_a, msg.clone(), 404).await;
    call(&r, &a, &to_b, message("  "), 422).await;
    let (x, y) = tokio::join!(
        call(&r, &a, &to_b, msg.clone(), 200),
        call(&r, &a, &to_b, msg.clone(), 200)
    );
    assert_eq!(x, y);
    let mut changed = msg;
    changed["body"] = json!("不同内容");
    call(&r, &a, &to_b, changed, 409).await;
    assert_eq!(
        call(&r, &stranger, &to_b, Value::Null, 200).await["items"],
        json!([])
    );
    let list = call(&r, &b, "/im/peers?page=1&directory=false", Value::Null, 200).await;
    assert_eq!(list["items"][0]["unread"], 1);
    let items = call(&r, &b, &to_a, Value::Null, 200).await;
    assert_eq!(items["items"][0]["body"], "私聊内容");
    call(&r, &a, &to_b, message("第二条"), 200).await;
    call(
        &r,
        &b,
        &format!("/im/peers/{alice}/read"),
        json!({"ids":[x]}),
        200,
    )
    .await;
    let items = call(&r, &a, &to_b, Value::Null, 200).await;
    assert!(items["items"][0]["read_at"].is_string());
    assert!(items["items"][1]["read_at"].is_null());
    let page = format!("{to_b}?before={}", items["items"][1]["seq"]);
    assert_eq!(
        call(&r, &a, &page, Value::Null, 200).await["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let unread = "/im/peers?unread_only=true";
    assert_eq!(
        call(&r, &b, unread, Value::Null, 200).await["items"][0]["unread"],
        1
    );
    let recall = format!(
        "/im/messages/{}/recall",
        items["items"][1]["id"].as_str().unwrap()
    );
    for who in [&b, &outside] {
        call(&r, who, &recall, json!({}), 404).await;
    }
    call(&r, &view, &recall, json!({}), 403).await;
    for _ in 0..2 {
        call(&r, &a, &recall, json!({}), 200).await;
    }
    let messages = call(&r, &b, &to_a, Value::Null, 200).await;
    assert_eq!(messages["items"][1]["body"], "");
    assert!(messages["items"][1]["recalled_at"].is_string());
    assert_eq!(
        call(&r, &b, unread, Value::Null, 200).await["items"],
        json!([])
    );
    sqlx::query(
        "UPDATE im.direct_message SET created_at=now()-interval '121 seconds' WHERE id=$1::uuid",
    )
    .bind(x.as_str().unwrap())
    .execute(&pool)
    .await
    .unwrap();
    call(
        &r,
        &a,
        &format!("/im/messages/{}/recall", x.as_str().unwrap()),
        json!({}),
        409,
    )
    .await;
    call(&r, &b, &to_a, message("回复"), 200).await;
    let ciphertext: String =
        sqlx::query_scalar("SELECT body_enc FROM im.direct_message ORDER BY seq LIMIT 1")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!ciphertext.contains("私聊内容"));
}
