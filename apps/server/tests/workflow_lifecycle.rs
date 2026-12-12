//! 审批决议与租户清理回归，在独立测试库运行正式迁移。
#![cfg(feature = "plugin-workflow")]

use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use kernel::config::Config;
use kernel::plugin::Plugin;
use kernel::session::Session;
use kernel::{tenant::TenantTx, AppState};
use sqlx::{migrate::Migrator, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

static KERNEL: Migrator = sqlx::migrate!("../../crates/kernel/migrations");

/// 初始化两个租户、工作流表和独立存储目录。
async fn prepare(pool: &PgPool) -> (AppState, Uuid, Uuid) {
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
    let active = Uuid::now_v7();
    let deleted = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO sys.sys_tenant (id, code, name, status, deleted_at) VALUES
         ($1, 'workflow-active', 'active', 'active', NULL),
         ($2, 'workflow-deleted', 'deleted', 'deleted', now() - interval '60 days')",
    )
    .bind(active)
    .bind(deleted)
    .execute(pool)
    .await
    .expect("tenants");
    let mut config = Config::default();
    config.storage.local_dir = std::env::temp_dir()
        .join(format!("zcadmin-workflow-{active}"))
        .display()
        .to_string();
    (
        AppState::new(pool.clone(), config).expect("state"),
        active,
        deleted,
    )
}

/// 创建带范围权限的真实会话，供 Router 构造认证请求。
async fn login(state: &AppState, tenant: Uuid, user: Uuid) -> String {
    let mut tx = TenantTx::begin_tenant(&state.db, tenant)
        .await
        .expect("tenant tx");
    sqlx::query("INSERT INTO sys.sys_user (id, tenant_id, username, display_name, password_hash) VALUES ($1, $2, 'workflow-test', 'Workflow test', 'unused')")
        .bind(user).bind(tenant).execute(&mut *tx).await.expect("user");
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
                data_scope: "all".into(),
                username: "workflow-test".into(),
                permissions: vec!["workflow:request:approve".into()],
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

/// 在租户上下文内写入一张待决议审批单。
async fn insert_request(pool: &PgPool, tenant: Uuid, user: Uuid) -> Uuid {
    let id = Uuid::now_v7();
    let mut tx = TenantTx::begin(pool, tenant, user)
        .await
        .expect("tenant tx");
    sqlx::query(
        "INSERT INTO workflow.workflow_request (id, tenant_id, code, title, owner_id, created_by)
         VALUES ($1, $2, 'test', 'test', $3, $3)",
    )
    .bind(id)
    .bind(tenant)
    .bind(user)
    .execute(&mut *tx)
    .await
    .expect("request");
    tx.commit().await.expect("commit");
    id
}

/// 通过真实路由提交决议并核对响应状态。
async fn decide(router: &axum::Router, id: Uuid, token: &str, version: i32) -> StatusCode {
    let request = Request::post(format!("/requests/{id}/decide"))
        .header(header::COOKIE, format!("zcadmin_token={token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::json!({"action":"approve","expectedVersion":version}).to_string(),
        ))
        .expect("request");
    let response = router.clone().oneshot(request).await.expect("router");
    let status = response.status();
    if status == StatusCode::INTERNAL_SERVER_ERROR {
        let body = to_bytes(response.into_body(), 4096).await.expect("body");
        panic!("workflow server error: {}", String::from_utf8_lossy(&body));
    }
    status
}

/// 在回滚事务内创建临时非特权角色，覆盖普通角色及表 owner 的 FORCE RLS 行为。
async fn verify_decision_rls(pool: &PgPool, active: Uuid, other: Uuid) {
    let suffix = Uuid::new_v4().simple();
    let owner = format!("workflow_owner_{suffix}");
    let reader = format!("workflow_reader_{suffix}");
    let mut tx = pool.begin().await.expect("begin role fixture");
    sqlx::raw_sql(&format!(
        "CREATE ROLE {owner} NOSUPERUSER NOBYPASSRLS;
         CREATE ROLE {reader} NOSUPERUSER NOBYPASSRLS;
         ALTER TABLE workflow.workflow_request_decision OWNER TO {owner};
         GRANT USAGE ON SCHEMA workflow TO {owner}, {reader};
         GRANT SELECT ON workflow.workflow_request_decision TO {reader};"
    ))
    .execute(&mut *tx)
    .await
    .expect("test roles");
    for role in [reader, owner] {
        sqlx::query(&format!("SET LOCAL ROLE {role}"))
            .execute(&mut *tx)
            .await
            .expect("set role");
        for (tenant, expected) in [
            (String::new(), 0_i64),
            (other.to_string(), 0),
            (active.to_string(), 1),
        ] {
            sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
                .bind(tenant)
                .execute(&mut *tx)
                .await
                .expect("context");
            let rows: i64 =
                sqlx::query_scalar("SELECT count(*) FROM workflow.workflow_request_decision")
                    .fetch_one(&mut *tx)
                    .await
                    .expect("history visibility");
            assert_eq!(rows, expected, "role {role}");
        }
        sqlx::query("RESET ROLE")
            .execute(&mut *tx)
            .await
            .expect("reset role");
    }
    tx.rollback().await.expect("discard temporary roles");
}

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 测试库及建库权限"]
async fn decisions_and_purge_preserve_tenant_isolation(pool: PgPool) {
    let (state, active, deleted) = prepare(&pool).await;
    let user = Uuid::now_v7();
    let active_id = insert_request(&pool, active, user).await;
    let deleted_id = insert_request(&pool, deleted, user).await;
    let token = login(&state, active, user).await;
    let router = plugin_workflow::router().with_state(state.clone());

    assert_eq!(
        decide(&router, deleted_id, &token, 1).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        decide(&router, active_id, &token, 0).await,
        StatusCode::CONFLICT
    );
    let (first, second) = tokio::join!(
        decide(&router, active_id, &token, 1),
        decide(&router, active_id, &token, 1),
    );
    assert!([first, second].contains(&StatusCode::OK));
    assert!([first, second].contains(&StatusCode::CONFLICT));
    let mut tx = TenantTx::begin_tenant(&pool, active)
        .await
        .expect("tenant tx");
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow.workflow_request_decision WHERE request_id = $1 AND tenant_id = $2",
    ).bind(active_id).bind(active).fetch_one(&mut *tx).await.expect("history");
    assert_eq!(count, 1);
    tx.commit().await.expect("commit");

    let preview = kernel::tenant_purge::purge_deleted_tenants(&pool, 30, true)
        .await
        .expect("preview");
    assert_eq!(preview.purged, 0);
    assert_eq!(
        preview.details[0].table_rows["workflow.workflow_request"],
        1
    );
    let workflow_plugin = plugin_workflow::WorkflowPlugin;
    kernel::system::sync_plugin_menus(&pool, &workflow_plugin.menus())
        .await
        .expect("menus");
    kernel::system::sync_plugin_menus(&pool, &workflow_plugin.menus())
        .await
        .expect("menus repeat");
    let mut tx = TenantTx::begin_tenant(&pool, active)
        .await
        .expect("tenant tx");
    let menus: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sys.sys_menu WHERE tenant_id = $1 AND path = '/workflow/requests'",
    )
    .bind(active)
    .fetch_one(&mut *tx)
    .await
    .expect("menus");
    assert_eq!(menus, 1);
    tx.commit().await.expect("commit");
    let actual = kernel::tenant_purge::purge_deleted_tenants(&pool, 30, false)
        .await
        .expect("purge");
    assert_eq!(actual.purged, 1);
    for (tenant, expected) in [(deleted, 0_i64), (active, 1)] {
        let mut tx = TenantTx::begin_tenant(&pool, tenant)
            .await
            .expect("tenant tx");
        let rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM workflow.workflow_request WHERE tenant_id = $1",
        )
        .bind(tenant)
        .fetch_one(&mut *tx)
        .await
        .expect("requests");
        assert_eq!(rows, expected);
        tx.commit().await.expect("commit");
    }
    std::fs::remove_dir(&state.config.storage.local_dir).expect("clean storage");
}

#[sqlx::test(migrations = false)]
#[ignore = "需要独立 PostgreSQL 测试集群及建库、建角色权限"]
async fn decision_history_is_protected_for_owner_and_plain_role(pool: PgPool) {
    let (state, active, other) = prepare(&pool).await;
    let user = Uuid::now_v7();
    let id = insert_request(&pool, active, user).await;
    let token = login(&state, active, user).await;
    let router = plugin_workflow::router().with_state(state.clone());
    assert_eq!(decide(&router, id, &token, 1).await, StatusCode::OK);
    verify_decision_rls(&pool, active, other).await;
    std::fs::remove_dir(&state.config.storage.local_dir).expect("clean storage");
}
