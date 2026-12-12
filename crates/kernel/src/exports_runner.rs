//! 导出任务的后台执行：运行、失败标记与陈旧任务回收。
//!
//! 边界：导出任务 HTTP 接口在 `exports`；本模块只做后台执行。
//! 关键约束：逐租户设置 RLS 上下文；失败任务写 failed 并记录原因。

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::exports::{export_audit, export_users, find_export, ExportContext};
use crate::state::AppState;
use crate::tenant::TenantTx;

/// 后台导出任务的参数（避免函数参数过多）。
pub(crate) struct ExportJob {
    pub(crate) task_id: Uuid,
    pub(crate) tenant_id: Uuid,
    pub(crate) user_id: Uuid,
    pub(crate) kind: String,
    pub(crate) keyword: Option<String>,
    pub(crate) resource_type: Option<String>,
    pub(crate) ip: Option<String>,
    pub(crate) user_agent: Option<String>,
    pub(crate) from: Option<DateTime<Utc>>,
    pub(crate) to: Option<DateTime<Utc>>,
    pub(crate) data_scope: String,
    pub(crate) dept_id: Option<Uuid>,
}

/// 后台执行导出。
///
/// 单独认领 pending 任务，查询生成后释放连接再落盘。
/// 发布时仅允许 running 进入 success，避免恢复任务或删除与旧执行结果冲突。
pub(crate) async fn run_export(state: &AppState, job: ExportJob) -> anyhow::Result<()> {
    let ExportJob {
        task_id,
        tenant_id,
        user_id,
        kind,
        keyword,
        resource_type,
        ip,
        user_agent,
        from,
        to,
        data_scope,
        dept_id,
    } = job;
    let ctx = ExportContext {
        user_id,
        tenant_id,
        data_scope,
        dept_id,
    };

    let mut tx = TenantTx::begin(&state.db, tenant_id, user_id).await?;

    let claimed = sqlx::query(
        "UPDATE sys.sys_export_task SET status = 'running', started_at = now()
         WHERE id = $1 AND user_id = $2 AND status = 'pending'",
    )
    .bind(task_id)
    .bind(user_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    if claimed == 0 {
        return Ok(());
    }

    let mut tx = TenantTx::begin(&state.db, tenant_id, user_id).await?;
    let (bytes, file_name, rows) = if let Some(reg) = find_export(&kind) {
        let file = (reg.run)(&mut tx, &ctx).await?;
        (file.bytes, file.file_name, file.rows)
    } else {
        match kind.as_str() {
            "system.audit" => {
                export_audit(
                    &mut tx,
                    keyword.as_deref(),
                    resource_type.as_deref(),
                    ip.as_deref(),
                    user_agent.as_deref(),
                    from,
                    to,
                )
                .await?
            }
            "system.users" => export_users(&mut tx, &ctx).await?,
            other => anyhow::bail!("未知导出类型: {other}"),
        }
    };

    // 先释放连接：落盘是外部 IO，占着事务等磁盘会把连接池拖死。
    tx.commit().await?;

    let key = format!("{tenant_id}/exports/{task_id}.xlsx");
    state.storage.save(&key, &bytes).await?;

    let mut tx = TenantTx::begin(&state.db, tenant_id, user_id).await?;
    let published = sqlx::query(
        r#"
        UPDATE sys.sys_export_task
        SET status = 'success', file_key = $2, file_name = $3, total_rows = $4, finished_at = now()
        WHERE id = $1 AND status = 'running'
        "#,
    )
    .bind(task_id)
    .bind(&key)
    .bind(&file_name)
    .bind(rows as i64)
    .execute(&mut *tx)
    .await?
    .rows_affected();

    tx.commit().await?;
    // 零行更新表示任务已删除或回收，只有确定未发布时才删除产物。
    if published == 0 {
        state.storage.remove(&key).await?;
    }
    Ok(())
}

/// 标记失败（用独立事务，避免原事务已回滚）。
pub(crate) async fn mark_failed(
    state: &AppState,
    task_id: Uuid,
    tenant_id: Uuid,
    user_id: Uuid,
    error: &str,
) {
    let Ok(mut tx) = TenantTx::begin(&state.db, tenant_id, user_id).await else {
        return;
    };
    let _ = sqlx::query(
        "UPDATE sys.sys_export_task SET status = 'failed', error = $2, finished_at = now()
         WHERE id = $1 AND status IN ('pending', 'running')",
    )
    .bind(task_id)
    .bind(error)
    .execute(&mut *tx)
    .await;
    let _ = tx.commit().await;
}

/// 启动时的导出维护入口：先清理过期文件（文件删除成功后才删记录），再回收超时任务。
///
/// 两步均只记录告警、不阻断启动；重复执行幂等。
pub async fn startup_maintenance(state: &AppState) {
    cleanup_expired_files(state).await;
    recover_stale(&state.db).await;
}

/// 启动时收尾「超时未完成」的导出任务，并清理过期的历史任务。
///
/// 只回收超过 15 分钟的 pending/running 任务：滚动发布时新实例启动，
/// 若一刀切把所有任务置失败，会误杀仍在其他实例上运行的任务。
/// 失败即终态，用户可重新发起；已完成的记录保留 30 天用于追溯。
pub async fn recover_stale(pool: &sqlx::PgPool) {
    // sys_export_task 已 FORCE RLS：无法跨租户裸更新，
    // 必须逐租户设置 app.tenant_id 后再收尾，否则 UPDATE 会静默匹配 0 行。
    let tenants: Vec<Uuid> = match sqlx::query_scalar("SELECT id FROM sys.sys_tenant")
        .fetch_all(pool)
        .await
    {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(error = %e, "读取租户列表失败，跳过中断任务恢复");
            return;
        }
    };

    for tenant_id in tenants {
        let result = async {
            let mut tx = pool.begin().await?;
            sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
                .bind(tenant_id.to_string())
                .execute(&mut *tx)
                .await?;
            let affected = sqlx::query(
                "UPDATE sys.sys_export_task
                 SET status = 'failed', error = '服务重启，任务中断', finished_at = now()
                 WHERE tenant_id = $1
                   AND status IN ('pending', 'running')
                   AND COALESCE(started_at, created_at) < now() - interval '15 minutes'",
            )
            .bind(tenant_id)
            .execute(&mut *tx)
            .await?
            .rows_affected();

            let purged = sqlx::query(
                "DELETE FROM sys.sys_export_task
                 WHERE tenant_id = $1
                   AND status IN ('success', 'failed')
                   AND (status = 'failed' OR file_key IS NULL)
                   AND finished_at < now() - interval '30 days'",
            )
            .bind(tenant_id)
            .execute(&mut *tx)
            .await?
            .rows_affected();

            tx.commit().await?;
            Ok::<(u64, u64), sqlx::Error>((affected, purged))
        }
        .await;

        match result {
            Ok((stale, purged)) if stale > 0 || purged > 0 => {
                tracing::info!(
                    tenant = %tenant_id,
                    stale,
                    purged,
                    "导出任务维护完成（超时置失败 / 过期清理）"
                );
            }
            Ok(_) => {}
            Err(e) => tracing::warn!(error = %e, tenant = %tenant_id, "恢复中断的导出任务失败"),
        }
    }
}

/// 清理过期导出文件，确保物理文件删除成功后才删除任务记录。
///
/// 删除失败会保留任务记录，下一轮继续重试，避免数据库记录与存储对象失联。
pub async fn cleanup_expired_files(state: &AppState) {
    let tenants: Vec<Uuid> =
        match sqlx::query_scalar("SELECT id FROM sys.sys_tenant WHERE deleted_at IS NULL")
            .fetch_all(&state.db)
            .await
        {
            Ok(v) => v,
            Err(error) => {
                tracing::warn!(%error, "读取租户列表失败，跳过过期导出文件清理");
                return;
            }
        };
    for tenant_id in tenants {
        let keys: Vec<(Uuid, String)> = match async {
            let mut tx = state.db.begin().await?;
            sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
                .bind(tenant_id.to_string())
                .execute(&mut *tx)
                .await?;
            let rows = sqlx::query_as(
                "SELECT id, file_key FROM sys.sys_export_task
                 WHERE tenant_id = $1 AND status = 'success' AND file_key IS NOT NULL
                   AND finished_at < now() - interval '30 days'",
            )
            .bind(tenant_id)
            .fetch_all(&mut *tx)
            .await?;
            tx.commit().await?;
            Ok::<_, sqlx::Error>(rows)
        }
        .await
        {
            Ok(v) => v,
            Err(error) => {
                tracing::warn!(%error, tenant = %tenant_id, "读取过期导出文件失败");
                continue;
            }
        };
        for (task_id, key) in keys {
            if let Err(error) = state.storage.remove(&key).await {
                tracing::warn!(%error, %key, task = %task_id, "删除过期导出文件失败，将保留任务记录重试");
                continue;
            }
            let result = async {
                let mut tx = state.db.begin().await?;
                sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
                    .bind(tenant_id.to_string())
                    .execute(&mut *tx)
                    .await?;
                sqlx::query(
                    "DELETE FROM sys.sys_export_task
                     WHERE id = $1 AND tenant_id = $2 AND status = 'success' AND file_key = $3",
                )
                .bind(task_id)
                .bind(tenant_id)
                .bind(&key)
                .execute(&mut *tx)
                .await?;
                tx.commit().await
            }
            .await;
            if let Err(error) = result {
                tracing::warn!(%error, %key, task = %task_id, "删除过期导出任务记录失败");
            }
        }
    }
}
