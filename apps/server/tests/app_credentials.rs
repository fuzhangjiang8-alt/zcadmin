//! 应用凭据端到端回归（F4）：创建、Bearer 调用、HMAC 头、停用、v1 别名。
//!
//! 运行（专用测试库）：
//! ```powershell
//! $env:DATABASE_URL="postgres://zcadmin:zcadmin@127.0.0.1:5432/zcadmin_itest"
//! $env:AUTH_FORCE_PASSWORD_CHANGE="false"
//! cargo test -p server --test app_credentials -- --ignored --test-threads=1
//! ```

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::Sha256;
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

fn hmac_hex(key: &str, data: &str) -> String {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key.as_bytes()).expect("hmac key");
    mac.update(data.as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[tokio::test]
#[ignore = "需要真实 PostgreSQL（DATABASE_URL，专用测试库）"]
async fn app_credential_bearer_hmac_and_disable() {
    let url = std::env::var("DATABASE_URL").expect("必须设置 DATABASE_URL");
    std::env::set_var("DATABASE_URL", url);
    let config = kernel::config::Config::load("config/default.toml").expect("config");
    let app = kernel::app::build(config).await.expect("build app");
    let router = &app.router;
    let admin = login_cookie(router, "admin", "admin123456").await;
    let suffix = &uuid::Uuid::now_v7().simple().to_string()[..8];

    // 服务账号 + 角色（仅 system:user:list）
    let (s, role_body) = call(
        router,
        "POST",
        "/api/system/roles",
        Some(&admin),
        Some(
            json!({ "code": format!("svc{suffix}"), "name": "服务账号角色", "dataScope": "self" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{role_body}");
    let role_id = role_body["data"]["id"].as_str().unwrap().to_string();
    let (_, perms) = call(router, "GET", "/api/system/permissions", Some(&admin), None).await;
    let perm_id = perms["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["code"] == "system:user:list")
        .and_then(|p| p["id"].as_str())
        .expect("perm")
        .to_string();
    let (s, b) = call(
        router,
        "PUT",
        &format!("/api/system/roles/{role_id}/permissions"),
        Some(&admin),
        Some(json!({ "ids": [perm_id] })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{b}");

    let (s, user_body) = call(
        router,
        "POST",
        "/api/system/users",
        Some(&admin),
        Some(json!({ "username": format!("svc{suffix}"), "displayName": "服务账号", "password": "SvcTest123!" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{user_body}");
    let user_id = user_body["data"]["id"].as_str().unwrap().to_string();
    let (s, b) = call(
        router,
        "PUT",
        &format!("/api/system/users/{user_id}/roles"),
        Some(&admin),
        Some(json!({ "ids": [role_id] })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{b}");

    // 创建凭据：scopes 收窄到 system:user:list
    let app_id = format!("svc{suffix}");
    let (s, created) = call(
        router,
        "POST",
        "/api/system/app-credentials",
        Some(&admin),
        Some(json!({
            "appId": app_id,
            "name": "集成服务",
            "userId": user_id,
            "scopes": ["system:user:list"]
        })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{created}");
    let cred_id = created["data"]["id"].as_str().unwrap().to_string();
    let token = created["data"]["token"]
        .as_str()
        .expect("token once")
        .to_string();
    assert!(token.starts_with("zcapp."), "{token}");
    assert!(!created.to_string().contains("SvcTest123!"));

    let call_bearer = |uri: &str, secret: &str, ts: Option<i64>, sig: Option<String>| {
        let uri = uri.to_string();
        let token = token.clone();
        async move {
            let mut builder = Request::builder()
                .method("GET")
                .uri(uri)
                .header(header::AUTHORIZATION, format!("Bearer {token}"));
            if let (Some(ts), Some(sig)) = (ts, sig) {
                builder = builder
                    .header("x-app-timestamp", ts.to_string())
                    .header("x-app-signature", sig);
            }
            let _ = secret;
            let resp = router
                .clone()
                .oneshot(builder.body(Body::empty()).unwrap())
                .await
                .expect("req");
            resp.status()
        }
    };

    // Bearer 直调（旧路径与 v1 别名）
    assert_eq!(
        call_bearer("/api/system/users?page=1&size=1", "", None, None).await,
        StatusCode::OK
    );
    assert_eq!(
        call_bearer("/api/v1/system/users?page=1&size=1", "", None, None).await,
        StatusCode::OK
    );

    // HMAC 头：签名 = HMAC(secret, appId\nts\nMETHOD\npath)
    let secret_part = token.rsplit('.').next().unwrap().to_string();
    let now_ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let signing = format!("{app_id}\n{now_ts}\nGET\n/api/system/users");
    let good_sig = hmac_hex(&secret_part, &signing);
    assert_eq!(
        call_bearer(
            "/api/system/users?page=1&size=1",
            "",
            Some(now_ts),
            Some(good_sig)
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(
        call_bearer(
            "/api/system/users?page=1&size=1",
            "",
            Some(now_ts),
            Some("00".repeat(32))
        )
        .await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call_bearer(
            "/api/system/users?page=1&size=1",
            "",
            Some(now_ts - 3600),
            Some(hmac_hex(
                &secret_part,
                &format!("{app_id}\n{}\nGET\n/api/system/users", now_ts - 3600)
            ))
        )
        .await,
        StatusCode::UNAUTHORIZED,
        "过期时间戳应被拒"
    );

    // scopes 外的接口应 403（收窄生效）：角色管理需要 system:role:list
    {
        let req = Request::builder()
            .method("GET")
            .uri("/api/system/roles")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap();
        let resp = router.clone().oneshot(req).await.expect("req");
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }

    // 停用后立即失效
    let (s, _) = call(
        router,
        "DELETE",
        &format!("/api/system/app-credentials/{cred_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        call_bearer("/api/system/users?page=1&size=1", "", None, None).await,
        StatusCode::UNAUTHORIZED
    );
}
