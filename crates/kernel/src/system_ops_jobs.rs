//! 按身份采集任务探针，不能放进全进程共享的数据库/文件探针缓存。仅平台可查全局调度与 GC。
use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::metrics::{JobRunVo, OpsKvItem, ProbeItemVo};
use crate::state::AppState;
use crate::tenant::TenantTx;
use std::time::{Duration, Instant};

// 与 jobs_daily 和 jobs 中写入调度水位的任务一一对应，不将“未启动”当作成功。
const EXPECTED: &[&str] = &[
    "audit_partition",
    "secret_rewrap",
    "tenant_purge",
    "tenant_usage",
    "tenant_bill_monthly",
    "tenant_overdue",
    "collection_remind",
    "storage_gc",
    "audit_alert",
    "export_cleanup",
];

#[derive(Default)]
struct Health {
    stale_export: bool,
    dead_delivery: bool,
    gc_expired: bool,
    gc_backlog: bool,
    platform: bool,
    runs: Vec<JobRunVo>,
}

impl Health {
    /// 原因码供前端本地化；确定的故障优先于未采集齐的状态。
    fn verdict(&self) -> (&'static str, &'static str) {
        if self.gc_expired {
            return ("unhealthy", "gcExhausted");
        }
        if self.runs.iter().any(|r| r.status == "failed") {
            return ("unhealthy", "jobFailed");
        }
        if self.runs.iter().any(|r| r.stale) {
            return ("degraded", "jobLate");
        }
        if self.stale_export {
            return ("degraded", "exportLate");
        }
        if self.dead_delivery {
            return ("degraded", "deliveryDead");
        }
        if self.gc_backlog {
            return ("degraded", "gcLate");
        }
        if self.platform && self.runs.len() != EXPECTED.len() {
            return ("unknown", "jobMissing");
        }
        if self.platform {
            ("healthy", "jobReady")
        } else {
            ("healthy", "tenantReady")
        }
    }
}

/// 每种任务只看最新周期。日任务给两小时宽限；月任务按 UTC 上一完整月判断。
async fn latest(tx: &mut TenantTx) -> Result<Vec<JobRunVo>, AppError> {
    Ok(sqlx::query_as(r#"
        SELECT s.job_key,s.period_key,s.status,s.started_at,s.finished_at,
          GREATEST(0,extract(epoch FROM (coalesce(s.finished_at,now())-s.started_at))*1000)::bigint AS elapsed_ms,
          CASE WHEN s.job_key='storage_gc' THEN s.started_at < now()-interval '5 minutes'
               WHEN s.job_key='audit_alert' THEN s.started_at < now()-interval '15 minutes'
               WHEN s.job_key='export_cleanup' THEN s.started_at < now()-interval '45 minutes'
               WHEN s.status='running' THEN s.started_at < now()-interval '2 hours'
               WHEN s.job_key='tenant_bill_monthly' THEN s.period_key < to_char((now() AT TIME ZONE 'UTC')-interval '1 month','YYYY-MM')
               ELSE s.started_at < now()-interval '26 hours' END AS stale
        FROM unnest($1::text[]) AS expected(key)
        CROSS JOIN LATERAL (SELECT job_key,period_key,status,started_at,finished_at FROM sys.sys_job_schedule
            WHERE job_key=expected.key ORDER BY period_key DESC LIMIT 1) s
        ORDER BY s.job_key"#).bind(EXPECTED).fetch_all(&mut **tx).await?)
}

/// 始终显式限定本租户；全局仅取积压标志和调度元数据，不暴露失败对象或其他租户数量。
async fn inspect(tx: &mut TenantTx, user: &CurrentUser) -> Result<Health, AppError> {
    let (stale_export, dead_delivery) = sqlx::query_as("SELECT
        EXISTS(SELECT 1 FROM sys.sys_export_task WHERE tenant_id=$1 AND status IN ('pending','running')
            AND (lease_until < now() OR (lease_until IS NULL AND coalesce(started_at,created_at)<now()-interval '15 minutes'))),
        EXISTS(SELECT 1 FROM sys.sys_audit_alert_delivery WHERE tenant_id=$1 AND status='dead')")
        .bind(user.tenant_id).fetch_one(&mut **tx).await?;
    let mut health = Health {
        stale_export,
        dead_delivery,
        platform: user.is_super_admin(),
        ..Health::default()
    };
    if health.platform {
        health.runs = latest(tx).await?;
        (health.gc_expired, health.gc_backlog) = sqlx::query_as("SELECT
            EXISTS(SELECT 1 FROM sys.sys_storage_gc WHERE attempts>=10),
            EXISTS(SELECT 1 FROM sys.sys_storage_gc WHERE attempts<10 AND next_attempt_at<now()-interval '5 minutes')")
            .fetch_one(&mut **tx).await?;
    }
    Ok(health)
}

/// 总览只做有界探测，数据库不可用、超时或无水位不能返回正常。
pub(crate) async fn probe(state: &AppState, user: &CurrentUser) -> ProbeItemVo {
    let start = Instant::now();
    let result = tokio::time::timeout(Duration::from_millis(750), async {
        let mut tx = TenantTx::begin(&state.db, user.tenant_id, user.user_id).await?;
        let health = inspect(&mut tx, user).await?;
        tx.commit().await?;
        Ok::<_, AppError>(health.verdict())
    })
    .await;
    let (status, reason) = match result {
        Ok(Ok(value)) => value,
        Ok(Err(error)) => {
            tracing::warn!(%error,"任务探针查询失败");
            ("unknown", "probeFailed")
        }
        Err(_) => {
            metrics::counter!("job_probe_timeout_total").increment(1);
            ("unknown", "probeFailed")
        }
    };
    let ms = (start.elapsed().as_secs_f64() * 100000.0).round() / 100.0;
    ProbeItemVo::new("jobs", "Background Jobs", status, ms, reason.into())
}

/// 详情和总览共用判定规则。查询失败明确返回应用错误，禁止将空列表伪装成正常。
pub(crate) async fn details(
    tx: &mut TenantTx,
    user: &CurrentUser,
) -> Result<(&'static str, Vec<JobRunVo>, Vec<OpsKvItem>), AppError> {
    let health = inspect(tx, user).await?;
    let (status, _) = health.verdict();
    let (pending, ok, failed, alerts, dead, sessions): (i64, i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT
        count(*) FILTER(WHERE status IN ('pending','running')),count(*) FILTER(WHERE status='success'),count(*) FILTER(WHERE status='failed'),
        (SELECT count(*) FROM sys.sys_audit_alert WHERE tenant_id=$1 AND acknowledged_at IS NULL),
        (SELECT count(*) FROM sys.sys_audit_alert_delivery WHERE tenant_id=$1 AND status='dead'),
        (SELECT count(*) FROM sys.sys_session WHERE tenant_id=$1 AND expires_at>now())
        FROM sys.sys_export_task WHERE tenant_id=$1",
    )
    .bind(user.tenant_id)
    .fetch_one(&mut **tx)
    .await?;
    let mut items = vec![
        item("在线会话数", sessions.to_string(), false),
        item(
            "导出任务（进行中 / 成功 / 失败）",
            format!("{pending} / {ok} / {failed}"),
            health.stale_export,
        ),
        item("未确认审计告警", alerts.to_string(), alerts > 0),
        item("死信投递数", dead.to_string(), dead > 0),
    ];
    if health.platform {
        items.push(item(
            "已采集周期任务",
            format!("{} / {}", health.runs.len(), EXPECTED.len()),
            health.runs.len() != EXPECTED.len(),
        ));
        items.push(item(
            "存储回收",
            if health.gc_expired {
                "重试耗尽"
            } else if health.gc_backlog {
                "积压"
            } else {
                "正常"
            }
            .into(),
            health.gc_expired || health.gc_backlog,
        ));
    }
    Ok((status, health.runs, items))
}

/// 构建任务详情展示项，历史失败数量不代表当前队列故障。
fn item(label: &str, value: String, warning: bool) -> OpsKvItem {
    OpsKvItem {
        label: label.into(),
        value,
        level: if warning { "warn" } else { "ok" }.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_stale_and_failed_must_not_appear_healthy() {
        let mut h = Health::default();
        assert_eq!(h.verdict(), ("healthy", "tenantReady"));
        h.platform = true;
        assert_eq!(h.verdict().0, "unknown");
        h.dead_delivery = true;
        assert_eq!(h.verdict().0, "degraded");
        h.stale_export = true;
        assert_eq!(h.verdict().1, "exportLate");
        h.runs.push(JobRunVo {
            job_key: "tenant_usage".into(),
            period_key: "2026-01-01".into(),
            status: "running".into(),
            started_at: chrono::Utc::now(),
            finished_at: None,
            elapsed_ms: 0,
            stale: true,
        });
        assert_eq!(h.verdict().1, "jobLate");
        h.runs[0].status = "failed".into();
        assert_eq!(h.verdict().0, "unhealthy");
        h.gc_expired = true;
        assert_eq!(h.verdict().1, "gcExhausted");
    }
}
