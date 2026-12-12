//! 事务 Outbox 事件总线（F1）：同事务写入、后台至少一次投递。
//!
//! # 语义
//!
//! - [`record`] 必须在业务事务内调用：业务回滚则事件不落库，业务提交则事件必达 outbox；
//! - 后台 [`dispatch_pending`] 按 `topic` 分发给插件用 `inventory::submit!` 注册的 handler；
//! - **至少一次**：handler 成功后才标记 published，进程在标记前崩溃会重投——handler 必须幂等
//!   （可用事件 id 作为幂等键）；
//! - 失败指数退避（60s 起，封顶 3600s），`MAX_ATTEMPTS` 次后进入死信（`dead`），
//!   可通过 `POST /api/system/outbox/events/{id}/retry` 人工重试。
//!
//! # 边界
//!
//! 内核不认识任何 topic；插件通过注册表接入，不直接互相调用（见 ADR-0009）。

use std::future::Future;
use std::pin::Pin;

use chrono::{DateTime, Duration, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

/// 最大投递尝试次数，超过进入死信。
pub const MAX_ATTEMPTS: i32 = 5;

/// 一条待投递事件（handler 入参）。
#[derive(Debug, Clone, FromRow)]
pub struct OutboxEvent {
    /// 事件 id（幂等键）。
    pub id: Uuid,
    /// 租户 id。
    pub tenant_id: Uuid,
    /// 主题，如 `crm.customer.created`。
    pub topic: String,
    /// 聚合类型，如 `customer`。
    pub aggregate_type: Option<String>,
    /// 聚合 id。
    pub aggregate_id: Option<String>,
    /// 载荷（业务摘要，handler 自行解析）。
    pub payload: Value,
    /// 已尝试次数。
    pub attempts: i32,
    /// 创建时间。
    pub created_at: DateTime<Utc>,
    /// 当前领取租约令牌，完成回写时必须匹配。
    pub lease_token: Option<Uuid>,
}

/// handler future 类型。
pub type OutboxFuture<'a> = Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send + 'a>>;

/// 插件事件 handler 注册项（编译期 inventory）。
pub struct OutboxHandlerRegistration {
    /// 订阅主题（精确匹配）。
    pub topic: &'static str,
    /// 执行函数。
    pub run: for<'a> fn(&'a PgPool, &'a OutboxEvent) -> OutboxFuture<'a>,
}

inventory::collect!(OutboxHandlerRegistration);

/// 查找 topic 的 handler。
pub fn find_handler(topic: &str) -> Option<&'static OutboxHandlerRegistration> {
    inventory::iter::<OutboxHandlerRegistration>
        .into_iter()
        .find(|r| r.topic == topic)
}

/// 在调用方事务内写入一条 pending 事件（业务同事务）。
pub async fn record(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    created_by: Uuid,
    topic: &str,
    aggregate_type: Option<&str>,
    aggregate_id: Option<&str>,
    payload: Value,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO sys.sys_outbox_event \
         (id, tenant_id, topic, aggregate_type, aggregate_id, payload, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(topic)
    .bind(aggregate_type)
    .bind(aggregate_id)
    .bind(payload)
    .bind(created_by)
    .execute(&mut *conn)
    .await?;
    Ok(id)
}

/// 失败退避：60s × 2^(attempts-1)，封顶 3600s。
pub fn backoff_secs(attempts: i32) -> i64 {
    let exp = attempts.saturating_sub(1).clamp(0, 6);
    (60i64 * (1 << exp)).min(3600)
}

#[allow(clippy::too_many_arguments)]
async fn mark(
    pool: &PgPool,
    tenant_id: Uuid,
    event_id: Uuid,
    status: &str,
    attempts: i32,
    lease_token: Uuid,
    next_attempt_at: Option<DateTime<Utc>>,
    last_error: Option<&str>,
    published: bool,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant_id.to_string())
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE sys.sys_outbox_event SET status = $3, attempts = $4, next_attempt_at = $5, \
         last_error = $6, published_at = CASE WHEN $7 THEN now() ELSE published_at END, \
         updated_at = now(), version = version + 1 \
         WHERE tenant_id = $1 AND id = $2 AND lease_token = $8 AND deleted_at IS NULL",
    )
    .bind(tenant_id)
    .bind(event_id)
    .bind(status)
    .bind(attempts)
    .bind(next_attempt_at)
    .bind(last_error)
    .bind(published)
    .bind(lease_token)
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

/// 投递一个租户的一批 pending 事件（先抢占租约再逐个调用 handler）。
async fn dispatch_tenant(pool: &PgPool, tenant_id: Uuid, lease_token: Uuid) -> anyhow::Result<u64> {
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
                      e.payload, e.attempts, e.created_at, e.lease_token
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
        let Some(handler) = find_handler(&event.topic) else {
            mark(
                pool,
                tenant_id,
                event.id,
                "dead",
                event.attempts + 1,
                event.lease_token.unwrap_or(lease_token),
                None,
                Some("no handler registered for topic"),
                false,
            )
            .await?;
            tracing::warn!(topic = %event.topic, event = %event.id, "Outbox 事件无 handler，已入死信");
            continue;
        };
        match (handler.run)(pool, event).await {
            Ok(()) => {
                mark(
                    pool,
                    tenant_id,
                    event.id,
                    "published",
                    event.attempts + 1,
                    event.lease_token.unwrap_or(lease_token),
                    None,
                    None,
                    true,
                )
                .await?;
                published += 1;
            }
            Err(error) => {
                let attempts = event.attempts + 1;
                let message: String = error.to_string().chars().take(500).collect();
                if attempts >= MAX_ATTEMPTS {
                    mark(
                        pool,
                        tenant_id,
                        event.id,
                        "dead",
                        attempts,
                        event.lease_token.unwrap_or(lease_token),
                        None,
                        Some(&message),
                        false,
                    )
                    .await?;
                    tracing::error!(topic = %event.topic, event = %event.id, %error, "Outbox 事件进入死信");
                } else {
                    let next = Utc::now() + Duration::seconds(backoff_secs(attempts));
                    mark(
                        pool,
                        tenant_id,
                        event.id,
                        "pending",
                        attempts,
                        event.lease_token.unwrap_or(lease_token),
                        Some(next),
                        Some(&message),
                        false,
                    )
                    .await?;
                    tracing::warn!(topic = %event.topic, event = %event.id, attempts, %error, "Outbox 事件投递失败，将退避重试");
                }
            }
        }
    }
    Ok(published)
}

/// 投递全部租户的 pending 事件；返回成功发布数。后台任务周期调用。
pub async fn dispatch_pending(pool: &PgPool) -> anyhow::Result<u64> {
    let tenants: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM sys.sys_tenant WHERE deleted_at IS NULL")
            .fetch_all(pool)
            .await?;
    let mut total = 0u64;
    for tenant in tenants {
        match dispatch_tenant(pool, tenant, Uuid::now_v7()).await {
            Ok(n) => total += n,
            Err(error) => tracing::warn!(%tenant, %error, "Outbox 租户投递失败"),
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_and_caps() {
        assert_eq!(backoff_secs(1), 60);
        assert_eq!(backoff_secs(2), 120);
        assert_eq!(backoff_secs(3), 240);
        assert_eq!(backoff_secs(10), 3600);
        assert_eq!(backoff_secs(0), 60);
    }
}
