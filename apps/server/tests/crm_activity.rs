//! CRM 跟进记录端到端回归（真库）：幂等、并发版本、数据范围、权限、
//! 到期提醒扫描与商机阶段系统事件。
//!
//! 运行（专用测试库，禁止指向业务库）：
//! ```powershell
//! $env:DATABASE_URL="postgres://zcadmin_app@127.0.0.1:5432/zcadmin_itest"
//! $env:AUTH_FORCE_PASSWORD_CHANGE="false"
//! cargo test -p server --test crm_activity -- --ignored --test-threads=1
//! ```

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use serde_json::{json, Value};
use sqlx::types::Uuid;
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

fn suffix() -> String {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_millis();
    format!("{millis}")
}

async fn create_customer(router: &axum::Router, cookie: &str, tag: &str) -> String {
    let (status, body) = call(
        router,
        "POST",
        "/api/crm/customers",
        Some(cookie),
        Some(json!({ "code": format!("ACT-{tag}"), "name": format!("跟进测试客户 {tag}") })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create customer failed: {body}");
    body["data"]["id"]
        .as_str()
        .expect("customer id")
        .to_string()
}

async fn create_activity(
    router: &axum::Router,
    cookie: &str,
    customer_id: &str,
    key: &str,
    next_action_at: Option<&str>,
) -> (StatusCode, Value) {
    call(
        router,
        "POST",
        "/api/crm/activities",
        Some(cookie),
        Some(json!({
            "customerId": customer_id,
            "activityType": "phone",
            "subject": "电话确认采购计划",
            "content": "客户确认下月启动招标",
            "nextActionAt": next_action_at,
            "idempotencyKey": key
        })),
    )
    .await
}

async fn list_activities(router: &axum::Router, cookie: &str, customer_id: &str) -> Vec<Value> {
    let uri = format!("/api/crm/customers/{customer_id}/activities");
    let (status, body) = call(router, "GET", &uri, Some(cookie), None).await;
    assert_eq!(status, StatusCode::OK, "list activities failed: {body}");
    body["data"].as_array().cloned().unwrap_or_default()
}

async fn build_app() -> kernel::app::App {
    let url = std::env::var("DATABASE_URL").expect("必须设置 DATABASE_URL");
    std::env::set_var("DATABASE_URL", url);
    let config = kernel::config::Config::load("config/default.toml").expect("config");
    kernel::app::build(config).await.expect("build app")
}

/// 统计某条跟进已入队的到期提醒通知数（带租户上下文，避免被 RLS 过滤成 0）。
async fn reminder_notifications(app: &kernel::app::App, activity_id: &str) -> i64 {
    let tenant: Uuid = sqlx::query_scalar("SELECT id FROM sys.sys_tenant WHERE code = 'default'")
        .fetch_one(&app.state.db)
        .await
        .expect("tenant");
    let mut tx = app.state.db.begin().await.expect("tx");
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.to_string())
        .execute(&mut *tx)
        .await
        .expect("tenant ctx");
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sys.sys_notification \
         WHERE kind = 'crm.activity.reminder' AND payload->>'activityId' = $1",
    )
    .bind(activity_id)
    .fetch_one(&mut *tx)
    .await
    .expect("count notifications");
    tx.commit().await.expect("commit");
    count
}

#[tokio::test]
#[ignore = "需要真实 PostgreSQL（DATABASE_URL，专用测试库）"]
async fn crm_activity_follow_up_flow() {
    let app = build_app().await;
    let router = &app.router;
    let admin = login_cookie(router, "admin", "admin123456").await;
    let tag = suffix();
    let customer = create_customer(router, &admin, &tag).await;
    let other_customer = create_customer(router, &admin, &format!("{tag}-B")).await;

    // 创建成功：返回待完成的下一次联系
    let key = format!("act-key-{tag}");
    let (status, created) = create_activity(
        router,
        &admin,
        &customer,
        &key,
        Some("2030-01-01T02:00:00Z"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create activity failed: {created}");
    let id = created["data"]["id"]
        .as_str()
        .expect("activity id")
        .to_string();
    assert_eq!(created["data"]["nextActionStatus"], "pending");
    assert_eq!(created["data"]["version"], 0);

    // 同键重试：返回同一记录，不产生第二行
    let (status, retried) = create_activity(
        router,
        &admin,
        &customer,
        &key,
        Some("2030-01-01T02:00:00Z"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "idempotent retry failed: {retried}");
    assert_eq!(retried["data"]["id"], created["data"]["id"]);
    let rows = list_activities(router, &admin, &customer).await;
    assert_eq!(rows.len(), 1, "幂等重试不应新增记录: {rows:?}");

    // 同键换客户：409，且不返回另一客户的记录
    let (status, body) = create_activity(
        router,
        &admin,
        &other_customer,
        &key,
        Some("2030-01-01T02:00:00Z"),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "跨客户幂等键应冲突: {body}");
    assert!(
        list_activities(router, &admin, &other_customer)
            .await
            .is_empty(),
        "跨客户幂等键不应写入新记录"
    );

    // 版本冲突：409
    let (status, body) = call(
        router,
        "POST",
        &format!("/api/crm/activities/{id}/complete"),
        Some(&admin),
        Some(json!({ "expectedVersion": 99 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "版本失配应 409: {body}");

    // 正常完成：状态推进、版本 +1
    let (status, completed) = call(
        router,
        "POST",
        &format!("/api/crm/activities/{id}/complete"),
        Some(&admin),
        Some(json!({ "expectedVersion": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "complete failed: {completed}");
    assert_eq!(completed["data"]["nextActionStatus"], "completed");
    assert_eq!(completed["data"]["version"], 1);

    // 重复完成：幂等返回当前状态（同一版本）
    let (status, again) = call(
        router,
        "POST",
        &format!("/api/crm/activities/{id}/complete"),
        Some(&admin),
        Some(json!({ "expectedVersion": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "repeat complete failed: {again}");
    assert_eq!(again["data"]["nextActionStatus"], "completed");
    assert_eq!(again["data"]["version"], 1);

    // 用旧版本完成：409
    let (status, body) = call(
        router,
        "POST",
        &format!("/api/crm/activities/{id}/complete"),
        Some(&admin),
        Some(json!({ "expectedVersion": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "旧版本完成应 409: {body}");

    // 没有下一次联系的记录：完成返回 400
    let (status, plain) =
        create_activity(router, &admin, &customer, &format!("act-plain-{tag}"), None).await;
    assert_eq!(status, StatusCode::OK, "create plain failed: {plain}");
    assert_eq!(plain["data"]["nextActionStatus"], "none");
    let plain_id = plain["data"]["id"].as_str().expect("plain id").to_string();
    let (status, body) = call(
        router,
        "POST",
        &format!("/api/crm/activities/{plain_id}/complete"),
        Some(&admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "无下一次联系应 422: {body}"
    );

    // 非法类型：400
    let (status, body) = call(
        router,
        "POST",
        "/api/crm/activities",
        Some(&admin),
        Some(json!({
            "customerId": customer,
            "activityType": "unknown",
            "subject": "x",
            "idempotencyKey": format!("act-bad-{tag}")
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "非法类型应 422: {body}"
    );

    // 软删：列表不再返回，重复删除 404
    let (status, body) = call(
        router,
        "DELETE",
        &format!("/api/crm/activities/{id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "delete failed: {body}");
    let rows = list_activities(router, &admin, &customer).await;
    assert_eq!(rows.len(), 1, "软删后时间线应只剩未删除记录: {rows:?}");
    assert_eq!(rows[0]["id"], plain["data"]["id"]);
    let (status, _) = call(
        router,
        "DELETE",
        &format!("/api/crm/activities/{id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "重复删除应 404");
}

#[tokio::test]
#[ignore = "需要真实 PostgreSQL（DATABASE_URL，专用测试库）"]
async fn crm_activity_permissions_and_data_scope() {
    let app = build_app().await;
    let router = &app.router;
    let admin = login_cookie(router, "admin", "admin123456").await;
    let tag = suffix();
    let customer = create_customer(router, &admin, &tag).await;
    let key = format!("act-scope-{tag}");
    let (status, created) = create_activity(router, &admin, &customer, &key, None).await;
    assert_eq!(status, StatusCode::OK, "create activity failed: {created}");
    let activity_id = created["data"]["id"].as_str().expect("id").to_string();

    // 无角色用户：403
    let username = format!("act_user_{tag}");
    let (status, body) = call(
        router,
        "POST",
        "/api/system/users",
        Some(&admin),
        Some(json!({
            "username": username,
            "displayName": "跟进权限测试",
            "password": "Activity#12345"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create user failed: {body}");
    let user_id = body["data"]["id"].as_str().expect("user id").to_string();
    let user_cookie = login_cookie(router, &username, "Activity#12345").await;

    let (status, body) = call(
        router,
        "GET",
        &format!("/api/crm/customers/{customer}/activities"),
        Some(&user_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "无权限应 403: {body}");
    let (status, body) = create_activity(router, &user_cookie, &customer, "k-403", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "无权限新增应 403: {body}");

    // 授予跟进权限但数据范围=self：看不到他人客户 → 404
    let (status, perms) = call(router, "GET", "/api/system/permissions", Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "permissions failed: {perms}");
    let wanted = [
        "crm:customer:list",
        "crm:customer:add",
        "crm:activity:list",
        "crm:activity:add",
        "crm:activity:edit",
        "crm:activity:delete",
    ];
    let ids: Vec<String> = perms["data"]
        .as_array()
        .expect("permissions array")
        .iter()
        .filter(|p| p["code"].as_str().is_some_and(|c| wanted.contains(&c)))
        .filter_map(|p| p["id"].as_str().map(str::to_string))
        .collect();
    assert_eq!(ids.len(), wanted.len(), "权限点应已同步到 sys_permission");

    let (status, role) = call(
        router,
        "POST",
        "/api/system/roles",
        Some(&admin),
        Some(json!({
            "code": format!("act_self_{tag}"),
            "name": format!("跟进自助 {tag}"),
            "dataScope": "self"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create role failed: {role}");
    let role_id = role["data"]["id"].as_str().expect("role id").to_string();
    let (status, body) = call(
        router,
        "PUT",
        &format!("/api/system/roles/{role_id}/permissions"),
        Some(&admin),
        Some(json!({ "ids": ids })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "role perms failed: {body}");
    let (status, body) = call(
        router,
        "PUT",
        &format!("/api/system/users/{user_id}/roles"),
        Some(&admin),
        Some(json!({ "ids": [role_id] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "assign role failed: {body}");

    // 角色变更会撤销该用户已有会话（system_user_roles），必须重新登录再验证。
    let user_cookie = login_cookie(router, &username, "Activity#12345").await;

    let (status, body) = call(
        router,
        "GET",
        &format!("/api/crm/customers/{customer}/activities"),
        Some(&user_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "越权时间线应 404: {body}");
    let (status, body) = create_activity(
        router,
        &user_cookie,
        &customer,
        &format!("k-scope-{tag}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "越权新增应 404: {body}");
    let (status, body) = call(
        router,
        "POST",
        &format!("/api/crm/activities/{activity_id}/complete"),
        Some(&user_cookie),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "越权完成应 404: {body}");
    let (status, body) = call(
        router,
        "DELETE",
        &format!("/api/crm/activities/{activity_id}"),
        Some(&user_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "越权删除应 404: {body}");

    // 本人客户可见：数据范围放行
    let (status, own) = call(
        router,
        "POST",
        "/api/crm/customers",
        Some(&user_cookie),
        Some(json!({ "code": format!("ACT-OWN-{tag}"), "name": "自建客户" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "user create customer failed: {own}");
    let own_id = own["data"]["id"].as_str().expect("own id").to_string();
    let (status, body) =
        create_activity(router, &user_cookie, &own_id, &format!("k-own-{tag}"), None).await;
    assert_eq!(status, StatusCode::OK, "本人客户应可新增: {body}");
    let rows = list_activities(router, &user_cookie, &own_id).await;
    assert_eq!(rows.len(), 1, "本人客户应看到自己的跟进: {rows:?}");
}

#[tokio::test]
#[ignore = "需要真实 PostgreSQL（DATABASE_URL，专用测试库）"]
async fn crm_activity_reminder_scan_is_idempotent() {
    let app = build_app().await;
    let router = &app.router;
    let admin = login_cookie(router, "admin", "admin123456").await;
    let tag = suffix();
    let customer = create_customer(router, &admin, &tag).await;
    let key = format!("act-remind-{tag}");
    // 下一次联系时间设为过去，立刻进入到期扫描范围
    let (status, created) = create_activity(
        router,
        &admin,
        &customer,
        &key,
        Some("2020-01-01T00:00:00Z"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create activity failed: {created}");
    let activity_id = created["data"]["id"].as_str().expect("id").to_string();

    let first = plugin_crm::scan_activity_reminders(&app.state.db)
        .await
        .expect("scan reminders");
    assert!(first >= 1, "到期提醒应至少入队一条，实际 {first}");

    assert_eq!(
        reminder_notifications(&app, &activity_id).await,
        1,
        "每条到期跟进只应入队一条提醒"
    );

    // 重复扫描：不重复入队
    let second = plugin_crm::scan_activity_reminders(&app.state.db)
        .await
        .expect("scan reminders again");
    assert_eq!(second, 0, "已提醒过的记录不应重复入队");
    assert_eq!(reminder_notifications(&app, &activity_id).await, 1);

    // 完成后不再进入提醒范围
    let (status, body) = call(
        router,
        "POST",
        &format!("/api/crm/activities/{activity_id}/complete"),
        Some(&admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "complete failed: {body}");
    let third = plugin_crm::scan_activity_reminders(&app.state.db)
        .await
        .expect("scan after complete");
    assert_eq!(third, 0, "已完成的下一次联系不应再提醒");
    assert_eq!(reminder_notifications(&app, &activity_id).await, 1);

    // 清理本次用例入队的通知，避免同一测试库后续用例（如通知中心投递）把它一起派发。
    let tenant: Uuid = sqlx::query_scalar("SELECT id FROM sys.sys_tenant WHERE code = 'default'")
        .fetch_one(&app.state.db)
        .await
        .expect("tenant");
    let mut tx = app.state.db.begin().await.expect("tx");
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.to_string())
        .execute(&mut *tx)
        .await
        .expect("tenant ctx");
    sqlx::query(
        "DELETE FROM sys.sys_notification \
         WHERE kind = 'crm.activity.reminder' AND payload->>'activityId' = $1",
    )
    .bind(&activity_id)
    .execute(&mut *tx)
    .await
    .expect("cleanup notifications");
    tx.commit().await.expect("commit");
}

#[tokio::test]
#[ignore = "需要真实 PostgreSQL（DATABASE_URL，专用测试库）"]
async fn crm_activity_records_opportunity_stage_event() {
    let app = build_app().await;
    let router = &app.router;
    let admin = login_cookie(router, "admin", "admin123456").await;
    let tag = suffix();
    let customer = create_customer(router, &admin, &tag).await;

    let (status, opp) = call(
        router,
        "POST",
        "/api/crm/opportunities",
        Some(&admin),
        Some(json!({
            "customerId": customer,
            "name": format!("阶段事件商机 {tag}"),
            "stage": "initial",
            "amountCents": 100000
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create opportunity failed: {opp}");
    let opp_id = opp["data"]["id"]
        .as_str()
        .expect("opportunity id")
        .to_string();

    // 创建商机不产生系统事件
    assert!(
        list_activities(router, &admin, &customer).await.is_empty(),
        "创建商机不应写入时间线"
    );

    let (status, body) = call(
        router,
        "PATCH",
        &format!("/api/crm/opportunities/{opp_id}"),
        Some(&admin),
        Some(json!({ "stage": "proposal" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "move stage failed: {body}");

    let rows = list_activities(router, &admin, &customer).await;
    let system = rows
        .iter()
        .find(|a| a["activityType"] == "system")
        .unwrap_or_else(|| panic!("阶段变更应写入系统事件: {rows:?}"));
    let content = system["content"].as_str().unwrap_or_default();
    assert!(
        content.contains("initial") && content.contains("proposal"),
        "系统事件内容应包含阶段变化: {system:?}"
    );
    assert_eq!(system["nextActionStatus"], "none");

    // 阶段未变化：不重复写入
    let (status, body) = call(
        router,
        "PATCH",
        &format!("/api/crm/opportunities/{opp_id}"),
        Some(&admin),
        Some(json!({ "stage": "proposal", "name": format!("阶段事件商机 {tag} v2") })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "noop update failed: {body}");
    let rows = list_activities(router, &admin, &customer).await;
    assert_eq!(
        rows.iter()
            .filter(|a| a["activityType"] == "system")
            .count(),
        1,
        "阶段未变化不应重复写入系统事件: {rows:?}"
    );
}
