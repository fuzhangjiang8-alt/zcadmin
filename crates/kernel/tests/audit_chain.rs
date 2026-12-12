//! 审计哈希链真库回归（迁移 0075）：旧行补链、断链识别、内容防改。

use chrono::Utc;
use kernel::tenant::TenantTx;
use sqlx::{migrate::Migrator, PgPool};
use uuid::Uuid;

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

async fn prepare(pool: &PgPool) -> Uuid {
    kernel::db::ensure_schema(pool, "sys")
        .await
        .expect("schema");
    kernel::db::run_migrations(pool, "sys", &MIGRATOR)
        .await
        .expect("migrate");
    let tenant = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO sys.sys_tenant (id, code, name) VALUES ($1, 'chain-test', 'chain test')",
    )
    .bind(tenant)
    .execute(pool)
    .await
    .expect("tenant");
    tenant
}

async fn insert_legacy(pool: &PgPool, tenant: Uuid) -> Uuid {
    let id = Uuid::now_v7();
    let mut tx = TenantTx::begin_tenant(pool, tenant).await.expect("tx");
    sqlx::query(
        "INSERT INTO sys.sys_audit_log (id, tenant_id, action, resource_type, result, created_at) \
         VALUES ($1, $2, 'legacy.action', 'legacy', 'success', now() - interval '2 days')",
    )
    .bind(id)
    .bind(tenant)
    .execute(&mut *tx)
    .await
    .expect("legacy");
    tx.commit().await.expect("commit");
    id
}

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 及创建测试数据库权限"]
async fn new_rows_backfill_legacy_and_chain_verifies(pool: PgPool) {
    let tenant = prepare(&pool).await;
    let legacy = insert_legacy(&pool, tenant).await;

    kernel::audit::record_with_meta(
        &pool,
        tenant,
        None,
        "system.chain.test",
        "test",
        Some("r1"),
        Some("127.0.0.1"),
        Some("agent"),
        Some(serde_json::json!({"b": 2, "a": 1})),
    )
    .await;

    let report = kernel::audit_chain::verify_tenant(&pool, tenant)
        .await
        .expect("verify");
    assert!(report.valid, "{report:?}");
    assert_eq!(report.checked, 2);

    // 旧行应已被补链：再追加一条仍保持完整。
    kernel::audit::record(
        &pool,
        tenant,
        None,
        "system.chain.second",
        "test",
        None,
        None,
    )
    .await;
    let report = kernel::audit_chain::verify_tenant(&pool, tenant)
        .await
        .expect("verify2");
    assert!(report.valid && report.checked == 3, "{report:?}");

    // 内容列在维护模式下也不可改（只有链三列可改）。
    let mut tx = TenantTx::begin_tenant(&pool, tenant).await.expect("tx");
    sqlx::query("SELECT set_config('app.audit_maintenance', 'on', true)")
        .execute(&mut *tx)
        .await
        .expect("flag");
    let err = sqlx::query("UPDATE sys.sys_audit_log SET action = 'tampered' WHERE id = $1")
        .bind(legacy)
        .execute(&mut *tx)
        .await
        .expect_err("content update must fail");
    assert!(err.to_string().contains("不可修改"), "{err}");
}

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 及创建测试数据库权限"]
async fn deleting_middle_row_breaks_chain(pool: PgPool) {
    let tenant = prepare(&pool).await;
    let _legacy = insert_legacy(&pool, tenant).await;
    kernel::audit::record(&pool, tenant, None, "a.one", "test", None, None).await;
    kernel::audit::record(&pool, tenant, None, "a.two", "test", None, None).await;

    // 合法维护删除中间一行（模拟分区外的人为删除），校验必须报 prev_mismatch。
    let middle: Uuid = {
        let mut tx = TenantTx::begin_tenant(&pool, tenant).await.expect("tx");
        let id: Uuid = sqlx::query_scalar(
            "SELECT id FROM sys.sys_audit_log WHERE tenant_id = $1 AND action = 'a.one'",
        )
        .bind(tenant)
        .fetch_one(&mut *tx)
        .await
        .expect("middle");
        sqlx::query("SELECT set_config('app.audit_maintenance', 'on', true)")
            .execute(&mut *tx)
            .await
            .expect("flag");
        sqlx::query("DELETE FROM sys.sys_audit_log WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .expect("delete");
        tx.commit().await.expect("commit");
        id
    };

    let report = kernel::audit_chain::verify_tenant(&pool, tenant)
        .await
        .expect("verify");
    assert!(!report.valid, "{report:?}");
    assert_eq!(report.reason.as_deref(), Some("prev_mismatch"));
    assert_ne!(report.broken_at, Some(middle));
}

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 及创建测试数据库权限"]
async fn backfill_is_idempotent(pool: PgPool) {
    let tenant = prepare(&pool).await;
    insert_legacy(&pool, tenant).await;
    let first = kernel::audit_chain::backfill_all(&pool)
        .await
        .expect("backfill");
    assert_eq!(first.rewrapped, 1, "{first:?}");
    let second = kernel::audit_chain::backfill_all(&pool)
        .await
        .expect("backfill2");
    assert_eq!(second.rewrapped, 0, "{second:?}");
    let report = kernel::audit_chain::verify_tenant(&pool, tenant)
        .await
        .expect("verify");
    assert!(report.valid, "{report:?}");
    let _ = Utc::now();
}
