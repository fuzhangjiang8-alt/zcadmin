//! 实际 PostgreSQL 并发回归：仅运行在 sqlx 自动创建的独立数据库中，使用正式内核迁移。
use super::*;
use sqlx::PgPool;

/// 初始化一张 100 分的已出账账单；延迟流水插入，扩大缺少主行锁时的竞争窗口。
async fn prepare(pool: &PgPool) -> (Uuid, Uuid) {
    crate::db::ensure_schema(pool, "sys").await.unwrap();
    crate::db::run_migrations(pool, "sys", &sqlx::migrate!("./migrations"))
        .await
        .unwrap();
    let (tenant, id) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query("INSERT INTO sys.sys_tenant(id,code,name) VALUES($1,'ledger-fixture','Ledger')")
        .bind(tenant)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO sys.sys_tenant_bill(id,tenant_id,bill_month,currency,total_cents,status) VALUES($1,$2,'2026-01-01','CNY',100,'issued')")
        .bind(id).bind(tenant).execute(pool).await.unwrap();
    sqlx::raw_sql("CREATE FUNCTION sys.delay_entry() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_sleep(0.08); RETURN NEW; END $$;
        CREATE TRIGGER delay_entry BEFORE INSERT ON sys.sys_tenant_bill_payment FOR EACH ROW EXECUTE FUNCTION sys.delay_entry();")
        .execute(pool).await.unwrap();
    (tenant, id)
}

/// 两次调用各用自己的事务，不共享数据库连接。
async fn record(
    pool: &PgPool,
    tenant: Uuid,
    id: Uuid,
    kind: &'static str,
    amount: i64,
    key: Uuid,
) -> Result<(BillPaymentVo, bool), AppError> {
    let tx = TenantTx::begin_tenant(pool, tenant).await?;
    post(
        tx,
        id,
        tenant,
        Entry {
            request_id: Some(key),
            kind,
            amount,
            method: "bank",
            reference: None,
            note: None,
        },
    )
    .await
}

#[sqlx::test(migrations = false)]
#[ignore = "需要可建库的独立 PostgreSQL 测试环境"]
async fn serialize_payments_refunds_and_void(pool: PgPool) {
    let (tenant, id) = prepare(&pool).await;
    for (kind, amount) in [("payment", 80), ("refund", 60)] {
        let (one, two) = tokio::join!(
            record(&pool, tenant, id, kind, amount, Uuid::now_v7()),
            record(&pool, tenant, id, kind, amount, Uuid::now_v7())
        );
        assert_eq!(usize::from(one.is_ok()) + usize::from(two.is_ok()), 1);
        assert!(matches!(
            one.err().or(two.err()),
            Some(AppError::Validation(_))
        ));
    }
    let mut tx = TenantTx::begin_tenant(&pool, tenant).await.unwrap();
    assert_eq!(repo::net(&mut tx, id).await.unwrap(), 20);
    assert!(matches!(
        change(tx, id, "void", None).await,
        Err(AppError::Conflict(_))
    ));
    let rows = crate::tenant_bill_report::reconcile(&mut pool.acquire().await.unwrap(), None)
        .await
        .unwrap();
    assert_eq!(
        (
            rows[0].paid_cents,
            rows[0].refunded_cents,
            rows[0].outstanding_cents
        ),
        (80, 60, 80)
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "需要可建库的独立 PostgreSQL 测试环境"]
async fn retry_after_settlement_is_idempotent(pool: PgPool) {
    let (tenant, id) = prepare(&pool).await;
    let key = Uuid::now_v7();
    let (one, two) = tokio::join!(
        record(&pool, tenant, id, "payment", 100, key),
        record(&pool, tenant, id, "payment", 100, key)
    );
    let ((a, fresh), (b, retry)) = (one.unwrap(), two.unwrap());
    assert_eq!(a.id, b.id);
    assert_ne!(fresh, retry);
    assert!(matches!(
        record(&pool, tenant, id, "refund", 10, key).await,
        Err(AppError::Conflict(_))
    ));
    let mut tx = TenantTx::begin_tenant(&pool, tenant).await.unwrap();
    assert_eq!(repo::net(&mut tx, id).await.unwrap(), 100);
    assert_eq!(repo::lock(&mut tx, id).await.unwrap().0, "paid");
}

/// 旧确认不得覆盖新草稿，财务告警按账单独立保存，终态账单不再催收。
#[sqlx::test(migrations = false)]
#[ignore = "需要可建库的独立 PostgreSQL 测试环境"]
async fn revisions_and_financial_alerts(pool: PgPool) {
    let (tenant, id) = prepare(&pool).await;
    sqlx::query(
        "UPDATE sys.sys_tenant_bill SET status='draft',version=2,total_cents=120 WHERE id=$1",
    )
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();
    let tx = TenantTx::begin_tenant(&pool, tenant).await.unwrap();
    assert!(matches!(
        change(tx, id, "issued", Some(1)).await,
        Err(AppError::Conflict(_))
    ));
    change(
        TenantTx::begin_tenant(&pool, tenant).await.unwrap(),
        id,
        "issued",
        Some(2),
    )
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sys.sys_tenant_bill(id,tenant_id,bill_month,total_cents,status,currency)
        SELECT gen_random_uuid(),$1,month::date,200,status,'CNY' FROM (VALUES
        ('2025-01-01','issued'),('2025-02-01','paid'),('2025-03-01','void')) v(month,status)",
    )
    .bind(tenant)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE sys.sys_tenant_bill SET bill_month='2024-01-01' WHERE id=$1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO sys.sys_tenant_bill_collection(id,tenant_id,bill_id,note,promised_date)
        SELECT gen_random_uuid(),tenant_id,id,'fixture',current_date FROM sys.sys_tenant_bill",
    )
    .execute(&pool)
    .await
    .unwrap();
    use crate::system::{scan_collection_reminders, scan_overdue_bills_internal};
    assert_eq!(scan_overdue_bills_internal(&pool, 0).await.unwrap(), 2);
    assert_eq!(scan_overdue_bills_internal(&pool, 0).await.unwrap(), 0);
    assert_eq!(scan_collection_reminders(&pool, 3).await.unwrap(), 2);
    assert_eq!(scan_collection_reminders(&pool, 3).await.unwrap(), 0);
    let amounts:Vec<i64>=sqlx::query_scalar("SELECT amount_cents FROM sys.sys_audit_alert WHERE count=1 AND currency='CNY' ORDER BY amount_cents")
        .fetch_all(&pool).await.unwrap();
    assert_eq!(amounts, vec![120, 120, 200, 200]);
}
