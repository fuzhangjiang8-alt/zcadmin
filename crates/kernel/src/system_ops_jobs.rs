//! 调度水位账本运维行（从 `system_ops` 拆出，控制单文件行数，P1-2）。

use crate::metrics::OpsKvItem;
use crate::tenant::TenantTx;

/// 任务周期水位展示名：内部 `job_key` 为英文机器码，页面展示统一用中文。
fn job_label(job: &str) -> &str {
    match job {
        "audit_partition" => "审计日志分区",
        "secret_rewrap" => "密钥轮换重加密",
        "tenant_purge" => "租户数据清理",
        "tenant_usage" => "租户用量采集",
        "tenant_bill_monthly" => "租户月账单生成",
        "tenant_overdue" => "逾期账单扫描",
        "collection_remind" => "催收提醒扫描",
        _ => job,
    }
}

/// 调度状态展示名：未知状态回退原值，避免丢失新增状态。
fn status_label(status: &str) -> &str {
    match status {
        "succeeded" => "成功",
        "failed" => "失败",
        "running" => "执行中",
        "pending" => "等待中",
        "skipped" => "已跳过",
        _ => status,
    }
}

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
                label: format!("{} · {period}", job_label(&job)),
                value: format!("{} {fin}", status_label(&status)),
                level: lvl.into(),
            }
        })
        .collect()
}
