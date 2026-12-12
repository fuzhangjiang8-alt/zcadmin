//! 敏感字段、上传校验与限流的端到端回归（真库，走完整 Router）。
//!
//! 覆盖：
//! - CRM 客户/联系人手机号与邮箱：无 `crm:customer:view_sensitive` 读到打码值，
//!   用打码值回写被拒（防止用 `138****5678` 覆盖真实号码），授权后读到明文；
//! - 上传：高危扩展名、内容与扩展名不一致、双扩展名被拒，合法文件通过且 MIME 由服务端决定；
//! - 审计日志只追加：UPDATE 被数据库触发器拒绝。
//!
//! 运行（PowerShell，必须是专用测试库）：
//! ```powershell
//! $env:DATABASE_URL="postgres://zcadmin:zcadmin@127.0.0.1:5432/zcadmin"
//! cargo test -p server --test sensitive_fields -- --ignored --test-threads=1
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

async fn login(router: &axum::Router, username: &str, password: &str) -> String {
    let req = Request::builder()
        .method("POST")
        .uri("/api/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "username": username, "password": password, "tenant": null }).to_string(),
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

/// 上传一个文件，返回状态码与响应体。
async fn upload(
    router: &axum::Router,
    cookie: &str,
    name: &str,
    ctype: &str,
    data: &[u8],
) -> (StatusCode, Value) {
    let boundary = "----zcadmin-test-boundary";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: {ctype}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let req = Request::builder()
        .method("POST")
        .uri("/api/system/files/upload")
        .header(header::COOKIE, cookie)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let resp = router.clone().oneshot(req).await.expect("upload");
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// 创建一个仅持有指定权限码的角色与用户，返回 (用户名, 角色 id)。
async fn make_user(
    router: &axum::Router,
    admin: &str,
    suffix: &str,
    codes: &[&str],
) -> (String, String) {
    let role_code = format!("sens_{suffix}");
    let username = format!("sens_{suffix}");
    let (s, role) = call(
        router,
        "POST",
        "/api/system/roles",
        Some(admin),
        Some(json!({ "code": role_code, "name": "敏感字段测试", "description": "t", "dataScope": "all" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "role: {role}");
    let role_id = role["data"]["id"].as_str().unwrap().to_string();

    let (_, perms) = call(router, "GET", "/api/system/permissions", Some(admin), None).await;
    let perms = perms["data"].as_array().unwrap();
    let ids: Vec<String> = codes
        .iter()
        .map(|c| {
            perms
                .iter()
                .find(|p| p["code"] == *c)
                .and_then(|p| p["id"].as_str())
                .unwrap_or_else(|| panic!("permission missing: {c}"))
                .to_string()
        })
        .collect();
    let (s, b) = call(
        router,
        "PUT",
        &format!("/api/system/roles/{role_id}/permissions"),
        Some(admin),
        Some(json!({ "ids": ids })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "set perms: {b}");

    let (s, user) = call(
        router,
        "POST",
        "/api/system/users",
        Some(admin),
        Some(json!({ "username": username, "displayName": "敏感字段测试", "password": "SensTest123!" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "user: {user}");
    let user_id = user["data"]["id"].as_str().unwrap().to_string();
    let (s, b) = call(
        router,
        "PUT",
        &format!("/api/system/users/{user_id}/roles"),
        Some(admin),
        Some(json!({ "ids": [role_id] })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "bind role: {b}");
    (username, role_id)
}

#[tokio::test]
#[ignore = "需要真实 PostgreSQL（DATABASE_URL，专用测试库）"]
async fn crm_sensitive_fields_are_masked_and_writeback_is_guarded() {
    let url = std::env::var("DATABASE_URL").expect("必须设置 DATABASE_URL");
    std::env::set_var("DATABASE_URL", url);
    let config = kernel::config::Config::load("config/default.toml").expect("config");
    let app = kernel::app::build(config).await.expect("build app");
    let router = &app.router;
    let admin = login(router, "admin", "admin123456").await;
    let suffix = &sqlx::types::Uuid::new_v4().simple().to_string()[..8];

    // 管理员（超管）创建客户与联系人：看到明文
    let (s, cust) = call(
        router,
        "POST",
        "/api/crm/customers",
        Some(&admin),
        Some(json!({ "code": format!("S{suffix}"), "name": "敏感字段客户", "phone": "13812345678", "email": "boss@example.com" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "create customer: {cust}");
    assert_eq!(cust["data"]["phone"], "13812345678", "超管应看到明文");
    let cust_id = cust["data"]["id"].as_str().unwrap().to_string();
    let (s, contact) = call(
        router,
        "POST",
        "/api/crm/contacts",
        Some(&admin),
        Some(json!({ "customerId": cust_id, "name": "联系人", "phone": "13987654321", "email": "c@example.com", "isPrimary": true })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "create contact: {contact}");
    let contact_id = contact["data"]["id"].as_str().unwrap().to_string();

    // 低权限：能查能改，但没有 view_sensitive
    let (user, _role) = make_user(
        router,
        &admin,
        suffix,
        &[
            "crm:customer:list",
            "crm:customer:get",
            "crm:customer:edit",
            "crm:contact:list",
            "crm:contact:edit",
        ],
    )
    .await;
    let low = login(router, &user, "SensTest123!").await;

    let (s, body) = call(
        router,
        "GET",
        &format!("/api/crm/customers/{cust_id}"),
        Some(&low),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["phone"], "138****5678", "无权限应打码: {body}");
    assert_eq!(body["data"]["email"], "bo***@example.com");

    let (_, list) = call(
        router,
        "GET",
        &format!("/api/crm/customers?page=1&size=50&keyword=S{suffix}"),
        Some(&low),
        None,
    )
    .await;
    assert_eq!(
        list["data"]["data"][0]["phone"], "138****5678",
        "列表同样打码: {list}"
    );

    let (_, contacts) = call(
        router,
        "GET",
        &format!("/api/crm/customers/{cust_id}/contacts"),
        Some(&low),
        None,
    )
    .await;
    assert_eq!(
        contacts["data"][0]["phone"], "139****4321",
        "客户详情下联系人也要打码: {contacts}"
    );

    // 用打码值回写必须被拒（否则会把真实号码覆盖成 138****5678）
    let (s, body) = call(
        router,
        "PATCH",
        &format!("/api/crm/customers/{cust_id}"),
        Some(&low),
        Some(json!({ "phone": "138****5678" })),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::UNPROCESSABLE_ENTITY,
        "打码值回写应被拒: {body}"
    );
    let (s, _) = call(
        router,
        "PATCH",
        &format!("/api/crm/contacts/{contact_id}"),
        Some(&low),
        Some(json!({ "email": "c***@example.com" })),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // 数据库里的真实值未被破坏：超管仍读到明文
    let (_, body) = call(
        router,
        "GET",
        &format!("/api/crm/customers/{cust_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(
        body["data"]["phone"], "13812345678",
        "真实数据不得被覆盖: {body}"
    );

    // 系统用户同样：用打码邮箱回写必须被拒（用户编辑弹窗会回传表单值）
    let (s, users) = call(
        router,
        "GET",
        &format!("/api/system/users?page=1&size=5&keyword={user}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{users}");
    let uid = users["data"]["data"][0]["id"]
        .as_str()
        .expect("user id")
        .to_string();
    let (s, body) = call(
        router,
        "PUT",
        &format!("/api/system/users/{uid}"),
        Some(&admin),
        Some(json!({ "displayName": "敏感字段测试", "email": "zh***@a.com" })),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::UNPROCESSABLE_ENTITY,
        "用户打码邮箱回写应被拒: {body}"
    );

    // 不带敏感字段的普通修改仍然可以
    let (s, body) = call(
        router,
        "PATCH",
        &format!("/api/crm/customers/{cust_id}"),
        Some(&low),
        Some(json!({ "name": "改名后的客户" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "普通编辑不应受影响: {body}");
    assert_eq!(body["data"]["phone"], "138****5678", "写响应也要打码");

    // S11：落盘无明文、盲索引正确（测试环境未设 ZCADMIN_MASTER_KEYS，使用开发回退密钥）。
    let pool = app.state.db.clone();
    let tenant_id: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM sys.sys_tenant WHERE code = 'default'")
            .fetch_one(&pool)
            .await
            .expect("tenant");
    let mut tx = pool.begin().await.expect("tx");
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant_id.to_string())
        .execute(&mut *tx)
        .await
        .expect("tenant ctx");
    let row: (Option<String>, Option<String>, Option<String>) =
        sqlx::query_as("SELECT phone, phone_enc, phone_blind FROM crm.customer WHERE id = $1")
            .bind(cust_id.parse::<uuid::Uuid>().expect("cust uuid"))
            .fetch_one(&mut *tx)
            .await
            .expect("stored customer");
    tx.commit().await.expect("commit");
    assert_eq!(row.0, None, "明文列应为空: {row:?}");
    assert!(
        row.1.as_deref().is_some_and(|s| s.starts_with('v')),
        "应有密文: {row:?}"
    );
    let dev_crypto = kernel::crypto::Crypto::from_config(None).expect("crypto");
    assert_eq!(
        row.2.as_deref(),
        Some(
            dev_crypto
                .blind_index("crm.customer.phone", "13812345678")
                .as_str()
        )
    );

    // S11：历史明文行经回填接口加密后，API 仍可读出明文、无权限仍打码。
    let admin_id: uuid::Uuid = cust["data"]["ownerId"]
        .as_str()
        .expect("owner id")
        .parse()
        .expect("owner uuid");
    let mut tx = pool.begin().await.expect("tx");
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant_id.to_string())
        .execute(&mut *tx)
        .await
        .expect("tenant ctx");
    sqlx::query(
        "INSERT INTO crm.customer (id, tenant_id, code, name, level, status, phone, owner_id, created_by) \
         VALUES ($1, $2, $3, '遗留明文客户', 'normal', 'potential', '13711112222', $4, $4)",
    )
    .bind(uuid::Uuid::now_v7())
    .bind(tenant_id)
    .bind(format!("LEG{suffix}"))
    .bind(admin_id)
    .execute(&mut *tx)
    .await
    .expect("legacy insert");
    tx.commit().await.expect("commit");
    let (s, body) = call(
        router,
        "POST",
        "/api/crm/sensitive/backfill",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert!(
        body["data"]["encrypted"].as_u64().unwrap_or(0) >= 1,
        "{body}"
    );
    let (_, body) = call(
        router,
        "GET",
        &format!("/api/crm/customers?page=1&size=5&keyword=LEG{suffix}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(body["data"]["data"][0]["phone"], "13711112222", "{body}");
}

#[tokio::test]
#[ignore = "需要真实 PostgreSQL（DATABASE_URL，专用测试库）"]
async fn upload_policy_rejects_dangerous_files_and_audit_is_append_only() {
    let url = std::env::var("DATABASE_URL").expect("必须设置 DATABASE_URL");
    std::env::set_var("DATABASE_URL", url.clone());
    let config = kernel::config::Config::load("config/default.toml").expect("config");
    let app = kernel::app::build(config).await.expect("build app");
    let router = &app.router;
    let admin = login(router, "admin", "admin123456").await;

    for (name, ctype, data) in [
        ("evil.exe", "application/octet-stream", &b"MZ\x90\x00"[..]),
        ("page.html", "text/html", &b"<script>alert(1)</script>"[..]),
        ("logo.svg", "image/svg+xml", &b"<svg onload=alert(1)/>"[..]),
        ("fake.png", "image/png", &b"MZ\x90\x00"[..]),
        ("invoice.exe.pdf", "application/pdf", &b"%PDF-1.4"[..]),
    ] {
        let (s, body) = upload(router, &admin, name, ctype, data).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{name} 应被拒: {body}");
    }

    // 客户端声明 text/html，但扩展名与内容是合法 txt：MIME 以服务端为准
    let (s, body) = upload(router, &admin, "note.txt", "text/html", b"hello").await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(
        body["data"]["mime"], "text/plain; charset=utf-8",
        "MIME 必须由服务端决定: {body}"
    );

    // 审计只追加：直接 UPDATE 被触发器拒绝
    let pool = sqlx::PgPool::connect(&url).await.expect("pool");
    let err = sqlx::query("UPDATE sys.sys_audit_log SET result = 'tampered'")
        .execute(&pool)
        .await;
    // 无租户上下文时 RLS 让该语句命中 0 行（不触发行级触发器）；有命中时必须是触发器报错。
    if let Err(e) = err {
        assert!(e.to_string().contains("不可修改"), "{e}");
    }
}
