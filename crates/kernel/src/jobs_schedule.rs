//! 调度账本与月度计费补账（从 `jobs` 拆出，控制单文件 <= 300 行，P1-2）。

use sqlx::PgPool;

const LOCK_TENANT_BILL: i64 = 0x7A63_0005;

async fn try_with_leader_lock<F, Fut>(pool: &PgPool, lock_id: i64, task: F)
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let mut conn = match pool.acquire().await {
        Ok(conn) => conn,
        Err(error) => {
            tracing::warn!(lock_id, %error, "月账单选主获取连接失败");
            return;
        }
    };
    match sqlx::query_scalar::<_, bool>("SELECT pg_try_advisory_lock($1)")
        .bind(lock_id)
        .fetch_one(&mut *conn)
        .await
    {
        Ok(true) => task().await,
        Ok(false) => return,
        Err(error) => {
            tracing::warn!(lock_id, %error, "月账单选主失败");
            conn.close_on_drop();
            return;
        }
    }
    let _ = sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(lock_id)
        .execute(&mut *conn)
        .await;
}

/// 持久化调度账本（`sys_job_schedule`）：记录任务周期水位，重启后可补账/可观测。
pub(crate) async fn record_schedule(
    pool: &sqlx::PgPool,
    job_key: &str,
    period_key: &str,
    status: &str,
    summary: Option<&str>,
    last_error: Option<&str>,
) {
    let _ = sqlx::query(
        "INSERT INTO sys.sys_job_schedule (job_key, period_key, status, started_at, finished_at, summary, last_error) \
         VALUES ($1, $2, $3, now(), CASE WHEN $3 = 'running' THEN NULL ELSE now() END, $4, $5) \
         ON CONFLICT (job_key, period_key) DO UPDATE \
         SET status = EXCLUDED.status, started_at = EXCLUDED.started_at, \
             finished_at = EXCLUDED.finished_at, summary = EXCLUDED.summary, last_error = EXCLUDED.last_error",
    )
    .bind(job_key)
    .bind(period_key)
    .bind(status)
    .bind(summary)
    .bind(last_error)
    .execute(pool)
    .await;
}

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

pub(crate) async fn bill_catchup(pool: &sqlx::PgPool) {
    let prev = prev_month(chrono::Utc::now());
    let done: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sys.sys_job_schedule \
         WHERE job_key = 'tenant_bill_monthly' AND period_key = $1 AND status = 'succeeded')",
    )
    .bind(&prev)
    .fetch_one(pool)
    .await
    .unwrap_or(false);
    if done {
        return;
    }
    let p = pool.clone();
    let prev_c = prev.clone();
    try_with_leader_lock(pool, LOCK_TENANT_BILL, || async move {
        // 抢锁后复查水位，避免双实例同时出账（generate_bills 本身亦幂等）。
        let done2: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM sys.sys_job_schedule \
             WHERE job_key = 'tenant_bill_monthly' AND period_key = $1 AND status = 'succeeded')",
        )
        .bind(&prev_c)
        .fetch_one(&p)
        .await
        .unwrap_or(false);
        if done2 {
            return;
        }
        record_schedule(&p, "tenant_bill_monthly", &prev_c, "running", None, None).await;
        match crate::tenant_usage::generate_bills(&p, &prev_c).await {
            Ok(n) => {
                record_schedule(
                    &p,
                    "tenant_bill_monthly",
                    &prev_c,
                    "succeeded",
                    Some(&format!("bills={n}")),
                    None,
                )
                .await;
                tracing::info!(month = %prev_c, bills = n, "已生成月度账单");
            }
            Err(e) => {
                record_schedule(
                    &p,
                    "tenant_bill_monthly",
                    &prev_c,
                    "failed",
                    None,
                    Some(&e.to_string()),
                )
                .await;
                tracing::warn!(error = %e, month = %prev_c, "生成月度账单失败");
            }
        }
    })
    .await;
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
