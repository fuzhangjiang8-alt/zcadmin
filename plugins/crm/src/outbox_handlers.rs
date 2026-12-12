//! CRM Outbox 事件消费示例：把领域事件落一条审计事件日志（证明投递链路贯通）。
//!
//! 真实业务订阅者按同一模式注册：`inventory::submit!` + 幂等 handler
//! （至少一次语义下用 `event.id` 去重）。

use kernel::outbox::{OutboxEvent, OutboxFuture, OutboxHandlerRegistration};
use sqlx::PgPool;

/// 客户创建事件 → 审计事件日志。
pub fn customer_created<'a>(pool: &'a PgPool, event: &'a OutboxEvent) -> OutboxFuture<'a> {
    Box::pin(async move {
        kernel::audit::record_with_meta(
            pool,
            event.tenant_id,
            None,
            "crm.customer.created.event",
            "customer",
            event.aggregate_id.as_deref(),
            None,
            None,
            Some(event.payload.clone()),
        )
        .await;
        Ok(())
    })
}

/// 客户更新事件 → 审计事件日志。
pub fn customer_updated<'a>(pool: &'a PgPool, event: &'a OutboxEvent) -> OutboxFuture<'a> {
    Box::pin(async move {
        kernel::audit::record_with_meta(
            pool,
            event.tenant_id,
            None,
            "crm.customer.updated.event",
            "customer",
            event.aggregate_id.as_deref(),
            None,
            None,
            Some(event.payload.clone()),
        )
        .await;
        Ok(())
    })
}

/// 客户删除事件 → 审计事件日志。
pub fn customer_deleted<'a>(pool: &'a PgPool, event: &'a OutboxEvent) -> OutboxFuture<'a> {
    Box::pin(async move {
        kernel::audit::record_with_meta(
            pool,
            event.tenant_id,
            None,
            "crm.customer.deleted.event",
            "customer",
            event.aggregate_id.as_deref(),
            None,
            None,
            Some(event.payload.clone()),
        )
        .await;
        Ok(())
    })
}

inventory::submit! {
    OutboxHandlerRegistration { topic: "crm.customer.created", run: customer_created }
}
inventory::submit! {
    OutboxHandlerRegistration { topic: "crm.customer.updated", run: customer_updated }
}
inventory::submit! {
    OutboxHandlerRegistration { topic: "crm.customer.deleted", run: customer_deleted }
}
