//! 账单存取：调用者持有同一个平台事务，先锁主表，再独立读取最新流水。
use crate::error::AppError;
use crate::tenant_bill_ledger::Entry;
use crate::tenant_bill_payments::BillPaymentVo;
use sqlx::PgConnection;
use uuid::Uuid;

/// 串行化同一账单的全部状态和金额写入；不存在时返回 404。
pub(super) async fn lock(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<(String, i64, Uuid, i64), AppError> {
    sqlx::query_as(
        "SELECT status,total_cents,tenant_id,version FROM sys.sys_tenant_bill WHERE id=$1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(conn)
    .await?
    .ok_or(AppError::NotFound)
}

/// 锁获取后再取一次独立的读已提交快照，避免等待期间漏记其他事务的流水。
pub(super) async fn net(conn: &mut PgConnection, id: Uuid) -> Result<i64, AppError> {
    Ok(sqlx::query_scalar("SELECT COALESCE(sum(CASE WHEN kind='refund' THEN -amount_cents ELSE amount_cents END),0)::bigint FROM sys.sys_tenant_bill_payment WHERE bill_id=$1")
        .bind(id).fetch_one(conn).await?)
}

/// 按账单和请求编号读取原流水；空编号沿用旧客户端行为。
pub(super) async fn previous(
    conn: &mut PgConnection,
    id: Uuid,
    key: Uuid,
) -> Result<Option<BillPaymentVo>, AppError> {
    Ok(sqlx::query_as("SELECT id,bill_id,amount_cents,kind,method,reference,note,created_at FROM sys.sys_tenant_bill_payment WHERE bill_id=$1 AND request_id=$2")
        .bind(id).bind(key).fetch_optional(conn).await?)
}

/// 金额已经过业务校验；写入流水及创建人，数据库唯一约束兜底。
pub(super) async fn insert(
    conn: &mut PgConnection,
    id: Uuid,
    tenant: Uuid,
    actor: Uuid,
    entry: &Entry<'_>,
) -> Result<BillPaymentVo, AppError> {
    Ok(sqlx::query_as(
        "INSERT INTO sys.sys_tenant_bill_payment
         (id,bill_id,tenant_id,amount_cents,kind,method,reference,note,created_by,request_id)
         VALUES (gen_random_uuid(),$1,$2,$3,$4,$5,$6,$7,$8,$9)
         RETURNING id,bill_id,amount_cents,kind,method,reference,note,created_at",
    )
    .bind(id)
    .bind(tenant)
    .bind(entry.amount)
    .bind(entry.kind)
    .bind(entry.method)
    .bind(entry.reference)
    .bind(entry.note)
    .bind(actor)
    .bind(entry.request_id)
    .fetch_one(conn)
    .await?)
}

/// 锁内更新状态；必须命中唯一的一行。
pub(super) async fn set_status(
    conn: &mut PgConnection,
    id: Uuid,
    status: &str,
    expected: Option<i64>,
) -> Result<(), AppError> {
    let rows = sqlx::query(include_str!("sql/bill_status.sql"))
        .bind(id)
        .bind(status)
        .bind(expected)
        .execute(&mut *conn)
        .await?
        .rows_affected();
    if rows != 1 {
        return Err(AppError::Conflict("账单已变化，请刷新".into()));
    }
    if matches!(status, "paid" | "void") {
        sqlx::query("UPDATE sys.sys_tenant_bill_collection SET resolution=$2 WHERE bill_id=$1 AND resolution IS NULL AND promised_date IS NOT NULL")
        .bind(id).bind(if status=="paid" {"fulfilled"} else {"closed"}).execute(conn).await?;
    }
    Ok(())
}

/// 在同一只读快照中取数量和目标页，平台账单按唯一 ID 限定范围。
pub(super) async fn payments(
    conn: &mut PgConnection,
    id: Uuid,
    page: crate::response::PageQuery,
) -> Result<crate::response::Page<BillPaymentVo>, AppError> {
    let total: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sys.sys_tenant_bill_payment WHERE bill_id=$1")
            .bind(id)
            .fetch_one(&mut *conn)
            .await?;
    let data=sqlx::query_as("SELECT id,bill_id,amount_cents,kind,method,reference,note,created_at
        FROM sys.sys_tenant_bill_payment WHERE bill_id=$1 ORDER BY created_at DESC,id DESC LIMIT $2 OFFSET $3")
        .bind(id).bind(page.limit()).bind(page.offset()).fetch_all(conn).await?;
    Ok(crate::response::Page {
        data,
        page: crate::response::PageMeta::new(page.page(), page.size(), total as u64),
    })
}
