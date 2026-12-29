//! 有界导出消费者。认领、读取、保存、发布分开，内置工作簿构建不占数据库连接。
use crate::auth_identity::{load_data_scope, load_permissions, scope_matches};
use crate::exports::{export_audit, export_users, find_export, ExportContext};
use crate::exports_queue::{claim, Job};
use crate::state::AppState;
use crate::tenant::TenantTx;
use chrono::{DateTime, Utc};
use std::time::Duration;
use uuid::Uuid;

pub use crate::exports_maintenance::{cleanup_expired_files, recover_stale, startup_maintenance};

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Filters {
    resource_type: Option<String>,
    ip: Option<String>,
    user_agent: Option<String>,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
}

/// 提交和执行均按本实例已启用的注册项解析权限，未知类型拒绝执行。
pub(crate) fn required_permission(state: &AppState, kind: &str) -> Option<&'static str> {
    match kind {
        "system.audit" => Some(crate::perms::AUDIT_LIST),
        "system.users" => Some(crate::perms::USER_LIST),
        other => find_export(other)
            .filter(|_| crate::plugin::registration_enabled(other, &state.config.plugins.disabled))
            .map(|r| r.permission),
    }
}

/// 注册本实例两个消费者；跨实例并发由数据库租约统一限制，停机后不再领新任务。
pub(crate) fn spawn(state: &AppState) {
    for _ in 0..2 {
        let worker = state.clone();
        state.register_job(tokio::spawn(async move {
            while !worker.is_shutting_down() {
                match claim(&worker.db).await {
                    Ok(Some(job)) => {
                        process(&worker, job).await;
                        continue;
                    }
                    Ok(None) => {}
                    Err(error) => tracing::warn!(%error,"导出认领失败，稍后重试"),
                }
                tokio::select! {
                    _ = worker.export_wakeup.notified() => {},
                    _ = worker.shutdown_notify.notified() => break,
                    _ = tokio::time::sleep(Duration::from_secs(2)) => {},
                }
            }
        }));
    }
}

/// 生成期间持续续租；续租失败时不再尝试发布，由新执行者接管或延迟 GC 收尾。
async fn process(state: &AppState, job: Job) {
    let run = execute(state, &job);
    tokio::pin!(run);
    let result = loop {
        tokio::select! {
            result = &mut run => break result,
            _ = tokio::time::sleep(Duration::from_secs(25)) => {
                if let Err(error) = job.heartbeat(&state.db).await {
                    tracing::warn!(task = %job.id, %error, "导出续租失败，停止本次执行");
                    return;
                }
            }
        }
    };
    // 发布短事务与心跳互斥。提交结果不确定时不能删文件或将可能已成功的任务改为失败。
    let file = match &result {
        Ok((key, name, rows, truncated)) => Some((key.as_str(), name.as_str(), *rows, *truncated)),
        Err(error) => {
            tracing::error!(task = %job.id, %error, "执行导出失败");
            None
        }
    };
    // 仅映射已知的行数上限标识，禁止将插件错误链返回用户。
    let overflow = matches!(result.as_ref().err().and_then(|e|e.downcast_ref::<crate::error::AppError>()),
        Some(crate::error::AppError::Validation(code)) if code=="export.row_limit");
    if let Err(error) = job.finish(&state.db, file, overflow).await {
        tracing::warn!(task = %job.id, %error, "导出已失去租约或提交未确认");
    }
}

/// 使用当前账户权限和请求时的权限上限，部门或数据范围变化要求重新提交。
async fn authorize(tx: &mut TenantTx, job: &Job, required: &str) -> anyhow::Result<bool> {
    let (admin, dept): (bool, Option<Uuid>) = sqlx::query_as(
        "SELECT u.is_super,u.dept_id FROM sys.sys_user u
        JOIN sys.sys_tenant t ON t.id=u.tenant_id WHERE u.id=$1 AND t.id=$2 AND u.status='active'
        AND t.status='active' AND u.deleted_at IS NULL AND t.deleted_at IS NULL",
    )
    .bind(job.user_id)
    .bind(job.tenant_id)
    .fetch_one(&mut **tx)
    .await?;
    let scope = if admin {
        "all".to_owned()
    } else {
        load_data_scope(tx, job.user_id).await?
    };
    anyhow::ensure!(
        dept == job.request_dept_id && scope == job.request_scope,
        "导出范围已变化"
    );
    if admin {
        return Ok(job.request_sensitive);
    }
    let permissions = load_permissions(tx, job.user_id).await?;
    let has = |code: &str| permissions.iter().any(|p| scope_matches(p, code));
    anyhow::ensure!(has(required), "导出权限已变化");
    Ok(job.request_sensitive && has(crate::perms::USER_VIEW_SENSITIVE))
}

/// 校验与查询共用租户只读快照；不同执行者的产物永不覆盖。
async fn execute(state: &AppState, job: &Job) -> anyhow::Result<(String, String, i64, bool)> {
    let required =
        required_permission(state, &job.kind).ok_or_else(|| anyhow::anyhow!("导出类型不可用"))?;
    let mut tx = TenantTx::export_snapshot(&state.db, job.tenant_id).await?;
    sqlx::query("SELECT set_config('app.user_id',$1,true)")
        .bind(job.user_id.to_string())
        .execute(&mut *tx)
        .await?;
    let sensitive = authorize(&mut tx, job, required).await?;
    let ctx = ExportContext {
        tenant_id: job.tenant_id,
        user_id: job.user_id,
        data_scope: job.request_scope.clone(),
        dept_id: job.request_dept_id,
    };
    let (bytes, name, rows, truncated) = match job.kind.as_str() {
        "system.audit" => {
            let f: Filters = serde_json::from_value(job.filters.clone())?;
            export_audit(
                tx,
                job.keyword.as_deref(),
                f.resource_type.as_deref(),
                f.ip.as_deref(),
                f.user_agent.as_deref(),
                f.from,
                f.to,
            )
            .await?
        }
        "system.users" => export_users(tx, &ctx, sensitive, job.keyword.as_deref()).await?,
        other => {
            let reg = find_export(other).ok_or_else(|| anyhow::anyhow!("未注册的导出"))?;
            let file = (reg.run)(&mut tx, &ctx).await?;
            tx.commit().await?;
            (file.bytes, file.file_name, file.rows, false)
        }
    };
    let key = job.stage(&state.db).await?;
    state.storage.save(&key, &bytes).await?;
    Ok((key, name, i64::try_from(rows)?, truncated))
}
