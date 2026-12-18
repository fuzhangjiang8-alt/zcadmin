//! 专用 PostgreSQL 隔离库：使用正式 0087 函数，验证旧数据回填和并发最后一笔结算。
use kernel::tenant::TenantTx;
use sqlx::PgPool;
use uuid::Uuid;

/// 第一个事务完成旧任务，第二个事务同时创建新任务；无后续业务写入也必须保留提示。
#[sqlx::test(migrations = false)]
#[ignore = "需要可建库的测试 DATABASE_URL"]
async fn concurrent_wakeup(pool: PgPool) -> anyhow::Result<()> {
    let tenant = Uuid::now_v7();
    sqlx::raw_sql("CREATE SCHEMA sys;
        CREATE TABLE sys.sys_tenant(id uuid PRIMARY KEY);
        CREATE TABLE sys.sys_outbox_event(tenant_id uuid, status text, next_attempt_at timestamptz, deleted_at timestamptz);
        CREATE TABLE sys.sys_notification(LIKE sys.sys_outbox_event);
        CREATE TABLE sys.sys_worker_wakeup(kind text,target_tenant_id uuid,next_run_at timestamptz,updated_at timestamptz,PRIMARY KEY(kind,target_tenant_id));").execute(&pool).await?;
    sqlx::query("INSERT INTO sys.sys_tenant VALUES($1)")
        .bind(tenant)
        .execute(&pool)
        .await?;
    sqlx::query(
        "INSERT INTO sys.sys_outbox_event VALUES($1,'pending',now() + interval '1 hour',NULL)",
    )
    .bind(tenant)
    .execute(&pool)
    .await?;
    sqlx::raw_sql(include_str!("../migrations/0087_worker_wakeup_serial.sql"))
        .execute(&pool)
        .await?;
    sqlx::raw_sql("CREATE TRIGGER wakeup AFTER INSERT OR UPDATE ON sys.sys_outbox_event FOR EACH ROW EXECUTE FUNCTION sys.fn_touch_worker_wakeup('outbox')").execute(&pool).await?;
    let due = "SELECT next_run_at <= now() FROM sys.sys_worker_wakeup WHERE kind='outbox' AND target_tenant_id=$1";
    assert!(
        !sqlx::query_scalar::<_, bool>(due)
            .bind(tenant)
            .fetch_one(&pool)
            .await?
    );
    let mut first = TenantTx::begin_tenant(&pool, tenant).await?;
    let mut second = TenantTx::begin_tenant(&pool, tenant).await?;
    sqlx::query("UPDATE sys.sys_outbox_event SET status='published'")
        .execute(&mut *first)
        .await?;
    let create = async {
        sqlx::query("INSERT INTO sys.sys_outbox_event VALUES($1,'pending',NULL,NULL)")
            .bind(tenant)
            .execute(&mut *second)
            .await?;
        second.commit().await
    };
    let finish = async {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        first.commit().await
    };
    tokio::try_join!(finish, create)?;
    assert!(
        sqlx::query_scalar::<_, bool>(due)
            .bind(tenant)
            .fetch_one(&pool)
            .await?
    );
    Ok(())
}
