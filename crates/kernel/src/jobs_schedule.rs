//! 调度账本与月度计费补账（从 `jobs` 拆出，控制单文件 <= 300 行，P1-2）。

use sqlx::PgPool;

const LOCK_TENANT_BILL: i64 = 0x7A63_0005;

/// 持久化调度账本（`sys_job_schedule`）：记录任务周期水位，重启后可补账/可观测。
async fn record_schedule(
    pool: &sqlx::PgPool,
    job_key: &str,
    period_key: &str,
    status: &str,
    summary: Option<&str>,
    last_error: Option<&str>,
) {
    if let Err(error) = sqlx::query(
        "INSERT INTO sys.sys_job_schedule AS ledger (job_key, period_key, status, started_at, finished_at, summary, last_error) \
         VALUES ($1, $2, $3, now(), CASE WHEN $3 = 'running' THEN NULL ELSE now() END, $4, $5) \
         ON CONFLICT (job_key, period_key) DO UPDATE \
         SET status = EXCLUDED.status, started_at = CASE WHEN EXCLUDED.status='running' THEN EXCLUDED.started_at ELSE ledger.started_at END, \
             finished_at = EXCLUDED.finished_at, summary = EXCLUDED.summary, last_error = EXCLUDED.last_error",
    )
    .bind(job_key)
    .bind(period_key)
    .bind(status)
    .bind(summary)
    .bind(last_error)
    .execute(pool)
    .await {
        tracing::error!(job_key,period_key,status,%error,"调度水位写入失败");
        metrics::counter!("job_schedule_write_errors_total").increment(1);
    }
}

/// 把开始与结束固定到同一周期；失败原因只记内部日志，不把错误链写入运维展示字段。
pub(crate) async fn tracked<F>(pool: &PgPool, key: &'static str, period: String, work: F)
where
    F: std::future::Future<Output = anyhow::Result<String>>,
{
    record_schedule(pool, key, &period, "running", None, None).await;
    match work.await {
        Ok(summary) => record_schedule(pool, key, &period, "succeeded", Some(&summary), None).await,
        Err(error) => {
            tracing::warn!(key,period,%error,"后台周期任务失败");
            record_schedule(
                pool,
                key,
                &period,
                "failed",
                None,
                Some("执行失败，请按任务与周期查阅服务日志"),
            )
            .await;
        }
    }
}

/// 任务启动时的 UTC 账本日期。
pub(crate) fn today() -> String {
    chrono::Utc::now().format("%Y-%m-%d").to_string()
}

/// 上一完整自然月 YYYY-MM。
fn prev_month(now: chrono::DateTime<chrono::Utc>) -> String {
    use chrono::Datelike;
    let first = chrono::NaiveDate::from_ymd_opt(now.year(), now.month(), 1)
        .unwrap_or_else(|| now.date_naive());
    (first - chrono::Duration::days(1))
        .format("%Y-%m")
        .to_string()
}

/// 从最早已登记周期查找空洞。首次部署只处理上月，每轮最多补三个月，失败不越过该月。
pub(crate) async fn bill_catchup(pool: &PgPool) {
    let month = prev_month(chrono::Utc::now());
    crate::jobs::try_with_leader_lock(pool, LOCK_TENANT_BILL, || async {
        if let Err(error) = catch_up(pool, &month).await {
            tracing::warn!(%error,"自动补账中止，下次从缺失周期继续");
        }
    })
    .await;
}

/// 仅补有历史水位支持的完整自然月，避免首次启动追溯任意月份。
async fn catch_up(pool: &PgPool, month: &str) -> anyhow::Result<()> {
    let due: Vec<String> = sqlx::query_scalar(include_str!("sql/bill_months.sql"))
        .bind(month)
        .fetch_all(pool)
        .await?;
    for period in due {
        tracked(pool, "tenant_bill_monthly", period.clone(), async {
            let n = crate::tenant_usage::generate_bills(pool, &period).await?;
            Ok(format!("bills={n}"))
        })
        .await;
        let ok:bool=sqlx::query_scalar("SELECT status='succeeded' FROM sys.sys_job_schedule WHERE job_key='tenant_bill_monthly' AND period_key=$1")
            .bind(period).fetch_one(pool).await?;
        anyhow::ensure!(ok, "月度补账未成功");
    }
    Ok(())
}

/// 睡眠等待，停机时提前返回 `true`（先查标志再等待，覆盖通知竞态）。
pub(crate) async fn sleep_or_shutdown(
    state: &crate::state::AppState,
    dur: std::time::Duration,
) -> bool {
    if state.is_shutting_down() {
        return true;
    }
    tokio::select! {
        _ = tokio::time::sleep(dur) => state.is_shutting_down(),
        _ = state.shutdown_notify.notified() => true,
    }
}

/// 按任务名哈希出 5..120 秒启动抖动（错峰，避免启停瞬间全量冲峰）。
pub(crate) fn jitter_secs(job: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in job.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    5 + (h % 115)
}
