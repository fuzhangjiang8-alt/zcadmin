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
    OutboxHandlerRegistration { subscriber: "crm.audit_log", topic: "crm.customer.created", run: customer_created }
}
inventory::submit! {
    OutboxHandlerRegistration { subscriber: "crm.audit_log", topic: "crm.customer.updated", run: customer_updated }
}
inventory::submit! {
    OutboxHandlerRegistration { subscriber: "crm.audit_log", topic: "crm.customer.deleted", run: customer_deleted }
}

/// 审批终态 → 合同激活（P1-1 跨插件协同样板）：`bizType=contract` 且 `bizId` 为合同 ID 时，
/// 审批通过将合同推进为 `active`，驳回保持草稿；均幂等（非草稿状态不重复改写）。
pub fn contract_approval_decided<'a>(pool: &'a PgPool, event: &'a OutboxEvent) -> OutboxFuture<'a> {
    Box::pin(async move {
        if event.payload.get("bizType").and_then(|v| v.as_str()) != Some("contract") {
            return Ok(());
        }
        let Some(biz_id) = event.payload.get("bizId").and_then(|v| v.as_str()) else {
            return Ok(());
        };
        let Ok(contract_id) = biz_id.parse::<uuid::Uuid>() else {
            return Ok(());
        };
        let target = if event.topic.ends_with(".approved") {
            "active"
        } else {
            "draft"
        };
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(event.tenant_id.to_string())
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE crm.contract SET status = $3, updated_at = now(), version = version + 1 \
             WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL AND status IN ('draft', 'approving')",
        )
        .bind(contract_id)
        .bind(event.tenant_id)
        .bind(target)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    })
}

inventory::submit! {
    OutboxHandlerRegistration { subscriber: "crm.contract_activation", topic: "workflow.request.approved", run: contract_approval_decided }
}

inventory::submit! {
    OutboxHandlerRegistration { subscriber: "crm.contract_activation", topic: "workflow.request.rejected", run: contract_approval_decided }
}
