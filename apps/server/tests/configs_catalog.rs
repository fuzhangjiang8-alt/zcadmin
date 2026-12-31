//! 参数配置（模块化配置中心）真库回归：目录同步、模块筛选、值类型校验、
//! 内置参数保护、自定义参数增删与公开/匿名站点参数接口。
//!
//! 运行（专用测试库）：
//! ```powershell
//! $env:DATABASE_URL="postgres://zcadmin_app@127.0.0.1:5432/zcadmin_itest"
//! $env:AUTH_FORCE_PASSWORD_CHANGE="false"
//! cargo test -p server --test configs_catalog -- --ignored --test-threads=1
//! ```

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use serde_json::{json, Value};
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

async fn build_app() -> kernel::app::App {
    let url = std::env::var("DATABASE_URL").expect("必须设置 DATABASE_URL");
    std::env::set_var("DATABASE_URL", url);
    let config = kernel::config::Config::load("config/default.toml").expect("config");
    kernel::app::build(config).await.expect("build app")
}

fn suffix() -> String {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_millis();
    format!("{millis}")
}

async fn find_config(router: &axum::Router, cookie: &str, key: &str) -> Value {
    let (status, body) = call(
        router,
        "GET",
        &format!("/api/system/configs?size=200&keyword={key}"),
        Some(cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "list configs failed: {body}");
    body["data"]["data"]
        .as_array()
        .expect("config array")
        .iter()
        .find(|c| c["key"] == key)
        .cloned()
        .unwrap_or_else(|| panic!("config {key} not found: {body}"))
}

#[tokio::test]
#[ignore = "需要真实 PostgreSQL（DATABASE_URL，专用测试库）"]
async fn configs_catalog_grouped_and_validated() {
    let app = build_app().await;
    let router = &app.router;
    let cookie = login_cookie(router, "admin", "admin123456").await;

    // 启动同步后目录内应存在 site/crm/... 的内置参数
    let (status, modules) = call(
        router,
        "GET",
        "/api/system/configs/modules",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "modules failed: {modules}");
    let list = modules["data"].as_array().expect("modules array");
    for code in [
        "site", "crm", "workflow", "iot", "im", "file", "notify", "export",
    ] {
        let found = list.iter().find(|m| m["code"] == code).unwrap_or_else(|| {
            panic!("模块 {code} 应有内置参数: {modules}");
        });
        assert!(
            found["count"].as_i64().unwrap_or(0) > 0,
            "模块 {code} 计数应大于 0: {found}"
        );
    }

    // 模块筛选：crm 模块只返回 crm.*
    let (status, body) = call(
        router,
        "GET",
        "/api/system/configs?size=200&module=crm",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "module filter failed: {body}");
    let rows = body["data"]["data"].as_array().expect("rows");
    assert!(!rows.is_empty(), "crm 模块应有参数");
    assert!(
        rows.iter().all(|r| r["module"] == "crm"),
        "模块筛选应只返回 crm: {body}"
    );

    // 内置参数：带 isSystem 标记且值类型与目录一致
    let stuck = find_config(router, &cookie, "crm.opportunity.stuck_days").await;
    assert_eq!(stuck["isSystem"], true);
    assert_eq!(stuck["valueType"], "number");
    assert_eq!(stuck["module"], "crm");
    let stuck_id = stuck["id"].as_str().expect("id").to_string();
    let original = stuck["value"].as_str().expect("value").to_string();

    // 值类型校验：非整数被拒绝
    let (status, body) = call(
        router,
        "PUT",
        &format!("/api/system/configs/{stuck_id}"),
        Some(&cookie),
        Some(json!({ "value": "abc" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "非整数应 422: {body}"
    );

    // 内置参数不可删除、不可改模块
    let (status, body) = call(
        router,
        "DELETE",
        &format!("/api/system/configs/{stuck_id}"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "内置参数不可删除: {body}"
    );
    let (status, body) = call(
        router,
        "PUT",
        &format!("/api/system/configs/{stuck_id}"),
        Some(&cookie),
        Some(json!({ "value": original, "module": "site" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "内置参数不可改模块: {body}"
    );

    // 内置参数可改值，改完恢复
    let (status, body) = call(
        router,
        "PUT",
        &format!("/api/system/configs/{stuck_id}"),
        Some(&cookie),
        Some(json!({ "value": "21" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "更新内置参数失败: {body}");
    assert_eq!(body["data"]["value"], "21");
    let (status, body) = call(
        router,
        "PUT",
        &format!("/api/system/configs/{stuck_id}"),
        Some(&cookie),
        Some(json!({ "value": original })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "恢复内置参数失败: {body}");

    // 配置被真实消费：卡单接口带自定义阈值仍正常返回
    let (status, body) = call(
        router,
        "GET",
        "/api/crm/opportunities/stuck",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "stuck opportunities failed: {body}");
}

#[tokio::test]
#[ignore = "需要真实 PostgreSQL（DATABASE_URL，专用测试库）"]
async fn configs_custom_entry_and_public_endpoints() {
    let app = build_app().await;
    let router = &app.router;
    let cookie = login_cookie(router, "admin", "admin123456").await;
    let tag = suffix();
    let key = format!("crm.custom_{tag}");

    // 自定义参数：带模块与值类型
    let (status, created) = call(
        router,
        "POST",
        "/api/system/configs",
        Some(&cookie),
        Some(json!({
            "key": key,
            "name": "自定义测试参数",
            "value": "36",
            "module": "crm",
            "valueType": "number"
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "create custom config failed: {created}"
    );
    assert_eq!(created["data"]["isSystem"], false);
    assert_eq!(created["data"]["module"], "crm");
    assert_eq!(created["data"]["valueType"], "number");
    let id = created["data"]["id"].as_str().expect("id").to_string();

    // 重复键 409
    let (status, body) = call(
        router,
        "POST",
        "/api/system/configs",
        Some(&cookie),
        Some(json!({
            "key": key,
            "name": "重复键",
            "value": "1",
            "module": "crm",
            "valueType": "number"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "重复键应 409: {body}");

    // 非法值 422（number 类型）
    let (status, body) = call(
        router,
        "POST",
        "/api/system/configs",
        Some(&cookie),
        Some(json!({
            "key": format!("crm.custom_bad_{tag}"),
            "name": "非法值",
            "value": "不是数字",
            "module": "crm",
            "valueType": "number"
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "非法值应 422: {body}"
    );

    // 自定义参数可删除
    let (status, body) = call(
        router,
        "DELETE",
        &format!("/api/system/configs/{id}"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "删除自定义参数失败: {body}");

    // 公开参数接口包含 site.title（is_public = true）
    let (status, public) = call(
        router,
        "GET",
        "/api/system/configs/public",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "public configs failed: {public}");
    assert!(
        public["data"]["site.title"].is_string(),
        "应返回 site.title: {public}"
    );

    // 匿名站点信息接口：未登录可读，只返回 site 模块且公开的键
    let (status, site) = call(
        router,
        "GET",
        "/api/auth/site-config?tenant=default",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "site-config failed: {site}");
    assert!(
        site["data"]["site.title"].is_string(),
        "应返回 site.title: {site}"
    );
    assert!(
        site["data"]["site.subtitle"].is_string(),
        "应返回 site.subtitle: {site}"
    );
    assert!(
        site["data"].get("crm.opportunity.stuck_days").is_none(),
        "非 site 模块参数不应出现在匿名接口: {site}"
    );
}
