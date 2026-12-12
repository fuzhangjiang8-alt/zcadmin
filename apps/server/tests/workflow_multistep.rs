//! 多级审批真库回归（F3）：流程定义、快照、按步审批（用户/角色）、
//! 自审拒绝、越步拒绝、终态与 Outbox 事件。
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
    sqlx::query("INSERT INTO sys.sys_tenant (id, code, name, status) VALUES ($1, 'wf-multi', 'wf multi', 'active')")
        .bind(tenant)
        .execute(pool)
        .await
        .expect("tenant");
    let mut config = Config::default();
    config.storage.local_dir = std::env::temp_dir()
        .join(format!("zcadmin-wf-multi-{tenant}"))
        .display()
        .to_string();
    (AppState::new(pool.clone(), config).expect("state"), tenant)
}

/// 建用户并签发带指定权限的会话（直连 DB + 会话表）。
async fn make_user(state: &AppState, tenant: Uuid, name: &str, perms: &[&str]) -> (Uuid, String) {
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

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 及创建测试数据库权限"]
async fn multi_step_flow_enforces_order_and_approvers(pool: PgPool) {
    let (state, tenant) = prepare(&pool).await;
    let router = plugin_workflow::WorkflowPlugin
        .routes()
        .with_state(state.clone());
    let all = [
        "workflow:request:list",
        "workflow:request:get",
        "workflow:request:add",
        "workflow:request:approve",
        "workflow:flow:manage",
    ];
    let (creator, creator_tok) = make_user(&state, tenant, "wf-creator", &all).await;
    let (approver1, a1_tok) = make_user(&state, tenant, "wf-approver1", &all).await;
    let (approver2, a2_tok) = make_user(&state, tenant, "wf-approver2", &all).await;

    // 角色（第二步）+ 成员
    let role = Uuid::now_v7();
    {
        let mut tx = TenantTx::begin_tenant(&state.db, tenant).await.expect("tx");
        sqlx::query("INSERT INTO sys.sys_role (id, tenant_id, code, name) VALUES ($1, $2, 'wf-approver-role', '终审角色')")
            .bind(role)
            .bind(tenant)
            .execute(&mut *tx)
            .await
            .expect("role");
        sqlx::query("INSERT INTO sys.sys_user_role (user_id, role_id) VALUES ($1, $2)")
            .bind(approver2)
            .bind(role)
            .execute(&mut *tx)
            .await
            .expect("membership");
        tx.commit().await.expect("commit");
    }

    // 建流程：步1=user approver1，步2=role
    let (s, flow) = call(
        &router,
        "POST",
        "/flows",
        &creator_tok,
        Some(json!({
            "code": "contract-2step",
            "name": "合同两级审批",
            "bizType": "contract",
            "enabled": true,
            "steps": [
                { "stepNo": 1, "name": "初审", "approverKind": "user", "approverRef": approver1 },
                { "stepNo": 2, "name": "终审", "approverKind": "role", "approverRef": role }
            ]
        })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{flow}");
    let flow_id = flow["data"]["id"].as_str().expect("flow id").to_string();

    let (s, req_body) = call(
        &router,
        "POST",
        "/requests",
        &creator_tok,
        Some(json!({
            "code": "WF-MULTI-1", "title": "两级合同审批", "bizType": "contract",
            "amountCents": 1000, "flowId": flow_id
        })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{req_body}");
    let rid = req_body["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(req_body["data"]["currentStepNo"], 1);
    assert_eq!(req_body["data"]["totalSteps"], 2);
    let uri = format!("/requests/{rid}/decide");

    // 越步者（第二步角色成员）现在审批 → 403；发起人自审 → 403
    let (s, _) = call(
        &router,
        "POST",
        &uri,
        &a2_tok,
        Some(json!({ "action": "approve" })),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = call(
        &router,
        "POST",
        &uri,
        &creator_tok,
        Some(json!({ "action": "approve" })),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // 第一步通过 → 仍 pending，步号前进
    let (s, body) = call(
        &router,
        "POST",
        &uri,
        &a1_tok,
        Some(json!({ "action": "approve", "note": "初审通过" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["status"], "pending");
    assert_eq!(body["data"]["currentStepNo"], 2);

    let (s, steps) = call(
        &router,
        "GET",
        &format!("/requests/{rid}/steps"),
        &creator_tok,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{steps}");
    assert_eq!(steps["data"][0]["status"], "approved");
    assert_eq!(steps["data"][1]["status"], "pending");

    // 第一步审批人再试 → 403；第二步（角色）通过 → approved 终态
    let (s, _) = call(
        &router,
        "POST",
        &uri,
        &a1_tok,
        Some(json!({ "action": "approve" })),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, body) = call(
        &router,
        "POST",
        &uri,
        &a2_tok,
        Some(json!({ "action": "approve", "note": "终审通过" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["status"], "approved");

    // Outbox：created / step_approved / approved 各一条
    let mut tx = TenantTx::begin_tenant(&state.db, tenant).await.expect("tx");
    let topics: Vec<String> = sqlx::query_scalar(
        "SELECT topic FROM sys.sys_outbox_event WHERE tenant_id = $1 ORDER BY created_at, topic",
    )
    .bind(tenant)
    .fetch_all(&mut *tx)
    .await
    .expect("topics");
    tx.commit().await.expect("commit");
    assert!(
        topics.contains(&"workflow.request.created".to_string()),
        "{topics:?}"
    );
    assert!(
        topics.contains(&"workflow.request.step_approved".to_string()),
        "{topics:?}"
    );
    assert!(
        topics.contains(&"workflow.request.approved".to_string()),
        "{topics:?}"
    );
    let _ = creator;
}

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 及创建测试数据库权限"]
async fn reject_skips_remaining_steps(pool: PgPool) {
    let (state, tenant) = prepare(&pool).await;
    let router = plugin_workflow::WorkflowPlugin
        .routes()
        .with_state(state.clone());
    let all = [
        "workflow:request:list",
        "workflow:request:get",
        "workflow:request:add",
        "workflow:request:approve",
        "workflow:flow:manage",
    ];
    let (_creator, creator_tok) = make_user(&state, tenant, "wf-r-creator", &all).await;
    let (_a1, a1_tok) = make_user(&state, tenant, "wf-r-a1", &all).await;
    let (a2, _a2_tok) = make_user(&state, tenant, "wf-r-a2", &all).await;

    let (s, flow) = call(
        &router,
        "POST",
        "/flows",
        &creator_tok,
        Some(json!({
            "code": "refund-2step", "name": "退款两级", "bizType": "refund", "enabled": true,
            "steps": [
                { "stepNo": 1, "name": "初审", "approverKind": "user", "approverRef": _a1 },
                { "stepNo": 2, "name": "终审", "approverKind": "user", "approverRef": a2 }
            ]
        })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{flow}");
    let flow_id = flow["data"]["id"].as_str().unwrap().to_string();
    let (s, req_body) = call(
        &router,
        "POST",
        "/requests",
        &creator_tok,
        Some(json!({ "code": "WF-REJ-1", "title": "退款驳回", "bizType": "refund", "flowId": flow_id })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{req_body}");
    let rid = req_body["data"]["id"].as_str().unwrap().to_string();

    let (s, body) = call(
        &router,
        "POST",
        &format!("/requests/{rid}/decide"),
        &a1_tok,
        Some(json!({ "action": "reject", "note": "资料不全" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["status"], "rejected");
    let (s, steps) = call(
        &router,
        "GET",
        &format!("/requests/{rid}/steps"),
        &creator_tok,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{steps}");
    assert_eq!(steps["data"][0]["status"], "rejected");
    assert_eq!(steps["data"][1]["status"], "skipped");
}
