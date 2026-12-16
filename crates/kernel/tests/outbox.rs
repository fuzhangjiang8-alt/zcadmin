//! Outbox 真库回归（0078）：同事务写入、成功投递、未知主题死信、失败退避上限。
//! handler 在本测试文件用 inventory 注册（与插件同一机制）。

use kernel::outbox::{OutboxEvent, OutboxFuture};
use kernel::tenant::TenantTx;
use sqlx::{migrate::Migrator, PgPool};
use std::sync::atomic::{AtomicUsize, Ordering};
use uuid::Uuid;

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");
static ECHO_CALLS: AtomicUsize = AtomicUsize::new(0);

fn echo_handler<'a>(_pool: &'a PgPool, _event: &'a OutboxEvent) -> OutboxFuture<'a> {
    Box::pin(async move {
        ECHO_CALLS.fetch_add(1, Ordering::SeqCst);
        Ok(())
    })
}

fn fail_handler<'a>(_pool: &'a PgPool, _event: &'a OutboxEvent) -> OutboxFuture<'a> {
    Box::pin(async move { Err(anyhow::anyhow!("boom")) })
}

inventory::submit! {
    kernel::outbox::OutboxHandlerRegistration { subscriber: "test.echo", topic: "test.echo", run: echo_handler }
}
inventory::submit! {
    kernel::outbox::OutboxHandlerRegistration { subscriber: "test.fail", topic: "test.fail", run: fail_handler }
}

async fn prepare(pool: &PgPool) -> Uuid {
    kernel::db::ensure_schema(pool, "sys")
        .await
        .expect("schema");
    kernel::db::run_migrations(pool, "sys", &MIGRATOR)
        .await
        .expect("migrate");
    let tenant = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO sys.sys_tenant (id, code, name) VALUES ($1, 'outbox-test', 'outbox test')",
    )
    .bind(tenant)
    .execute(pool)
    .await
    .expect("tenant");
    tenant
}

async fn status_of(pool: &PgPool, tenant: Uuid, id: Uuid) -> (String, i32) {
    let mut tx = TenantTx::begin_tenant(pool, tenant).await.expect("tx");
    let row: (String, i32) = sqlx::query_as(
        "SELECT status, attempts FROM sys.sys_outbox_event WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .expect("row");
    tx.commit().await.expect("commit");
    row
}

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 及创建测试数据库权限"]
async fn record_is_transactional_and_dispatch_publishes(pool: PgPool) {
    let tenant = prepare(&pool).await;
    let actor = Uuid::now_v7();

    // 回滚的事务不应留下事件
    {
        let mut tx = TenantTx::begin_tenant(&pool, tenant).await.expect("tx");
        kernel::outbox::record(
            &mut tx,
            tenant,
            actor,
            "test.echo",
            Some("thing"),
            Some("1"),
            serde_json::json!({ "n": 1 }),
        )
        .await
        .expect("record rolled back");
        // 不 commit，drop 即回滚
    }
    let mut tx = TenantTx::begin_tenant(&pool, tenant).await.expect("tx");
    let n: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sys.sys_outbox_event WHERE tenant_id = $1")
            .bind(tenant)
            .fetch_one(&mut *tx)
            .await
            .expect("count");
    assert_eq!(n, 0, "回滚事务的事件不得落库");
    tx.commit().await.expect("commit");

    // 提交后可投递
    let id = {
        let mut tx = TenantTx::begin_tenant(&pool, tenant).await.expect("tx");
        let id = kernel::outbox::record(
            &mut tx,
            tenant,
            actor,
            "test.echo",
            Some("thing"),
            Some("2"),
            serde_json::json!({ "n": 2 }),
        )
        .await
        .expect("record");
        tx.commit().await.expect("commit");
        id
    };
    let before = ECHO_CALLS.load(Ordering::SeqCst);
    let published = kernel::outbox::dispatch_pending(&pool)
        .await
        .expect("dispatch");
    assert!(published >= 1);
    assert_eq!(ECHO_CALLS.load(Ordering::SeqCst), before + 1);
    assert_eq!(status_of(&pool, tenant, id).await, ("published".into(), 1));
}

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 及创建测试数据库权限"]
async fn unknown_topic_goes_dead_and_failures_exhaust_attempts(pool: PgPool) {
    let tenant = prepare(&pool).await;
    let actor = Uuid::now_v7();

    let unknown = {
        let mut tx = TenantTx::begin_tenant(&pool, tenant).await.expect("tx");
        let id = kernel::outbox::record(
            &mut tx,
            tenant,
            actor,
            "test.unknown",
            None,
            None,
            serde_json::json!({}),
        )
        .await
        .expect("record");
        tx.commit().await.expect("commit");
        id
    };
    let failing = {
        let mut tx = TenantTx::begin_tenant(&pool, tenant).await.expect("tx");
        let id = kernel::outbox::record(
            &mut tx,
            tenant,
            actor,
            "test.fail",
            None,
            None,
            serde_json::json!({}),
        )
        .await
        .expect("record");
        tx.commit().await.expect("commit");
        id
    };

    kernel::outbox::dispatch_pending(&pool)
        .await
        .expect("dispatch1");
    assert_eq!(status_of(&pool, tenant, unknown).await.0, "dead");
    let (st, attempts) = status_of(&pool, tenant, failing).await;
    assert_eq!((st.as_str(), attempts), ("pending", 1));

    // 把尝试次数推到上限前并清退避时间，再投一次应入死信。
    let mut tx = TenantTx::begin_tenant(&pool, tenant).await.expect("tx");
    sqlx::query(
        "UPDATE sys.sys_outbox_event SET attempts = 4, next_attempt_at = NULL WHERE id = $1",
    )
    .bind(failing)
    .execute(&mut *tx)
    .await
    .expect("age attempts");
    tx.commit().await.expect("commit");
    kernel::outbox::dispatch_pending(&pool)
        .await
        .expect("dispatch2");
    assert_eq!(status_of(&pool, tenant, failing).await, ("dead".into(), 5));
}
