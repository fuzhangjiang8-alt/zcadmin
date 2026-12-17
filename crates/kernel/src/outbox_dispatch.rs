//! Outbox 订阅者投递引擎（从 `outbox` 拆出，控制单文件 <= 300 行）：
//! 按订阅者独立投递/死信，全部成功后事件置 published。

use super::outbox::{backoff_secs, find_enabled_handlers, mark, OutboxEvent, MAX_ATTEMPTS};
use chrono::{Duration, Utc};
use sqlx::PgPool;
use uuid::Uuid;

/// 确保订阅者投递行存在并返回 (id, status, attempts)。
pub(super) async fn delivery_row(
    pool: &PgPool,
    tenant_id: Uuid,
    event: &OutboxEvent,
    subscriber: &str,
) -> anyhow::Result<(Uuid, String, i32)> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant_id.to_string())
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO sys.sys_outbox_delivery (id, tenant_id, event_id, subscriber, created_by) \
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT (tenant_id, event_id, subscriber) DO NOTHING",
    )
    .bind(Uuid::now_v7())
    .bind(tenant_id)
    .bind(event.id)
    .bind(subscriber)
    .bind(event.created_by)
    .execute(&mut *tx)
    .await?;
    let row: (Uuid, String, i32) = sqlx::query_as(
        "SELECT id, status, attempts FROM sys.sys_outbox_delivery \
         WHERE tenant_id = $1 AND event_id = $2 AND subscriber = $3 AND deleted_at IS NULL",
    )
    .bind(tenant_id)
    .bind(event.id)
    .bind(subscriber)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(row)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn mark_delivery(
    pool: &PgPool,
    tenant_id: Uuid,
    event_id: Uuid,
    subscriber: &str,
    status: &str,
    attempts: i32,
    last_error: Option<&str>,
    created_by: Uuid,
) -> anyhow::Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant_id.to_string())
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE sys.sys_outbox_delivery SET status = $4, attempts = $5, last_error = $6, \
         delivered_at = CASE WHEN $4 = 'published' THEN now() ELSE delivered_at END, \
         updated_at = now(), version = version + 1 \
         WHERE tenant_id = $1 AND event_id = $2 AND subscriber = $3 AND deleted_at IS NULL",
    )
    .bind(tenant_id)
    .bind(event_id)
    .bind(subscriber)
    .bind(status)
    .bind(attempts)
    .bind(last_error)
    .execute(&mut *tx)
    .await?;
    if status == "published" {
        sqlx::query(
            "INSERT INTO sys.sys_outbox_inbox (id, tenant_id, subscriber, event_id, created_by) \
             VALUES ($1, $2, $3, $4, $5) ON CONFLICT (tenant_id, subscriber, event_id) DO NOTHING",
        )
        .bind(Uuid::now_v7())
        .bind(tenant_id)
        .bind(subscriber)
        .bind(event_id)
        .bind(created_by)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// 投递一个租户的一批 pending 事件（先抢占租约再按订阅者逐个调用 handler）。
/// `disabled` 中插件的订阅者不参与投递（见 [`find_enabled_handlers`]）。
pub(super) async fn dispatch_tenant(
    pool: &PgPool,
    tenant_id: Uuid,
    lease_token: Uuid,
    disabled: &[String],
) -> anyhow::Result<u64> {
    let claimed: Vec<OutboxEvent> = {
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(tenant_id.to_string())
            .execute(&mut *tx)
            .await?;
        let rows = sqlx::query_as::<_, OutboxEvent>(
            r#"
            WITH claimed AS (
                SELECT id FROM sys.sys_outbox_event
                WHERE tenant_id = $1 AND deleted_at IS NULL
                  AND ((status = 'pending' AND (next_attempt_at IS NULL OR next_attempt_at <= now()))
                    OR (status = 'processing' AND next_attempt_at <= now()))
                ORDER BY created_at LIMIT 20 FOR UPDATE SKIP LOCKED
            )
            UPDATE sys.sys_outbox_event e SET status = 'processing', lease_token = $2,
                   next_attempt_at = now() + interval '60 seconds',
                   updated_at = now(), version = e.version + 1
            FROM claimed c WHERE e.id = c.id
            RETURNING e.id, e.tenant_id, e.topic, e.aggregate_type, e.aggregate_id,
                      e.payload, e.attempts, e.created_at, e.created_by, e.lease_token
            "#,
        )
        .bind(tenant_id)
        .bind(lease_token)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        rows
    };

    let mut published = 0u64;
    for event in &claimed {
        let lease = event.lease_token.unwrap_or(lease_token);
        let handlers = find_enabled_handlers(&event.topic, disabled);
        if handlers.is_empty() {
            mark(
                pool,
                tenant_id,
                event.id,
                "dead",
                event.attempts + 1,
                lease,
                None,
                Some("no handler registered for topic"),
                false,
            )
            .await?;
            tracing::warn!(topic = %event.topic, event = %event.id, "Outbox 事件无 handler，已入死信");
            continue;
        }
        let mut all_published = true;
        let mut any_dead = false;
        let mut max_attempts = event.attempts;
        let mut last_error: Option<String> = None;
        for handler in &handlers {
            let (_, status, d_attempts) =
                delivery_row(pool, tenant_id, event, handler.subscriber).await?;
            if status == "published" || status == "dead" {
                if status == "dead" {
                    any_dead = true;
                    all_published = false;
                }
                continue;
            }
            let mut ev = event.clone();
            ev.subscriber = handler.subscriber.to_string();
            match (handler.run)(pool, &ev).await {
                Ok(()) => {
                    mark_delivery(
                        pool,
                        tenant_id,
                        event.id,
                        handler.subscriber,
                        "published",
                        d_attempts + 1,
                        None,
                        event.created_by,
                    )
                    .await?;
                }
                Err(error) => {
                    let attempts = d_attempts + 1;
                    max_attempts = max_attempts.max(attempts);
                    let message: String = error.to_string().chars().take(500).collect();
                    last_error = Some(message.clone());
                    all_published = false;
                    if attempts >= MAX_ATTEMPTS {
                        any_dead = true;
                        mark_delivery(
                            pool,
                            tenant_id,
                            event.id,
                            handler.subscriber,
                            "dead",
                            attempts,
                            Some(&message),
                            event.created_by,
                        )
                        .await?;
                        tracing::error!(topic = %event.topic, subscriber = handler.subscriber, event = %event.id, %error, "Outbox 订阅者投递进入死信");
                    } else {
                        mark_delivery(
                            pool,
                            tenant_id,
                            event.id,
                            handler.subscriber,
                            "pending",
                            attempts,
                            Some(&message),
                            event.created_by,
                        )
                        .await?;
                        tracing::warn!(topic = %event.topic, subscriber = handler.subscriber, event = %event.id, attempts, %error, "Outbox 订阅者投递失败，将退避重试");
                    }
                }
            }
        }
        if all_published && !any_dead {
            mark(
                pool,
                tenant_id,
                event.id,
                "published",
                event.attempts + 1,
                lease,
                None,
                None,
                true,
            )
            .await?;
            published += 1;
        } else if any_dead {
            mark(
                pool,
                tenant_id,
                event.id,
                "dead",
                max_attempts,
                lease,
                None,
                last_error.as_deref().or(Some("subscriber dead")),
                false,
            )
            .await?;
        } else {
            let next = Utc::now() + Duration::seconds(backoff_secs(max_attempts.max(1)));
            mark(
                pool,
                tenant_id,
                event.id,
                "pending",
                max_attempts,
                lease,
                Some(next),
                last_error.as_deref(),
                false,
            )
            .await?;
        }
    }
    Ok(published)
}
