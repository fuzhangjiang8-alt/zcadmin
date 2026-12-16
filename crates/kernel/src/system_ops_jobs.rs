//! 调度水位账本运维行（从 `system_ops` 拆出，控制单文件行数，P1-2）。

use crate::metrics::OpsKvItem;
use crate::tenant::TenantTx;

/// 最近 10 条任务周期水位（job · period → status + finished_at）。
pub(crate) async fn schedule_items(tx: &mut TenantTx) -> Vec<OpsKvItem> {
    let schedule: Vec<(String, String, String, Option<chrono::DateTime<chrono::Utc>>)> =
        sqlx::query_as(
            "SELECT job_key, period_key, status, finished_at FROM sys.sys_job_schedule              ORDER BY COALESCE(finished_at, started_at) DESC LIMIT 10",
        )
        .fetch_all(&mut **tx)
        .await
        .unwrap_or_default();
    schedule
        .into_iter()
        .map(|(job, period, status, finished)| {
            let lvl = if status == "succeeded" {
                "ok"
            } else if status == "failed" {
                "warn"
            } else {
                "info"
            };
            let fin = finished
                .map(|x| x.format("%Y-%m-%d %H:%M:%S").to_string())
                .unwrap_or_default();
            OpsKvItem {
                label: format!("{job} · {period}"),
                value: format!("{status} {fin}"),
                level: lvl.into(),
            }
        })
        .collect()
}
