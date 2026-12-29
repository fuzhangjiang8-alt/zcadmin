//! 账务告警按业务记录独立写入，调用方持有账单行锁并在同一租户事务更新提醒时间。
use sqlx::PgConnection;
use uuid::Uuid;

/// 一条提醒的业务来源与金额，币种从已锁定的账单读取。
pub(super) struct Reminder<'a> {
    /// 来源账单。
    pub bill: Uuid,
    /// 承诺记录，仅用于催收。
    pub collection: Option<Uuid>,
    /// 已有审计订阅的动作名称。
    pub action: &'a str,
    /// 未收或承诺金额（分）。
    pub amount: i64,
    /// 逾期天数或提醒窗口。
    pub days: i32,
}

/// 写入单次告警。保留通用告警唯一键，极少数时钟碰撞重取时间，失败时回滚本次扫描。
pub(super) async fn record(
    conn: &mut PgConnection,
    tenant: Uuid,
    r: Reminder<'_>,
) -> anyhow::Result<()> {
    for _ in 0..3 {
        let saved = sqlx::query(include_str!("sql/bill_alert.sql"))
            .bind(Uuid::now_v7())
            .bind(tenant)
            .bind(r.action)
            .bind(r.days)
            .bind(r.collection)
            .bind(r.amount)
            .bind(r.bill)
            .execute(&mut *conn)
            .await?;
        if saved.rows_affected() == 1 {
            return Ok(());
        }
    }
    anyhow::bail!("账单告警写入冲突")
}

/// 按账单顺序锁定候选主行，随后读取最新承诺及净额。过期承诺最多补提醒一次。
pub(super) async fn collect(
    conn: &mut PgConnection,
    tenant: Uuid,
    days: i32,
) -> anyhow::Result<u64> {
    let bills: Vec<(Uuid, i64)> = sqlx::query_as(include_str!("sql/bill_due.sql"))
        .bind(tenant)
        .bind(days)
        .fetch_all(&mut *conn)
        .await?;
    let mut scanned = 0;
    for (bill, total) in bills {
        let paid = crate::tenant_bill_repository::net(conn, bill).await?;
        if paid >= total {
            continue;
        }
        let due: Option<(Uuid, Option<i64>)> = sqlx::query_as(include_str!("sql/bill_promise.sql"))
            .bind(tenant)
            .bind(bill)
            .bind(days)
            .fetch_optional(&mut *conn)
            .await?;
        if let Some((id, promise)) = due {
            record(
                conn,
                tenant,
                Reminder {
                    bill,
                    collection: Some(id),
                    action: "system.tenant.bill.collection_due",
                    amount: promise.unwrap_or(total - paid).min(total - paid),
                    days,
                },
            )
            .await?;
            sqlx::query("UPDATE sys.sys_tenant_bill_collection SET reminded_at=now() WHERE id=$1 AND tenant_id=$2")
                .bind(id).bind(tenant).execute(&mut *conn).await?;
            scanned += 1;
        }
    }
    Ok(scanned)
}
