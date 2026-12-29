//! 平台回填任务。复用周期选主锁，进程中断后下一任从未提交月继续，不持有跨月事务。
use crate::error::AppError;
use chrono::{DateTime, NaiveDate, Utc};
use sqlx::PgPool;
use uuid::Uuid;

/// 平台管理员可见的月度任务进度。
#[derive(sqlx::FromRow, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Backfill {
    /// 任务标识。
    pub id: Uuid,
    /// 起始账期。
    pub start_month: NaiveDate,
    /// 结束账期。
    pub end_month: NaiveDate,
    /// 下一待处理月份。
    pub next_month: NaiveDate,
    /// 当前状态。
    pub status: String,
    /// 已确认写入数。
    pub generated: i64,
    /// 当前月尝试次数。
    pub attempts: i32,
    /// 最近调度时间。
    pub updated_at: DateTime<Utc>,
    /// 取消或重新领取均变更版本。
    pub version: i64,
}

/// 平台调度元数据，活动项优先显示。
pub(super) async fn history(pool: &PgPool) -> Result<Vec<Backfill>, AppError> {
    Ok(sqlx::query_as("SELECT * FROM sys.sys_bill_backfill ORDER BY (status IN ('pending','running')) DESC,updated_at DESC,id LIMIT 20")
        .fetch_all(pool).await?)
}

/// 数据库唯一索引保证并发申请互斥。
pub(super) async fn submit(
    pool: &PgPool,
    actor: Uuid,
    start: NaiveDate,
    end: NaiveDate,
) -> Result<Backfill, AppError> {
    sqlx::query_as(
        "INSERT INTO sys.sys_bill_backfill(id,created_by,start_month,end_month,next_month)
        VALUES($1,$2,$3,$4,$3) ON CONFLICT DO NOTHING RETURNING *",
    )
    .bind(Uuid::now_v7())
    .bind(actor)
    .bind(start)
    .bind(end)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::Conflict("已有回填任务正在执行".into()))
}

/// 修改调度状态并废止旧执行者的回写资格，重试保留已完成的月份。
pub(super) async fn control(pool: &PgPool, id: Uuid, retry: bool) -> Result<Backfill, AppError> {
    let row=sqlx::query_as("UPDATE sys.sys_bill_backfill SET status=CASE WHEN $2 THEN 'pending' ELSE 'cancelled' END,
        version=version+1,updated_at=now(),attempts=0 WHERE id=$1 AND
        (($2 AND status IN ('failed','cancelled')) OR (NOT $2 AND status IN ('pending','running'))) RETURNING *")
        .bind(id).bind(retry).fetch_optional(pool).await;
    match row {
        Ok(Some(job)) => Ok(job),
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
            Err(AppError::Conflict("已有活动任务".into()))
        }
        Err(error) => Err(error.into()),
        Ok(None) => Err(AppError::Conflict("任务已变化，请刷新".into())),
    }
}

/// 仅由全局选主后的后台任务调用。每轮最多一个月，三次中断或失败转为人工恢复。
pub(super) async fn advance(pool: &PgPool) -> anyhow::Result<()> {
    let job: Option<Backfill> = sqlx::query_as(include_str!("sql/bill_claim.sql"))
        .fetch_optional(pool)
        .await?;
    let Some(job) = job else {
        return Ok(());
    };
    if job.status == "failed" {
        return Ok(());
    }
    let month = job.next_month.format("%Y-%m").to_string();
    let result = crate::tenant_usage::generate_bills(pool, &month).await;
    let count = match result {
        Ok(n) => Some(i64::try_from(n)?),
        Err(error) => {
            tracing::error!(task=%job.id,%month,%error,"回填失败");
            None
        }
    };
    sqlx::query(include_str!("sql/bill_finish.sql"))
        .bind(job.id)
        .bind(job.version)
        .bind(count)
        .execute(pool)
        .await?;
    Ok(())
}
