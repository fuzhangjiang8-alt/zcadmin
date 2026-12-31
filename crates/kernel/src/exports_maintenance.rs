//! 定时维护历史版本任务及已到期产物，不干预新任务的执行租约。
use crate::state::AppState;
use uuid::Uuid;

/// 启动时的导出维护入口：先清理过期文件（文件删除成功后才删记录），再回收超时任务。
///
/// 两步均只记录告警、不阻断启动；重复执行幂等。
pub async fn startup_maintenance(state: &AppState) {
    if let Err(error) = tracked_cleanup(state).await {
        tracing::warn!(%error,"部分导出维护未完成");
    }
}

/// 两类维护均尝试，任何租户失败都应在运维面板显示。
pub(crate) async fn tracked_cleanup(state: &AppState) -> anyhow::Result<String> {
    let files = cleanup_files(state).await;
    let tasks = recover(&state.db).await;
    anyhow::ensure!(files && tasks, "导出维护存在失败项");
    Ok("cleanup".into())
}

/// 启动时收尾「超时未完成」的导出任务，并清理过期的历史任务。
///
/// 只回收历史版本超过 15 分钟的 pending/running 任务：滚动发布时新实例启动，
/// 若一刀切把所有任务置失败，会误杀仍在其他实例上运行的任务。
/// 失败即终态，用户可重新发起；已完成的记录保留 30 天用于追溯。
pub async fn recover_stale(pool: &sqlx::PgPool) {
    recover(pool).await;
}

/// 汇总逐租户任务维护结果。
async fn recover(pool: &sqlx::PgPool) -> bool {
    let mut ok = true;
    // sys_export_task 已 FORCE RLS：无法跨租户裸更新，
    // 必须逐租户设置 app.tenant_id 后再收尾，否则 UPDATE 会静默匹配 0 行。
    let tenants: Vec<Uuid> = match sqlx::query_scalar("SELECT id FROM sys.sys_tenant")
        .fetch_all(pool)
        .await
    {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(error = %e, "读取租户列表失败，跳过中断任务恢复");
            return false;
        }
    };

    for tenant_id in tenants {
        let result = async {
            let mut tx = pool.begin().await?;
            sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
                .bind(tenant_id.to_string())
                .execute(&mut *tx)
                .await?;
            let stale_minutes = crate::config_catalog::get_i64(
                &mut tx,
                tenant_id,
                "export.task.stale_minutes",
                15,
                1,
                1440,
            )
            .await?;
            let retention_days = crate::config_catalog::get_i64(
                &mut tx,
                tenant_id,
                "export.task.retention_days",
                30,
                1,
                365,
            )
            .await?;
            let affected = sqlx::query(
                "UPDATE sys.sys_export_task
                 SET status = 'failed', error = '服务重启，任务中断', finished_at = now()
                 WHERE tenant_id = $1
                   AND request_scope IS NULL AND status IN ('pending', 'running')
                   AND COALESCE(started_at, created_at) < now() - make_interval(mins => $2::int)",
            )
            .bind(tenant_id)
            .bind(stale_minutes as i32)
            .execute(&mut *tx)
            .await?
            .rows_affected();

            let purged = sqlx::query(
                "DELETE FROM sys.sys_export_task
                 WHERE tenant_id = $1
                   AND status IN ('success', 'failed')
                   AND (status = 'failed' OR file_key IS NULL)
                   AND finished_at < now() - make_interval(days => $2::int)",
            )
            .bind(tenant_id)
            .bind(retention_days as i32)
            .execute(&mut *tx)
            .await?
            .rows_affected();

            tx.commit().await?;
            Ok::<(u64, u64), anyhow::Error>((affected, purged))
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
            Err(e) => {
                ok = false;
                tracing::warn!(error = %e, tenant = %tenant_id, "恢复中断的导出任务失败");
            }
        }
    }
    ok
}

/// 清理过期导出文件，确保物理文件删除成功后才删除任务记录。
///
/// 删除失败会保留任务记录，下一轮继续重试，避免数据库记录与存储对象失联。
pub async fn cleanup_expired_files(state: &AppState) {
    cleanup_files(state).await;
}

/// 独立处理每个租户并累计失败标记。
async fn cleanup_files(state: &AppState) -> bool {
    let mut ok = true;
    let tenants: Vec<Uuid> =
        match sqlx::query_scalar("SELECT id FROM sys.sys_tenant WHERE deleted_at IS NULL")
            .fetch_all(&state.db)
            .await
        {
            Ok(v) => v,
            Err(error) => {
                tracing::warn!(%error, "读取租户列表失败，跳过过期导出文件清理");
                return false;
            }
        };
    for tenant_id in tenants {
        let keys: Vec<(Uuid, String)> = match async {
            let mut tx = state.db.begin().await?;
            sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
                .bind(tenant_id.to_string())
                .execute(&mut *tx)
                .await?;
            let retention_days = crate::config_catalog::get_i64(
                &mut tx,
                tenant_id,
                "export.task.retention_days",
                30,
                1,
                365,
            )
            .await?;
            let rows = sqlx::query_as(
                "SELECT id, file_key FROM sys.sys_export_task
                 WHERE tenant_id = $1 AND status = 'success' AND file_key IS NOT NULL
                   AND finished_at < now() - make_interval(days => $2::int)
                 ORDER BY finished_at,id LIMIT 100",
            )
            .bind(tenant_id)
            .bind(retention_days as i32)
            .fetch_all(&mut *tx)
            .await?;
            tx.commit().await?;
            Ok::<_, anyhow::Error>(rows)
        }
        .await
        {
            Ok(v) => v,
            Err(error) => {
                tracing::warn!(%error, tenant = %tenant_id, "读取过期导出文件失败");
                ok = false;
                continue;
            }
        };
        for (task_id, key) in keys {
            if let Err(error) = state.storage.remove(&key).await {
                tracing::warn!(%error, %key, task = %task_id, "删除过期导出文件失败，将保留任务记录重试");
                ok = false;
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
                ok = false;
                tracing::warn!(%error, %key, task = %task_id, "删除过期导出任务记录失败");
            }
        }
    }
    ok
}
