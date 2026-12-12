//! 租户数据导出回归（F5，真库完整 Router）：数据包结构、敏感列脱除、CRM 明文解密导出。
//!
//! 运行（专用测试库）：
//! ```powershell
//! $env:DATABASE_URL="postgres://zcadmin:zcadmin@127.0.0.1:5432/zcadmin_itest"
//! $env:AUTH_FORCE_PASSWORD_CHANGE="false"
//! cargo test -p server --test tenant_export -- --ignored --test-threads=1
//! ```

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;

use plugin_crm as _;
use plugin_demo as _;

async fn call_raw(
    router: &axum::Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Vec<u8>) {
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
    let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024 * 1024)
        .await
        .unwrap();
    (status, bytes.to_vec())
}

async fn call_json(
    router: &axum::Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let (s, bytes) = call_raw(router, method, uri, cookie, body).await;
    (s, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

async fn login_cookie(router: &axum::Router) -> String {
    let req = Request::builder()
        .method("POST")
        .uri("/api/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "username": "admin", "password": "admin123456", "tenant": "default" })
                .to_string(),
        ))
        .unwrap();
    let resp = router.clone().oneshot(req).await.expect("login");
    assert_eq!(resp.status(), StatusCode::OK);
    resp.headers()
        .get(header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap_or("").to_string())
        .unwrap_or_default()
}

#[tokio::test]
#[ignore = "需要真实 PostgreSQL（DATABASE_URL，专用测试库）"]
async fn tenant_export_bundle_redacts_and_decrypts_crm() {
    let url = std::env::var("DATABASE_URL").expect("必须设置 DATABASE_URL");
    std::env::set_var("DATABASE_URL", url);
    let config = kernel::config::Config::load("config/default.toml").expect("config");
    let app = kernel::app::build(config).await.expect("build app");
    let router = &app.router;
    let admin = login_cookie(router).await;

    let (s, tenants) = call_json(
        router,
        "GET",
        "/api/system/tenants?page=1&size=10",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{tenants}");
    let rows = tenants["data"]["data"]
        .as_array()
        .or_else(|| tenants["data"].as_array())
        .expect("rows");
    let tenant = rows
        .iter()
        .find(|r| r["code"] == "default")
        .expect("default tenant");
    let tenant_id = tenant["id"].as_str().unwrap().to_string();

    let suffix = &uuid::Uuid::now_v7().simple().to_string()[..8];
    let (s, created) = call_json(
        router,
        "POST",
        "/api/crm/customers",
        Some(&admin),
        Some(json!({
            "code": format!("EXP{suffix}"),
            "name": "导出测试客户",
            "phone": "13611112222",
            "email": "export@example.com"
        })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{created}");

    let (s, bytes) = call_raw(
        router,
        "POST",
        &format!("/api/system/tenants/{tenant_id}/export-data"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "export status");
    let bundle: Value = serde_json::from_slice(&bytes).expect("bundle json");
    assert_eq!(bundle["format"], "zcadmin-tenant-export-v1");
    assert_eq!(bundle["tenant"]["code"], "default");

    let users = bundle["tables"]["sys.sys_user"]
        .as_array()
        .expect("users table");
    assert!(!users.is_empty());
    assert!(
        users.iter().all(|u| u["password_hash"] == "***"),
        "password_hash 必须脱除"
    );

    let customers = bundle["tables"]["crm.customer"]
        .as_array()
        .expect("customers");
    let mine = customers
        .iter()
        .find(|c| c["code"] == format!("EXP{suffix}"))
        .expect("exported customer");
    assert_eq!(mine["phone"], "13611112222", "CRM 电话应解密导出: {mine}");
    assert_eq!(mine["email"], "export@example.com");
    assert!(mine.get("phone_enc").is_none(), "不应包含密文列: {mine}");
    assert!(mine.get("phone_blind").is_none());
}
