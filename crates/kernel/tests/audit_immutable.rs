//! 审计日志防篡改真库回归（迁移 0074）：UPDATE 一律拒绝，DELETE/TRUNCATE 仅维护模式放行。
//! 每个 sqlx 用例使用独立数据库；连接角色即表 owner，验证触发器对 owner 同样生效
//! （REVOKE 对 owner 无效，这正是选用触发器的原因）。

use kernel::tenant::TenantTx;
use sqlx::{migrate::Migrator, PgPool};
use uuid::Uuid;

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

/// 迁移 + 一个租户 + 一条审计记录，返回 (租户, 审计 id)。
async fn prepare(pool: &PgPool) -> (Uuid, Uuid) {
    kernel::db::ensure_schema(pool, "sys")
        .await
        .expect("schema");
    kernel::db::run_migrations(pool, "sys", &MIGRATOR)
        .await
        .expect("migrate");
    let tenant = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO sys.sys_tenant (id, code, name) VALUES ($1, 'audit-test', 'audit test')",
    )
    .bind(tenant)
    .execute(pool)
    .await
    .expect("tenant");
    kernel::audit::ensure_partitions(pool, 1)
        .await
        .expect("partitions");
    let id = Uuid::now_v7();
    let mut tx = TenantTx::begin_tenant(pool, tenant).await.expect("tx");
    sqlx::query(
        "INSERT INTO sys.sys_audit_log (id, tenant_id, action, resource_type, result)
         VALUES ($1, $2, 'test.action', 'test', 'success')",
    )
    .bind(id)
    .bind(tenant)
    .execute(&mut *tx)
    .await
    .expect("insert");
    tx.commit().await.expect("commit");
    (tenant, id)
}

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 及创建测试数据库权限"]
async fn update_is_always_rejected(pool: PgPool) {
    let (tenant, id) = prepare(&pool).await;
    let mut tx = TenantTx::begin_tenant(&pool, tenant).await.expect("tx");
    let err = sqlx::query("UPDATE sys.sys_audit_log SET result = 'failed' WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .expect_err("update must fail");
    assert!(err.to_string().contains("不可修改"), "{err}");
}

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 及创建测试数据库权限"]
async fn update_is_rejected_even_in_maintenance_mode(pool: PgPool) {
    let (tenant, id) = prepare(&pool).await;
    let mut tx = TenantTx::begin_tenant(&pool, tenant).await.expect("tx");
    sqlx::query("SELECT set_config('app.audit_maintenance', 'on', true)")
        .execute(&mut *tx)
        .await
        .expect("flag");
    let err = sqlx::query("UPDATE sys.sys_audit_log SET detail = '{}'::jsonb WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .expect_err("maintenance must not allow update");
    assert!(err.to_string().contains("不可修改"), "{err}");
}

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 及创建测试数据库权限"]
async fn delete_and_truncate_require_maintenance_mode(pool: PgPool) {
    let (tenant, id) = prepare(&pool).await;

    let mut tx = TenantTx::begin_tenant(&pool, tenant).await.expect("tx");
    let err = sqlx::query("DELETE FROM sys.sys_audit_log WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .expect_err("delete must fail");
    assert!(err.to_string().contains("不可删除"), "{err}");
    drop(tx);

    let err = sqlx::query("TRUNCATE sys.sys_audit_log")
        .execute(&pool)
        .await
        .expect_err("truncate must fail");
    assert!(err.to_string().contains("不可删除"), "{err}");

    // 记录仍在
    let mut tx = TenantTx::begin_tenant(&pool, tenant).await.expect("tx");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM sys.sys_audit_log WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .expect("count");
    assert_eq!(n, 1);
}

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 及创建测试数据库权限"]
async fn retention_purge_still_works_through_maintenance_path(pool: PgPool) {
    let (_tenant, _id) = prepare(&pool).await;
    // days=0：清理全部；走 audit_maintenance 合法路径，必须成功且不残留维护开关。
    let purged = kernel::audit::purge_older_than(&pool, 0)
        .await
        .expect("purge");
    assert!(purged >= 1, "应清理至少 1 行");
    // 维护开关是事务级：同一连接池中的后续普通删除仍被拒绝
    let err = sqlx::query("DELETE FROM sys.sys_audit_log")
        .execute(&pool)
        .await;
    // 无租户上下文时 RLS 不可见行（或触发器拒绝）都说明开关未泄漏；若报错必须是触发器消息
    if let Err(e) = err {
        assert!(e.to_string().contains("不可删除"), "{e}");
    }
}
