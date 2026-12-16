//! 事务 Outbox 事件总线（F1 + P1-1）：同事务写入、至少一次投递、**多订阅者扇出**。
//!
//! # 语义
//! - [`record`] 在业务事务内调用，提交后唤醒本实例投递协程；
//! - 同一 `topic` 可有多个订阅者（`subscriber` 唯一标识域）：按订阅者独立投递登记
//!   （`sys_outbox_delivery`），任一订阅者失败不重跑已成功订阅者；
//! - 幂等：投递成功同事务写 `sys_outbox_inbox` 去重账本（`(tenant, subscriber, event)`）；
//!   handler 仍须幂等（崩溃窗口内至少一次），可用 [`already_processed`] 自行短路；
//! - 全部订阅者成功 → 事件 `published`；任一死信 → 事件 `dead`；其余退避重试。
//! - 到期租户发现走 `sys.fn_due_tenant_ids`（SECURITY DEFINER）∪ wakeup 提示表，免全租户空扫。
//!
//! 内核不认识任何 topic；插件通过注册表接入，不直接互相调用（见 ADR-0009/0013）。

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgPool};
use tokio::sync::Notify;
use uuid::Uuid;

/// 最大投递尝试次数，超过进入死信。
pub const MAX_ATTEMPTS: i32 = 5;

/// 进程内即时唤醒（提交后本实例立即投递，兜底轮询 30s；多实例靠到期发现函数并行消费）。
pub fn wakeup() -> Arc<Notify> {
    static W: OnceLock<Arc<Notify>> = OnceLock::new();
    W.get_or_init(|| Arc::new(Notify::new())).clone()
}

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
    /// 创建人（inbox 账本 created_by）。
    pub created_by: Uuid,
    /// 当前领取租约令牌，完成回写时必须匹配。
    pub lease_token: Option<Uuid>,
    /// 当前订阅者标识（分发时按 handler 填充）。
    #[sqlx(skip)]
    pub subscriber: String,
}

/// handler future 类型。
pub type OutboxFuture<'a> = Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send + 'a>>;

/// 插件事件 handler 注册项（编译期 inventory）。
pub struct OutboxHandlerRegistration {
    /// 订阅主题（精确匹配）。
    pub topic: &'static str,
    /// 订阅者唯一标识，如 `crm.contract_activation`（同 topic 多订阅者以此区分）。
    pub subscriber: &'static str,
    /// 执行函数。
    pub run: for<'a> fn(&'a PgPool, &'a OutboxEvent) -> OutboxFuture<'a>,
}

inventory::collect!(OutboxHandlerRegistration);

/// 查找 topic 的全部 handler。
pub fn find_handlers(topic: &str) -> Vec<&'static OutboxHandlerRegistration> {
    inventory::iter::<OutboxHandlerRegistration>
        .into_iter()
        .filter(|r| r.topic == topic)
        .collect()
}

/// 兼容旧调用：取首个 handler（新代码请用 [`find_handlers`]）。
pub fn find_handler(topic: &str) -> Option<&'static OutboxHandlerRegistration> {
    find_handlers(topic).into_iter().next()
}

/// handler 内幂等短路：该订阅者是否已处理过该事件。
pub async fn already_processed(
    pool: &PgPool,
    tenant_id: Uuid,
    subscriber: &str,
    event_id: Uuid,
) -> anyhow::Result<bool> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant_id.to_string())
        .execute(&mut *tx)
        .await?;
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sys.sys_outbox_inbox \
         WHERE tenant_id = $1 AND subscriber = $2 AND event_id = $3 AND deleted_at IS NULL)",
    )
    .bind(tenant_id)
    .bind(subscriber)
    .bind(event_id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(exists)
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
    // 事务尚未提交时唤醒仅是无害空转（查不到未提交行），提交方的轮询兜底仍保证最终投递。
    wakeup().notify_one();
    Ok(id)
}

/// 失败退避：60s × 2^(attempts-1)，封顶 3600s。
pub fn backoff_secs(attempts: i32) -> i64 {
    let exp = attempts.saturating_sub(1).clamp(0, 6);
    (60i64 * (1 << exp)).min(3600)
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn mark(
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

/// 到期租户发现：wakeup 提示表 ∪ SECURITY DEFINER 函数（免全租户空扫，见 0085）。
pub(crate) async fn due_tenants(pool: &PgPool, kind: &str) -> anyhow::Result<Vec<Uuid>> {
    let mut tenants: Vec<Uuid> = sqlx::query_scalar(
        "SELECT target_tenant_id FROM sys.sys_worker_wakeup WHERE kind = $1 AND next_run_at <= now()",
    )
    .bind(kind)
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    let from_fn: Vec<Uuid> = sqlx::query_scalar("SELECT tenant_id FROM sys.fn_due_tenant_ids($1)")
        .bind(kind)
        .fetch_all(pool)
        .await
        .unwrap_or_default();
    tenants.extend(from_fn);
    tenants.sort_unstable();
    tenants.dedup();
    Ok(tenants)
}

/// 投递到期事件；返回成功发布数。后台任务周期调用（无全局单实例锁，多实例 SKIP LOCKED 并行）。
pub async fn dispatch_pending(pool: &PgPool) -> anyhow::Result<u64> {
    let tenants = due_tenants(pool, "outbox").await?;
    let mut total = 0u64;
    for tenant in tenants {
        match crate::outbox_dispatch::dispatch_tenant(pool, tenant, Uuid::now_v7()).await {
            Ok(n) => total += n,
            Err(error) => tracing::warn!(%tenant, %error, "Outbox 租户投递失败"),
        }
        // 已无到期事件则清 wakeup 提示，避免空转（触发器会在新事件写入时重建）。
        let _ = sqlx::query(
            "DELETE FROM sys.sys_worker_wakeup w WHERE w.kind = 'outbox' AND w.target_tenant_id = $1 \
             AND NOT EXISTS (SELECT 1 FROM sys.sys_outbox_event e WHERE e.tenant_id = $1 AND e.deleted_at IS NULL \
               AND ((e.status = 'pending' AND (e.next_attempt_at IS NULL OR e.next_attempt_at <= now())) \
                 OR (e.status = 'processing' AND e.next_attempt_at <= now())))",
        )
        .bind(tenant)
        .execute(pool)
        .await;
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
