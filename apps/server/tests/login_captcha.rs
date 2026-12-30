//! 登录验证码集成测试（真库，走完整 Router）。
//!
//! 覆盖：开关读写、验证码签发、一次性消费、错误码与关闭开关后的兼容登录。
//!
//! 运行：
//! ```powershell
//! $env:DATABASE_URL="postgres://zcadmin:zcadmin@127.0.0.1:5432/zcadmin_captcha_test"
//! cargo test -p server --test login_captcha -- --ignored --test-threads=1
//! ```

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

use plugin_crm as _;
use plugin_demo as _;

/// 带 JSON 的通用请求，返回 (状态码, JSON 响应体)。
async fn call(
    router: &axum::Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    let request = match body {
        Some(value) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(value.to_string()))
            .expect("request"),
        None => builder.body(Body::empty()).expect("request"),
    };
    let response = router.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("body");
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

/// 登录并返回会话 Cookie；失败直接中止用例。
async fn login(
    router: &axum::Router,
    password: &str,
    captcha: Option<Value>,
) -> (StatusCode, Value, Option<String>) {
    let mut body = json!({ "username": "admin", "password": password, "tenant": null });
    if let Some(captcha) = captcha {
        body["captcha"] = captcha;
    }
    let request = Request::builder()
        .method("POST")
        .uri("/api/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .expect("request");
    let response = router.clone().oneshot(request).await.expect("login");
    let status = response.status();
    let cookie = response
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap_or_default().to_string());
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("body");
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json, cookie)
}

/// 直接改库切换验证码开关（登录前无法调用后台接口，测试用它建立初始状态）。
async fn set_captcha_enabled(pool: &sqlx::PgPool, tenant: Uuid, enabled: bool) {
    let mut tx = pool.begin().await.expect("tx");
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.to_string())
        .execute(&mut *tx)
        .await
        .expect("tenant ctx");
    sqlx::query(
        "INSERT INTO sys.sys_login_policy (tenant_id, captcha_enabled, updated_at)
         VALUES ($1, $2, now())
         ON CONFLICT (tenant_id) DO UPDATE SET captcha_enabled = EXCLUDED.captcha_enabled",
    )
    .bind(tenant)
    .bind(enabled)
    .execute(&mut *tx)
    .await
    .expect("upsert policy");
    tx.commit().await.expect("commit");
}

/// 读取原始开关，便于用例结束后恢复现场。
async fn read_captcha_enabled(pool: &sqlx::PgPool, tenant: Uuid) -> bool {
    let mut tx = pool.begin().await.expect("tx");
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.to_string())
        .execute(&mut *tx)
        .await
        .expect("tenant ctx");
    let enabled: Option<bool> =
        sqlx::query_scalar("SELECT captcha_enabled FROM sys.sys_login_policy WHERE tenant_id = $1")
            .bind(tenant)
            .fetch_optional(&mut *tx)
            .await
            .expect("select policy");
    tx.commit().await.expect("commit");
    enabled.unwrap_or(false)
}

/// 取一张验证码并返回 (id, 数据库里的答案)。
async fn fetch_captcha(router: &axum::Router, pool: &sqlx::PgPool) -> (String, String) {
    let (status, body) = call(router, "GET", "/api/auth/captcha", None, None).await;
    assert_eq!(status, StatusCode::OK, "captcha: {body}");
    let id = body["data"]["id"].as_str().expect("captcha id").to_string();
    let image = body["data"]["image"].as_str().expect("captcha image");
    assert!(
        image.starts_with("data:image/svg+xml;base64,"),
        "image should be inline svg"
    );
    let uuid: Uuid = id.parse().expect("uuid");
    let code: String = sqlx::query_scalar("SELECT code FROM sys.sys_captcha WHERE id = $1")
        .bind(uuid)
        .fetch_one(pool)
        .await
        .expect("captcha row");
    (id, code)
}

#[tokio::test]
#[ignore = "需要真实 PostgreSQL（DATABASE_URL），会临时切换默认租户登录策略"]
async fn login_captcha_switch_and_one_time_verification() {
    std::env::set_var(
        "DATABASE_URL",
        std::env::var("DATABASE_URL").expect("必须设置 DATABASE_URL"),
    );
    let password = std::env::var("AUTH_DEV_PASSWORD").unwrap_or_else(|_| "admin123456".into());
    let config = kernel::config::Config::load("config/default.toml").expect("config");
    let app = kernel::app::build(config).await.expect("build app");
    let pool = app.state.db.clone();
    let tenant: Uuid = sqlx::query_scalar("SELECT id FROM sys.sys_tenant WHERE code = 'default'")
        .fetch_one(&pool)
        .await
        .expect("default tenant");
    let original = read_captcha_enabled(&pool, tenant).await;
    set_captcha_enabled(&pool, tenant, false).await;

    // 关闭时：选项为 false、签发接口拒绝，既有登录流程无需验证码。
    let (status, body) = call(&app.router, "GET", "/api/auth/login-options", None, None).await;
    assert_eq!(status, StatusCode::OK, "options: {body}");
    assert_eq!(body["data"]["captchaEnabled"], false);
    let (status, _) = call(&app.router, "GET", "/api/auth/captcha", None, None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _, cookie) = login(&app.router, &password, None).await;
    assert_eq!(status, StatusCode::OK, "login without captcha");
    let cookie = cookie.expect("cookie");

    // 通过后台接口开启验证码。
    let (status, body) = call(
        &app.router,
        "PUT",
        "/api/system/login-policy",
        Some(&cookie),
        Some(json!({
            "maxFailedAttempts": 5,
            "lockSeconds": 900,
            "warningPercent": 60,
            "captchaEnabled": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "enable captcha: {body}");
    assert_eq!(body["data"]["captchaEnabled"], true);
    let (status, body) = call(&app.router, "GET", "/api/auth/login-options", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["captchaEnabled"], true);

    // 缺验证码 → 422（在密码校验前拦截）。
    let (status, _, _) = login(&app.router, &password, None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "missing captcha");

    // 错答 → 422 且该 id 被消费，不能再用同一 id 提交正确答案。
    let (id, code) = fetch_captcha(&app.router, &pool).await;
    let (status, _, _) = login(
        &app.router,
        &password,
        Some(json!({ "id": id, "code": "ZZZZ" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "wrong captcha");
    let (status, _, _) = login(
        &app.router,
        &password,
        Some(json!({ "id": id, "code": code })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "captcha reused");

    // 正确验证码 + 错误密码 → 401，同时验证码已消费。
    let (id, code) = fetch_captcha(&app.router, &pool).await;
    let (status, _, _) = login(
        &app.router,
        "wrong-password-value",
        Some(json!({ "id": id, "code": code })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "wrong password");
    let (status, _, _) = login(
        &app.router,
        &password,
        Some(json!({ "id": id, "code": code })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "captcha consumed after 401"
    );

    // 新验证码 + 正确密码 → 200。
    let (id, code) = fetch_captcha(&app.router, &pool).await;
    let (status, body, _) = login(
        &app.router,
        &password,
        Some(json!({ "id": id, "code": code.to_lowercase() })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "login with captcha: {body}");

    // 关闭开关后，登录恢复无验证码流程。
    let (status, body) = call(
        &app.router,
        "PUT",
        "/api/system/login-policy",
        Some(&cookie),
        Some(json!({
            "maxFailedAttempts": 5,
            "lockSeconds": 900,
            "warningPercent": 60,
            "captchaEnabled": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "disable captcha: {body}");
    let (status, _, _) = login(&app.router, &password, None).await;
    assert_eq!(status, StatusCode::OK, "login after disabling captcha");

    set_captcha_enabled(&pool, tenant, original).await;
}
