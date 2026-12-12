//! 多级审批决议（F3）：当前步骤审批（用户/角色）、中间流转与终态、Outbox 事件。
//!
//! 规则：
//! - approve：当前步通过 → 最后一步则单据 approved，否则步号 +1 继续 pending；
//! - reject：当前步驳回 → 单据 rejected，后续步骤 skipped；
//! - cancel：仅发起人（或超级管理员）可撤回 → 单据 cancelled，后续步骤 skipped；
//! - 发起人自己不可审批自己发起的单据（超级管理员除外）；
//! - 每步决议同事务写决议历史（中间步 to_status=pending）并发 Outbox 事件。

use chrono::Utc;
use kernel::outbox::{OutboxEvent, OutboxFuture, OutboxHandlerRegistration};
use kernel::prelude::*;
use sqlx::FromRow;
use uuid::Uuid;

use crate::model::{DecideWorkflowRequest, WorkflowRequestVo};

#[derive(Debug, FromRow)]
struct StepRow {
    id: Uuid,
    name: String,
    approver_kind: String,
    approver_ref: Uuid,
    assignee_id: Option<Uuid>,
}

async fn actor_can_decide(
    tx: &mut TenantTx,
    user: &CurrentUser,
    step: &StepRow,
) -> Result<bool, AppError> {
    if user.is_super_admin() {
        return Ok(true);
    }
    match step.approver_kind.as_str() {
        "user" => Ok(step.assignee_id == Some(user.user_id) || step.approver_ref == user.user_id),
        "role" => {
            let has: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM sys.sys_user_role ur \
                 JOIN sys.sys_role r ON r.id = ur.role_id \
                 WHERE ur.user_id = $1 AND ur.role_id = $2 AND r.tenant_id = $3 AND r.deleted_at IS NULL)",
            )
            .bind(user.user_id)
            .bind(step.approver_ref)
            .bind(user.tenant_id)
            .fetch_one(&mut **tx)
            .await?;
            Ok(has)
        }
        _ => Ok(false),
    }
}

async fn record_history(
    tx: &mut TenantTx,
    user: &CurrentUser,
    item: &WorkflowRequestVo,
    to_status: &str,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO workflow.workflow_request_decision \
         (id, tenant_id, request_id, request_version, from_status, to_status, note, created_at, created_by) \
         VALUES ($1, $2, $3, $4, 'pending', $5, $6, COALESCE($7, now()), $8)",
    )
    .bind(Uuid::now_v7())
    .bind(user.tenant_id)
    .bind(item.id)
    .bind(item.version)
    .bind(to_status)
    .bind(&item.decision_note)
    .bind(item.decided_at)
    .bind(user.user_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// 执行多级决议（事务内）；成功返回更新后的单据（调用方提交事务并写审计日志）。
pub(crate) async fn decide_multi_step(
    user: &CurrentUser,
    tx: &mut TenantTx,
    current: WorkflowRequestVo,
    req: &DecideWorkflowRequest,
) -> ApiResult<WorkflowRequestVo> {
    let action = req.action.trim();
    if !matches!(action, "approve" | "reject" | "cancel") {
        return Err(AppError::Validation(
            "审批动作仅支持 approve / reject / cancel".into(),
        ));
    }
    let step_no = current.current_step_no.unwrap_or(1);
    let step: StepRow = sqlx::query_as(
        "SELECT id, name, approver_kind, approver_ref, assignee_id \
         FROM workflow.workflow_request_step \
         WHERE tenant_id = $1 AND request_id = $2 AND step_no = $3 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(user.tenant_id)
    .bind(current.id)
    .bind(step_no)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| AppError::Validation("审批步骤缺失".into()))?;

    let is_initiator = user.user_id == current.created_by;
    let is_super = user.is_super_admin();
    if action == "cancel" {
        if !is_initiator && !is_super {
            return Err(AppError::Forbidden);
        }
    } else {
        if is_initiator && !is_super {
            return Err(AppError::Forbidden);
        }
        if !actor_can_decide(tx, user, &step).await? {
            return Err(AppError::Forbidden);
        }
    }

    let note = req.note.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let now = Utc::now();
    let is_last = step_no >= current.total_steps;
    let (step_status, req_status, next_step_no, topic) = match action {
        "approve" if is_last => (
            "approved",
            "approved",
            current.current_step_no,
            "workflow.request.approved",
        ),
        "approve" => (
            "approved",
            "pending",
            Some(step_no + 1),
            "workflow.request.step_approved",
        ),
        "reject" => (
            "rejected",
            "rejected",
            current.current_step_no,
            "workflow.request.rejected",
        ),
        _ => (
            "cancelled",
            "cancelled",
            current.current_step_no,
            "workflow.request.cancelled",
        ),
    };

    sqlx::query(
        "UPDATE workflow.workflow_request_step SET status = $1, note = $2, decided_by = $3, \
         decided_at = $4, updated_at = now(), version = version + 1 WHERE id = $5",
    )
    .bind(step_status)
    .bind(note)
    .bind(user.user_id)
    .bind(now)
    .bind(step.id)
    .execute(&mut **tx)
    .await?;

    if action != "approve" || is_last {
        // 终态：后续步骤跳过
        sqlx::query(
            "UPDATE workflow.workflow_request_step SET status = 'skipped', updated_at = now(), \
             version = version + 1 \
             WHERE tenant_id = $1 AND request_id = $2 AND step_no > $3 AND status = 'pending'",
        )
        .bind(user.tenant_id)
        .bind(current.id)
        .bind(step_no)
        .execute(&mut **tx)
        .await?;
    }

    let updated: WorkflowRequestVo = sqlx::query_as(
        "UPDATE workflow.workflow_request w SET status = $3, current_step_no = $4, \
         decision_note = $5, decided_by = $6, decided_at = $7, version = w.version + 1 \
         WHERE w.id = $1 AND w.tenant_id = $2 AND w.deleted_at IS NULL AND w.status = 'pending' AND w.version = $8 \
         RETURNING w.id, w.code, w.title, w.biz_type, w.biz_id, w.status, w.amount_cents, \
                   w.remark, w.decision_note, w.decided_by, w.decided_at, \
                   w.created_by, w.created_at, w.version, w.flow_id, w.current_step_no, w.total_steps",
    )
    .bind(current.id)
    .bind(user.tenant_id)
    .bind(req_status)
    .bind(next_step_no)
    .bind(note)
    .bind(user.user_id)
    .bind(now)
    .bind(current.version)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(AppError::Conflict("审批单已变更，请刷新后再试".into()))?;

    record_history(tx, user, &updated, req_status).await?;
    kernel::outbox::record(
        tx,
        user.tenant_id,
        user.user_id,
        topic,
        Some("workflow_request"),
        Some(&updated.id.to_string()),
        serde_json::json!({
            "code": updated.code,
            "stepNo": step_no,
            "stepName": step.name,
            "status": updated.status,
            "decidedBy": user.user_id,
        }),
    )
    .await?;
    Ok(kernel::ApiResponse::new(updated))
}

/// Outbox 消费示例：把审批事件落一条审计事件日志（幂等键为事件 payload，不依赖外部状态）。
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
    OutboxHandlerRegistration { topic: "workflow.request.created", run: on_workflow_event }
}
inventory::submit! {
    OutboxHandlerRegistration { topic: "workflow.request.approved", run: on_workflow_event }
}
inventory::submit! {
    OutboxHandlerRegistration { topic: "workflow.request.rejected", run: on_workflow_event }
}
inventory::submit! {
    OutboxHandlerRegistration { topic: "workflow.request.cancelled", run: on_workflow_event }
}
inventory::submit! {
    OutboxHandlerRegistration { topic: "workflow.request.step_approved", run: on_workflow_event }
}
