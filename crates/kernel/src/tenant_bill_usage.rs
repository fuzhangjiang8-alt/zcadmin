//! 预估、CSV 和实际出账共用计价公式；用量取同一租户快照，金额用 PostgreSQL numeric 计算后向上取分。
use crate::tenant::TenantTx;
use chrono::NaiveDate;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

/// 保留快照来源，禁止将无历史快照时的估算展示为实测。
#[derive(sqlx::FromRow)]
pub(super) struct Quote {
    /// 参与本次计算的日快照行数，实时估算为零。
    pub snapshot_days: i32,
    /// 平均用户数。
    pub users: f64,
    /// 平均存储字节。
    pub storage: f64,
    /// 用户费用（分）。
    pub user_amount: i64,
    /// 存储费用（分）。
    pub storage_amount: i64,
    /// 快照或实时估算。
    pub source: String,
    /// 总金额（分）。
    pub total: i64,
}

/// 仅用于未出账的预估；不改动已有账单，按当前报价计算。
pub(super) async fn preview(
    pool: &PgPool,
    id: Uuid,
    month: NaiveDate,
    user: i32,
    gb: i32,
) -> Result<Quote, crate::error::AppError> {
    let mut tx = TenantTx::begin_tenant(pool, id).await?;
    let result = quote(&mut tx, id, month, user, gb).await?;
    tx.commit().await?;
    Ok(result)
}

/// 批量报价保留当前币种、单价，确保缺失快照回填也使用同一次查询的报价。
#[derive(sqlx::FromRow)]
pub(super) struct Estimate {
    id: Uuid,
    price_user: i32,
    price_gb: i32,
    /// 租户编码。
    pub code: String,
    /// 租户名称。
    pub name: String,
    /// 预估使用的币种。
    pub currency: String,
    /// 当月用量和费用。
    #[sqlx(flatten)]
    pub quote: Quote,
}

/// 平台只读快照批量计算有用量记录的租户。先释放平台连接，再逐一进入缺少快照的租户。
pub(super) async fn estimates(
    pool: &PgPool,
    actor: &crate::auth::CurrentUser,
    month: NaiveDate,
) -> Result<Vec<Estimate>, crate::error::AppError> {
    let mut tx = TenantTx::platform_snapshot(pool, actor).await?;
    let mut rows = sqlx::query_as::<_, Estimate>(include_str!("sql/bill_quote.sql"))
        .bind(None::<Uuid>)
        .bind(month)
        .bind(None::<i32>)
        .bind(None::<i32>)
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;
    crate::tenant_bill_report::check_limit(rows.len())?;
    for row in &mut rows {
        if row.quote.source == "missing" {
            row.quote = preview(pool, row.id, month, row.price_user, row.price_gb).await?;
        }
    }
    Ok(rows)
}

/// 单租户报价；只有缺失整月快照时才计算实时用量，用户和文件使用相同快照。
async fn quote(
    conn: &mut PgConnection,
    id: Uuid,
    month: NaiveDate,
    user: i32,
    gb: i32,
) -> Result<Quote, sqlx::Error> {
    sqlx::query_as(include_str!("sql/bill_quote.sql"))
        .bind(id)
        .bind(month)
        .bind(user)
        .bind(gb)
        .fetch_one(conn)
        .await
}

/// 同租户同月份生成串行化，初次生成后冻结单价和币种；无单价的旧草稿不按今天的单价改写。
pub(super) async fn generate(pool: &PgPool, id: Uuid, month: NaiveDate) -> anyhow::Result<u64> {
    let mut tx = TenantTx::begin_tenant(pool, id).await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("bill:{id}:{month}"))
        .execute(&mut *tx)
        .await?;
    let price: Option<(String, i32, i32)> = sqlx::query_as(
        "SELECT coalesce(b.currency,t.currency),
              coalesce(b.user_price_cents,t.price_per_user_month_cents),coalesce(b.gb_price_cents,t.price_per_gb_month_cents)
        FROM sys.sys_tenant t LEFT JOIN sys.sys_tenant_bill b ON b.tenant_id=t.id AND b.bill_month=$2
        WHERE t.id=$1 AND t.deleted_at IS NULL AND (b.id IS NULL OR (b.status='draft' AND b.user_price_cents IS NOT NULL AND b.gb_price_cents IS NOT NULL))",
    )
    .bind(id)
    .bind(month)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((currency, user, gb)) = price else {
        tx.commit().await?;
        return Ok(0);
    };
    let q = quote(&mut tx, id, month, user, gb).await?;
    let result = sqlx::query(
        r#"
        INSERT INTO sys.sys_tenant_bill AS b
          (id,tenant_id,bill_month,currency,avg_users,avg_storage_bytes,user_amount_cents,storage_amount_cents,total_cents,status,usage_source,user_price_cents,gb_price_cents,snapshot_days)
        VALUES(gen_random_uuid(),$1,$2,$3,$4,$5,$6,$7,$8,'draft',$9,$10,$11,$12)
        ON CONFLICT(tenant_id,bill_month) DO UPDATE SET
          version=b.version+1,snapshot_days=EXCLUDED.snapshot_days,avg_users=EXCLUDED.avg_users,avg_storage_bytes=EXCLUDED.avg_storage_bytes,
          user_amount_cents=EXCLUDED.user_amount_cents,storage_amount_cents=EXCLUDED.storage_amount_cents,
          total_cents=EXCLUDED.total_cents,usage_source=EXCLUDED.usage_source,updated_at=now()
        WHERE b.status='draft' AND b.user_price_cents=EXCLUDED.user_price_cents AND b.gb_price_cents=EXCLUDED.gb_price_cents
          AND b.currency=EXCLUDED.currency AND (EXCLUDED.usage_source='snapshot' OR
               (b.usage_source='live' AND b.bill_month=date_trunc('month',CURRENT_DATE)::date))"#,
    )
    .bind(id)
    .bind(month)
    .bind(currency)
    .bind(q.users)
    .bind(q.storage as i64)
    .bind(q.user_amount)
    .bind(q.storage_amount)
    .bind(q.total)
    .bind(q.source)
    .bind(user)
    .bind(gb)
    .bind(q.snapshot_days)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(result.rows_affected())
}
