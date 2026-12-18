//! 审批签名模式与流转补全回归（F3）：会签(all)、或签(any)、金额条件跳步、转交、加签。
#![cfg(feature = "plugin-workflow")]

use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use kernel::config::Config;
use kernel::plugin::Plugin;
use kernel::session::Session;
use kernel::{tenant::TenantTx, AppState};
use serde_json::{json, Value};
use sqlx::{migrate::Migrator, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

static KERNEL: Migrator = sqlx::migrate!("../../crates/kernel/migrations");

async fn prepare(pool: &PgPool) -> (AppState, Uuid) {
    kernel::db::ensure_schema(pool, "sys")
        .await
        .expect("sys schema");
    kernel::db::run_migrations(pool, "sys", &KERNEL)
        .await
        .expect("kernel migration");
    kernel::db::ensure_schema(pool, "workflow")
        .await
        .expect("workflow schema");
    let migration = plugin_workflow::WorkflowPlugin
        .migrations()
        .expect("workflow migration");
    kernel::db::run_migrations(pool, "workflow", migration)
        .await
        .expect("workflow migration");
    let tenant = Uuid::now_v7();
    sqlx::query("INSERT INTO sys.sys_tenant (id, code, name, status) VALUES ($1, 'wf-sign', 'wf sign', 'active')")
        .bind(tenant)
        .execute(pool)
        .await
        .expect("tenant");
    let mut config = Config::default();
    config.storage.local_dir = std::env::temp_dir()
        .join(format!("zcadmin-wf-sign-{tenant}"))
        .display()
        .to_string();
    (AppState::new(pool.clone(), config).expect("state"), tenant)
}

async fn make_user(state: &AppState, tenant: Uuid, name: &str) -> (Uuid, String) {
    let user = Uuid::now_v7();
    let mut tx = TenantTx::begin_tenant(&state.db, tenant).await.expect("tx");
    sqlx::query(
        "INSERT INTO sys.sys_user (id, tenant_id, username, display_name, password_hash) \
         VALUES ($1, $2, $3, $3, 'unused')",
    )
    .bind(user)
    .bind(tenant)
    .bind(name)
    .execute(&mut *tx)
    .await
    .expect("user");
    tx.commit().await.expect("commit");
    let now = sqlx::types::chrono::Utc::now();
    let perms = [
        "workflow:request:list",
        "workflow:request:get",
        "workflow:request:add",
        "workflow:request:approve",
        "workflow:flow:manage",
    ];
    let token = state
        .sessions
        .create(
            Session {
                id: Uuid::now_v7(),
                user_id: user,
                tenant_id: tenant,
                dept_id: None,
                data_scope: "all".into(),
                username: name.to_string(),
                permissions: perms.iter().map(|p| p.to_string()).collect(),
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
        .expect("session");
    (user, token)
}

async fn call(
    router: &axum::Router,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, format!("zcadmin_token={token}"));
    let req = match body {
        Some(v) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(v.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };
    let resp = router.clone().oneshot(req).await.expect("router");
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 4 * 1024 * 1024).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn create_flow(router: &axum::Router, token: &str, code: &str, steps: Value) -> String {
    let (s, flow) = call(
        router,
        "POST",
        "/flows",
        token,
        Some(json!({ "code": code, "name": code, "bizType": "contract", "enabled": true, "steps": steps })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{flow}");
    flow["data"]["id"].as_str().expect("flow id").to_string()
}

async fn create_request(
    router: &axum::Router,
    token: &str,
    code: &str,
    flow_id: &str,
    amount: i64,
) -> String {
    let (s, body) = call(
        router,
        "POST",
        "/requests",
        token,
        Some(json!({ "code": code, "title": code, "bizType": "contract", "amountCents": amount, "flowId": flow_id })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    body["data"]["id"].as_str().expect("request id").to_string()
}

async fn decide(
    router: &axum::Router,
    rid: &str,
    token: &str,
    action: &str,
) -> (StatusCode, Value) {
    call(
        router,
        "POST",
        &format!("/requests/{rid}/decide"),
        token,
        Some(json!({ "action": action })),
    )
    .await
}

async fn steps_of(router: &axum::Router, rid: &str, token: &str) -> Value {
    let (s, body) = call(
        router,
        "GET",
        &format!("/requests/{rid}/steps"),
        token,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    body["data"].clone()
}

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 及创建测试数据库权限"]
async fn countersign_requires_every_approver(pool: PgPool) {
    let (state, tenant) = prepare(&pool).await;
    let router = plugin_workflow::WorkflowPlugin
        .routes()
        .with_state(state.clone());
    let (_c, ct) = make_user(&state, tenant, "sg-c").await;
    let (a1, a1t) = make_user(&state, tenant, "sg-a1").await;
    let (a2, a2t) = make_user(&state, tenant, "sg-a2").await;
    let (_a3, a3t) = make_user(&state, tenant, "sg-a3").await;

    let flow_id = create_flow(
        &router,
        &ct,
        "countersign",
        json!([
            { "stepNo": 1, "name": "会签", "approverKind": "user", "approverRef": a1, "signMode": "all", "approverUserIds": [a1, a2] },
            { "stepNo": 2, "name": "终审", "approverKind": "user", "approverRef": _a3, "signMode": "single" }
        ]),
    )
    .await;
    let rid = create_request(&router, &ct, "SG-ALL-1", &flow_id, 5000).await;

    // 非会签人不能表态
    let (s, _) = decide(&router, &rid, &a3t, "approve").await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // a1 通过后仍停在第 1 步（进度 1/2）
    let (s, body) = decide(&router, &rid, &a1t, "approve").await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["status"], "pending");
    assert_eq!(body["data"]["currentStepNo"], 1);
    let steps = steps_of(&router, &rid, &ct).await;
    assert_eq!(steps[0]["approvalDone"], 1);
    assert_eq!(steps[0]["approvalTotal"], 2);
    assert_eq!(steps[0]["signMode"], "all");

    // 同一步仍在会签，但只剩 a2 有待办；列表动作和写端判定必须一致。
    for (actor, count) in [(&a1t, 0), (&a2t, 1)] {
        let (status, page) = call(&router, "GET", "/requests?view=todo", actor, None).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        assert_eq!(page["data"]["page"]["total"], count);
        let (status, detail) = call(&router, "GET", &format!("/requests/{rid}"), actor, None).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        let actions = detail["data"]["availableActions"]
            .as_array()
            .expect("actions");
        assert_eq!(actions.contains(&json!("approve")), count == 1);
    }

    // a1 不可重复表态
    let (s, _) = decide(&router, &rid, &a1t, "approve").await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // a2 通过后进入第 2 步；a3 通过后 approved
    let (s, body) = decide(&router, &rid, &a2t, "approve").await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["currentStepNo"], 2);
    let (s, body) = decide(&router, &rid, &a3t, "approve").await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["status"], "approved");
}

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 及创建测试数据库权限"]
async fn orsign_any_approver_completes_step(pool: PgPool) {
    let (state, tenant) = prepare(&pool).await;
    let router = plugin_workflow::WorkflowPlugin
        .routes()
        .with_state(state.clone());
    let (_c, ct) = make_user(&state, tenant, "or-c").await;
    let (a1, _a1t) = make_user(&state, tenant, "or-a1").await;
    let (a2, a2t) = make_user(&state, tenant, "or-a2").await;
    let (_a3, a3t) = make_user(&state, tenant, "or-a3").await;

    let flow_id = create_flow(
        &router,
        &ct,
        "orsign",
        json!([
            { "stepNo": 1, "name": "或签", "approverKind": "user", "approverRef": a1, "signMode": "any", "approverUserIds": [a1, a2] },
            { "stepNo": 2, "name": "终审", "approverKind": "user", "approverRef": _a3, "signMode": "single" }
        ]),
    )
    .await;
    let rid = create_request(&router, &ct, "SG-ANY-1", &flow_id, 5000).await;

    // a2 率先通过即完成第 1 步
    let (s, body) = decide(&router, &rid, &a2t, "approve").await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["currentStepNo"], 2);
    let (s, body) = decide(&router, &rid, &a3t, "approve").await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["status"], "approved");
}

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 及创建测试数据库权限"]
async fn amount_condition_skips_step(pool: PgPool) {
    let (state, tenant) = prepare(&pool).await;
    let router = plugin_workflow::WorkflowPlugin
        .routes()
        .with_state(state.clone());
    let (_c, ct) = make_user(&state, tenant, "cd-c").await;
    let (a1, a1t) = make_user(&state, tenant, "cd-a1").await;
    let (a2, _a2t) = make_user(&state, tenant, "cd-a2").await;

    let flow_id = create_flow(
        &router,
        &ct,
        "conditional",
        json!([
            { "stepNo": 1, "name": "初审", "approverKind": "user", "approverRef": a1, "signMode": "single" },
            { "stepNo": 2, "name": "大额终审", "approverKind": "user", "approverRef": a2, "signMode": "single", "conditionMinAmountCents": 100000 }
        ]),
    )
    .await;

    // 小额：终审步被跳过，初审通过即 approved
    let rid = create_request(&router, &ct, "SG-COND-1", &flow_id, 1000).await;
    let steps = steps_of(&router, &rid, &ct).await;
    assert_eq!(steps[1]["status"], "skipped");
    let (s, body) = decide(&router, &rid, &a1t, "approve").await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["status"], "approved");

    // 大额：终审步生效
    let rid2 = create_request(&router, &ct, "SG-COND-2", &flow_id, 200000).await;
    let steps = steps_of(&router, &rid2, &ct).await;
    assert_eq!(steps[1]["status"], "pending");
}

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 及创建测试数据库权限"]
async fn transfer_and_add_sign(pool: PgPool) {
    let (state, tenant) = prepare(&pool).await;
    let router = plugin_workflow::WorkflowPlugin
        .routes()
        .with_state(state.clone());
    let (_c, ct) = make_user(&state, tenant, "tr-c").await;
    let (a1, a1t) = make_user(&state, tenant, "tr-a1").await;
    let (a2, a2t) = make_user(&state, tenant, "tr-a2").await;
    let (a3, a3t) = make_user(&state, tenant, "tr-a3").await;

    let flow_id = create_flow(
        &router,
        &ct,
        "transfer-addsign",
        json!([
            { "stepNo": 1, "name": "初审", "approverKind": "user", "approverRef": a1, "signMode": "single" },
            { "stepNo": 2, "name": "终审", "approverKind": "user", "approverRef": a2, "signMode": "single" }
        ]),
    )
    .await;
    let rid = create_request(&router, &ct, "SG-TR-1", &flow_id, 5000).await;

    // a1 转交当前步给 a3
    let steps = steps_of(&router, &rid, &ct).await;
    let step1_id = steps[0]["id"].as_str().expect("step id").to_string();
    let (s, body) = call(
        &router,
        "POST",
        &format!("/requests/{rid}/steps/{step1_id}/transfer"),
        &a1t,
        Some(json!({ "toUserId": a3 })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");

    // a1 已无权审批，a3 可以
    let (s, _) = decide(&router, &rid, &a1t, "approve").await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // 非当前审批人（a2）无权加签
    let (s, _) = call(
        &router,
        "POST",
        &format!("/requests/{rid}/add-sign"),
        &a2t,
        Some(json!({ "userId": a1 })),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // 当前审批人 a3 加签：把 a1 插入当前步之后
    let (s, body) = call(
        &router,
        "POST",
        &format!("/requests/{rid}/add-sign"),
        &a3t,
        Some(json!({ "userId": a1, "position": "after_current" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["stepNo"], 2);

    // 流转：a3(步1) → a1(加签步2) → a2(终审步3)
    let (s, body) = decide(&router, &rid, &a3t, "approve").await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["currentStepNo"], 2);
    assert_eq!(body["data"]["totalSteps"], 3);
    let (s, body) = decide(&router, &rid, &a1t, "approve").await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["currentStepNo"], 3);
    let (s, body) = decide(&router, &rid, &a2t, "approve").await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["status"], "approved");
}
