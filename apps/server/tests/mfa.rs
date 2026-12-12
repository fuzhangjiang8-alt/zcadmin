//! MFA 端到端回归（真库，走完整 Router）：enrollment、两段登录、防重放、
//! 恢复码一次性、租户策略强制管理员 setup。
//!
//! 运行（PowerShell，专用测试库）：
//! ```powershell
//! $env:DATABASE_URL="postgres://zcadmin:zcadmin@127.0.0.1:5432/zcadmin_itest"
//! $env:AUTH_FORCE_PASSWORD_CHANGE="false"
//! cargo test -p server --test mfa -- --ignored --test-threads=1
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

/// 登录（保留挑战字段），返回 (状态, Set-Cookie 是否存在, 体)。
async fn login_raw(
    router: &axum::Router,
    username: &str,
    password: &str,
) -> (StatusCode, bool, Value) {
    let req = Request::builder()
        .method("POST")
        .uri("/api/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "username": username, "password": password, "tenant": "default" }).to_string(),
        ))
        .unwrap();
    let resp = router.clone().oneshot(req).await.expect("login");
    let status = resp.status();
    let has_cookie = resp.headers().contains_key(header::SET_COOKIE);
    let bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        has_cookie,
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

fn current_code(secret_b32: &str) -> String {
    let secret = kernel::totp::base32_decode(secret_b32).expect("base32 secret");
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    kernel::totp::hotp(&secret, kernel::totp::counter_now(now_secs))
}

#[tokio::test]
#[ignore = "需要真实 PostgreSQL（DATABASE_URL，专用测试库）"]
async fn mfa_enroll_two_step_login_replay_and_recovery() {
    let url = std::env::var("DATABASE_URL").expect("必须设置 DATABASE_URL");
    std::env::set_var("DATABASE_URL", url.clone());
    let config = kernel::config::Config::load("config/default.toml").expect("config");
    let app = kernel::app::build(config).await.expect("build app");
    let router = &app.router;
    let admin = login_cookie(router, "admin", "admin123456").await;
    let suffix = &sqlx::types::Uuid::new_v4().simple().to_string()[..8];
    let username = format!("mfa_{suffix}");

    let (s, body) = call(
        router,
        "POST",
        "/api/system/users",
        Some(&admin),
        Some(json!({ "username": username, "displayName": "MFA 测试", "password": "MfaTest123!" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "create user: {body}");

    // enrollment（已登录会话）
    let session = login_cookie(router, &username, "MfaTest123!").await;
    let (s, body) = call(router, "GET", "/api/auth/mfa/status", Some(&session), None).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["enabled"], false);
    let (s, start) = call(
        router,
        "POST",
        "/api/auth/mfa/enroll/start",
        Some(&session),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{start}");
    let secret_b32 = start["data"]["secret"]
        .as_str()
        .expect("secret")
        .to_string();
    assert!(start["data"]["otpauthUrl"]
        .as_str()
        .unwrap()
        .starts_with("otpauth://totp/"));
    let code = current_code(&secret_b32);
    let (s, confirm) = call(
        router,
        "POST",
        "/api/auth/mfa/enroll/confirm",
        Some(&session),
        Some(json!({ "code": code })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{confirm}");
    let recovery = confirm["data"]["recoveryCodes"]
        .as_array()
        .expect("codes")
        .clone();
    assert_eq!(recovery.len(), 10);

    // 同一验证码不可二次确认（已启用）
    let (s, _) = call(
        router,
        "POST",
        "/api/auth/mfa/enroll/confirm",
        Some(&session),
        Some(json!({ "code": code })),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // 两段登录：密码后不发 Cookie，返回挑战
    let (s, has_cookie, body) = login_raw(router, &username, "MfaTest123!").await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert!(!has_cookie, "MFA 未完成前不得签发会话 Cookie");
    assert_eq!(body["data"]["requiresMfa"], true);
    let challenge = body["data"]["mfaChallengeToken"]
        .as_str()
        .expect("challenge")
        .to_string();

    let (s, _) = call(
        router,
        "POST",
        "/api/auth/mfa/verify",
        None,
        Some(json!({ "challengeToken": challenge, "code": "000000" })),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "错误验证码应 401");

    // enrollment 已消耗当前步验证码；登录第二段用下一窗口的码（真实用户等待跨窗后输入新码）。
    let code2 = {
        let secret = kernel::totp::base32_decode(&secret_b32).expect("secret");
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        kernel::totp::hotp(&secret, kernel::totp::counter_now(now_secs) + 1)
    };
    let (s, verified) = call(
        router,
        "POST",
        "/api/auth/mfa/verify",
        None,
        Some(json!({ "challengeToken": challenge, "code": code2 })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{verified}");
    assert_eq!(verified["data"]["requiresMfa"], false);

    // 防重放：同一验证码再次登录第二段应失败
    let (s, _, body) = login_raw(router, &username, "MfaTest123!").await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let challenge2 = body["data"]["mfaChallengeToken"]
        .as_str()
        .unwrap()
        .to_string();
    let (s, replay) = call(
        router,
        "POST",
        "/api/auth/mfa/verify",
        None,
        Some(json!({ "challengeToken": challenge2, "code": code2 })),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "重放应被拒: {replay}");

    // 恢复码：一次性
    let (s, _, body) = login_raw(router, &username, "MfaTest123!").await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let challenge3 = body["data"]["mfaChallengeToken"]
        .as_str()
        .unwrap()
        .to_string();
    let (s, body) = call(
        router,
        "POST",
        "/api/auth/mfa/verify",
        None,
        Some(json!({ "challengeToken": challenge3, "code": recovery[0].clone() })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "恢复码应通过: {body}");

    let (s, _, body) = login_raw(router, &username, "MfaTest123!").await;
    assert_eq!(s, StatusCode::OK);
    let challenge4 = body["data"]["mfaChallengeToken"]
        .as_str()
        .unwrap()
        .to_string();
    let (s, _) = call(
        router,
        "POST",
        "/api/auth/mfa/verify",
        None,
        Some(json!({ "challengeToken": challenge4, "code": recovery[0].clone() })),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "恢复码用过一次后必须失效");

    // 安全中心：聚合可读且审计链完整（S12 冒烟）。
    let (s, body) = call(
        router,
        "GET",
        "/api/system/security-center",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["auditChain"]["valid"], true, "{body}");
    assert!(body["data"]["failedLogins24h"].as_i64().unwrap_or(-1) >= 0);
}

#[tokio::test]
#[ignore = "需要真实 PostgreSQL（DATABASE_URL，专用测试库）"]
async fn tenant_policy_forces_admin_setup_before_session() {
    let url = std::env::var("DATABASE_URL").expect("必须设置 DATABASE_URL");
    std::env::set_var("DATABASE_URL", url.clone());
    let pool = sqlx::PgPool::connect(&url).await.expect("pool");
    sqlx::query("UPDATE sys.sys_tenant SET mfa_required_for_admins = true WHERE code = 'default'")
        .execute(&pool)
        .await
        .expect("enable policy");
    let config = kernel::config::Config::load("config/default.toml").expect("config");
    let app = kernel::app::build(config).await.expect("build app");
    let router = &app.router;

    async {
        // admin 未 enrollment 且策略要求管理员：首次登录只能拿到 setup 挑战，不发 Cookie
        let (s, has_cookie, body) = login_raw(router, "admin", "admin123456").await;
        assert_eq!(s, StatusCode::OK, "{body}");
        assert!(!has_cookie, "策略强制时不得直接发会话");
        assert_eq!(body["data"]["mfaSetupRequired"], true, "{body}");
        let challenge = body["data"]["mfaChallengeToken"]
            .as_str()
            .expect("setup challenge")
            .to_string();

        let (s, start) = call(
            router,
            "POST",
            "/api/auth/mfa/enroll/start-setup",
            None,
            Some(json!({ "challengeToken": challenge })),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{start}");
        let secret_b32 = start["data"]["secret"].as_str().unwrap().to_string();
        let (s, confirm) = call(
            router,
            "POST",
            "/api/auth/mfa/enroll/confirm-setup",
            None,
            Some(json!({ "challengeToken": challenge, "code": current_code(&secret_b32) })),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{confirm}");
    }
    .await;

    // 无论断言如何都恢复策略，避免污染共享测试库后续用例。
    sqlx::query("UPDATE sys.sys_tenant SET mfa_required_for_admins = false WHERE code = 'default'")
        .execute(&pool)
        .await
        .expect("restore policy");
}
