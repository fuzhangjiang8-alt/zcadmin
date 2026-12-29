//! 专用 PostgreSQL 测试：双消费者竞争、租约接管、取消与产物回收。
use super::*;

/// 初始化独立数据库，返回测试租户和任务。测试不读写业务数据。
async fn prepare(pool: &PgPool) -> (Uuid, Uuid) {
    crate::db::ensure_schema(pool, "sys").await.unwrap();
    crate::db::run_migrations(pool, "sys", &sqlx::migrate!("./migrations"))
        .await
        .unwrap();
    let (t, id) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query("INSERT INTO sys.sys_tenant(id,code,name) VALUES($1,'export-fixture','Test')")
        .bind(t)
        .execute(pool)
        .await
        .unwrap();
    let mut tx = TenantTx::begin_tenant(pool, t).await.unwrap();
    sqlx::query(
        "INSERT INTO sys.sys_export_task(id,tenant_id,user_id,kind,filters,request_scope)
        VALUES($1,$2,$3,'system.audit','{}','all')",
    )
    .bind(id)
    .bind(t)
    .bind(Uuid::now_v7())
    .execute(&mut *tx)
    .await
    .unwrap();
    enqueue(&mut tx, t).await.unwrap();
    tx.commit().await.unwrap();
    (t, id)
}

/// 仅测试环境模拟进程中断直到数据库时钟超过租约。
async fn expire(pool: &PgPool, tenant: Uuid) {
    let mut tx = TenantTx::begin_tenant(pool, tenant).await.unwrap();
    sqlx::query("UPDATE sys.sys_worker_wakeup SET next_run_at=now()-interval '1 second' WHERE kind='export' AND target_tenant_id=$1")
        .bind(tenant).execute(&mut *tx).await.unwrap();
    sqlx::query(
        "UPDATE sys.sys_export_task SET lease_until=now()-interval '1 second' WHERE tenant_id=$1",
    )
    .bind(tenant)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[sqlx::test(migrations = false)]
#[ignore = "需要可建库的独立 PostgreSQL 测试环境"]
async fn takeover_fences_previous_attempt(pool: PgPool) {
    let (t, id) = prepare(&pool).await;
    let (a, b) = tokio::join!(claim(&pool), claim(&pool));
    let first = a.unwrap().xor(b.unwrap()).unwrap();
    assert_eq!(first.id, id);
    first.heartbeat(&pool).await.unwrap();
    let old_key = first.stage(&pool).await.unwrap();
    expire(&pool, t).await;
    let second = claim(&pool).await.unwrap().unwrap();
    assert_eq!(second.id, id);
    let key = second.stage(&pool).await.unwrap();
    assert_ne!(old_key, key);
    assert!(first
        .finish(&pool, Some((&old_key, "old.xlsx", 1, false)), false)
        .await
        .is_err());
    assert!(first.heartbeat(&pool).await.is_err());
    second
        .finish(&pool, Some((&key, "new.xlsx", 20000, true)), false)
        .await
        .unwrap();
    let mut tx = TenantTx::begin_tenant(&pool, t).await.unwrap();
    let task: (String, i32, bool) =
        sqlx::query_as("SELECT file_key,attempts,truncated FROM sys.sys_export_task WHERE id=$1")
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(task, (key, 2, true));
    let gc: Vec<String> = sqlx::query_scalar(
        "SELECT storage_key FROM sys.sys_storage_gc WHERE reason='export_staged'",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(gc, vec![old_key]);
}

#[sqlx::test(migrations = false)]
#[ignore = "需要可建库的独立 PostgreSQL 测试环境"]
async fn cancellation_prevents_publish(pool: PgPool) {
    let (t, id) = prepare(&pool).await;
    let job = claim(&pool).await.unwrap().unwrap();
    let key = job.stage(&pool).await.unwrap();
    let mut tx = TenantTx::begin_tenant(&pool, t).await.unwrap();
    cancel(&mut tx, t, job.user_id, id).await.unwrap();
    sqlx::query("DELETE FROM sys.sys_export_task WHERE id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(job
        .finish(&pool, Some((&key, "test.xlsx", 1, false)), false)
        .await
        .is_err());
    assert!(claim(&pool).await.unwrap().is_none());
    let gc: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sys.sys_storage_gc WHERE storage_key=$1")
            .bind(key)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(gc, 1);
}
