//! 审批 Outbox 事件消费（审计事件日志）与主题注册。

use kernel::outbox::{OutboxEvent, OutboxFuture, OutboxHandlerRegistration};

/// Outbox 消费示例：把审批事件落一条审计事件日志。
pub fn on_workflow_event<'a>(pool: &'a sqlx::PgPool, event: &'a OutboxEvent) -> OutboxFuture<'a> {
    Box::pin(async move {
        kernel::audit::record_with_meta(
            pool,
            event.tenant_id,
            None,
            &format!("{}.event", event.topic),
            event
                .aggregate_type
                .as_deref()
                .unwrap_or("workflow_request"),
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
    OutboxHandlerRegistration { subscriber: "workflow.audit_log", topic: "workflow.request.created", run: on_workflow_event }
}
inventory::submit! {
    OutboxHandlerRegistration { subscriber: "workflow.audit_log", topic: "workflow.request.approved", run: on_workflow_event }
}
inventory::submit! {
    OutboxHandlerRegistration { subscriber: "workflow.audit_log", topic: "workflow.request.rejected", run: on_workflow_event }
}
inventory::submit! {
    OutboxHandlerRegistration { subscriber: "workflow.audit_log", topic: "workflow.request.cancelled", run: on_workflow_event }
}
inventory::submit! {
    OutboxHandlerRegistration { subscriber: "workflow.audit_log", topic: "workflow.request.step_approved", run: on_workflow_event }
}
inventory::submit! {
    OutboxHandlerRegistration { subscriber: "workflow.audit_log", topic: "workflow.request.countersign_progress", run: on_workflow_event }
}
inventory::submit! {
    OutboxHandlerRegistration { subscriber: "workflow.audit_log", topic: "workflow.request.step_transferred", run: on_workflow_event }
}
inventory::submit! {
    OutboxHandlerRegistration { subscriber: "workflow.audit_log", topic: "workflow.request.step_added", run: on_workflow_event }
}
