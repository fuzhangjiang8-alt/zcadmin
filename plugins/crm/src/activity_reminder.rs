//! CRM 下一次联系提醒扫描。
//!
//! 任务按租户设置 RLS 上下文，先用 `FOR UPDATE SKIP LOCKED` 领取记录，
//! 再通过内核通知中心入队。提醒通知载荷带 activity id，重启后的重复扫描
//! 可以识别已入队通知并补记发送时间。

use crate::activity_repository;
use crate::activity_types::ReminderCandidate;
use kernel::prelude::*;
use sqlx::PgPool;
use uuid::Uuid;

const BATCH_SIZE: i64 = 100;
const REMINDER_KIND: &str = "crm.activity.reminder";

/// 启动 CRM 提醒扫描任务。
pub fn spawn(state: &AppState) {
    let pool = state.db.clone();
    let shutdown = state.shutdown_notify.clone();
    let task_state = state.clone();
    let handle = tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(300));
        ticker.tick().await;
        loop {
            tokio::select! {
                _ = ticker.tick() => {}
                _ = shutdown.notified() => break,
            }
            if task_state.is_shutting_down() {
                break;
            }
            match scan_due(&pool).await {
                Ok(count) if count > 0 => tracing::info!(count, "CRM 下一次联系提醒已入队"),
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "CRM 下一次联系提醒扫描失败"),
            }
        }
    });
    state.register_job(handle);
}

/// 扫描所有活跃租户的到期跟进提醒。
pub async fn scan_due(pool: &PgPool) -> anyhow::Result<u64> {
    let tenants: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM sys.sys_tenant WHERE deleted_at IS NULL ORDER BY id")
            .fetch_all(pool)
            .await?;
    let mut count = 0;
    for tenant_id in tenants {
        count += scan_tenant(pool, tenant_id).await?;
    }
    Ok(count)
}

/// 扫描单个租户，保留租户事务边界。
async fn scan_tenant(pool: &PgPool, tenant_id: Uuid) -> anyhow::Result<u64> {
    let token = Uuid::now_v7();
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant_id.to_string())
        .execute(&mut *tx)
        .await?;
    // 提前提醒分钟数由租户参数决定，0 表示到期才提醒。
    let advance_minutes = kernel::config_catalog::get_i64(
        &mut tx,
        tenant_id,
        "crm.activity.reminder_advance_minutes",
        0,
        0,
        10_080,
    )
    .await?;
    let rows =
        activity_repository::claim_due(&mut tx, tenant_id, token, BATCH_SIZE, advance_minutes)
            .await?;
    tx.commit().await?;

    let mut sent = 0;
    for candidate in rows {
        if deliver(pool, &candidate, token).await? {
            sent += 1;
        }
    }
    Ok(sent)
}

/// 将一条提醒入队并提交发送状态。
async fn deliver(
    pool: &PgPool,
    candidate: &ReminderCandidate,
    token: Uuid,
) -> anyhow::Result<bool> {
    let payload = serde_json::json!({
        "activityId": candidate.activity_id,
        "customerId": candidate.customer_id,
        "nextActionAt": candidate.next_action_at,
    });
    let mut tx = TenantTx::begin_tenant(pool, candidate.tenant_id).await?;
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sys.sys_notification WHERE tenant_id = $1 AND user_id = $2 AND kind = $3 AND payload->>'activityId' = $4 AND deleted_at IS NULL)",
    )
    .bind(candidate.tenant_id)
    .bind(candidate.owner_id)
    .bind(REMINDER_KIND)
    .bind(candidate.activity_id.to_string())
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;

    if !exists {
        if let Err(error) = kernel::notify::enqueue(
            pool,
            candidate.tenant_id,
            candidate.owner_id,
            REMINDER_KIND,
            "客户跟进提醒",
            &format!(
                "客户「{}」的跟进「{}」已到期",
                candidate.customer_name, candidate.subject
            ),
            payload,
            candidate.owner_id,
        )
        .await
        {
            let mut tx = TenantTx::begin_tenant(pool, candidate.tenant_id).await?;
            activity_repository::release_reminder(&mut tx, candidate, token).await?;
            tx.commit().await?;
            return Err(error.into());
        }
    }

    let mut tx = TenantTx::begin_tenant(pool, candidate.tenant_id).await?;
    let marked = activity_repository::mark_reminder_sent(&mut tx, candidate, token).await?;
    tx.commit().await?;
    Ok(marked)
}
