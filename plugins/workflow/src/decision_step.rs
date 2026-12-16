//! 多级审批决议（F3）：当前步骤审批（用户/角色/会签/或签）、中间流转与终态、Outbox 事件。
//!
//! 规则：
//! - approve：当前步完成 → 有下一步 pending 则继续流转，否则单据 approved；
//! - reject：任一审批人驳回 → 单据 rejected，后续步骤 skipped；cancel 仅发起人/超管。
//! - 发起人不可自审（超级管理员除外）；
//! - 会签(all)：每位审批人逐个表态，全部通过才完成本步（中间态发 countersign_progress 事件）；
//! - 或签(any)：任一通过即完成本步。

use chrono::Utc;
use kernel::prelude::*;
use sqlx::FromRow;
use uuid::Uuid;

use crate::decision_common::record_history;
use crate::model::{DecideWorkflowRequest, WorkflowRequestVo};

#[derive(Debug, FromRow)]
struct StepRow {
    id: Uuid,
    name: String,
    approver_kind: String,
    approver_ref: Uuid,
    assignee_id: Option<Uuid>,
    sign_mode: String,
}

async fn actor_can_decide_single(
    tx: &mut TenantTx,
    user: &CurrentUser,
    step: &StepRow,
) -> Result<bool, AppError> {
    if user.is_super_admin() {
        return Ok(true);
    }
    // 指派人优先：user 型初始 assignee=approver_ref；转交后 assignee 为受让人且唯一有效。
    if let Some(assignee) = step.assignee_id {
        return Ok(assignee == user.user_id);
    }
    match step.approver_kind.as_str() {
        "user" => Ok(step.approver_ref == user.user_id),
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

/// 记录本人审批行（会签/或签）；超级管理员无预置行时补建。
async fn record_approval(
    tx: &mut TenantTx,
    user: &CurrentUser,
    current: &WorkflowRequestVo,
    step: &StepRow,
    new_status: &str,
    note: Option<&str>,
    now: chrono::DateTime<Utc>,
) -> Result<(), AppError> {
    let affected = sqlx::query(
        "UPDATE workflow.workflow_request_step_approval SET status = $1, note = $2, decided_at = $3, \
         updated_at = now(), version = version + 1 \
         WHERE step_id = $4 AND user_id = $5 AND status = 'pending' AND deleted_at IS NULL",
    )
    .bind(new_status)
    .bind(note)
    .bind(now)
    .bind(step.id)
    .bind(user.user_id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if affected == 0 && user.is_super_admin() {
        sqlx::query(
            "INSERT INTO workflow.workflow_request_step_approval \
             (id, tenant_id, request_id, step_id, step_no, user_id, status, note, decided_at, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $6) \
             ON CONFLICT (step_id, user_id) WHERE deleted_at IS NULL DO NOTHING",
        )
        .bind(Uuid::now_v7())
        .bind(user.tenant_id)
        .bind(current.id)
        .bind(step.id)
        .bind(current.current_step_no.unwrap_or(1))
        .bind(user.user_id)
        .bind(new_status)
        .bind(note)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    }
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
        "SELECT id, name, approver_kind, approver_ref, assignee_id, sign_mode \
         FROM workflow.workflow_request_step \
         WHERE tenant_id = $1 AND request_id = $2 AND step_no = $3 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(user.tenant_id)
    .bind(current.id)
    .bind(step_no)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| AppError::Validation("审批步骤缺失".into()))?;

    let multi = matches!(step.sign_mode.as_str(), "any" | "all");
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
        if multi {
            if !is_super {
                let has_pending: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM workflow.workflow_request_step_approval \
                     WHERE step_id = $1 AND user_id = $2 AND status = 'pending' AND deleted_at IS NULL)",
                )
                .bind(step.id)
                .bind(user.user_id)
                .fetch_one(&mut **tx)
                .await?;
                if !has_pending {
                    return Err(AppError::Forbidden);
                }
            }
        } else if !actor_can_decide_single(tx, user, &step).await? {
            return Err(AppError::Forbidden);
        }
    }

    let note = req.note.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let now = Utc::now();

    // 会签/或签：先落本人审批行，再判定本步是否完成。
    let mut step_completed = true;
    if multi && action != "cancel" {
        let row_status = if action == "approve" {
            "approved"
        } else {
            "rejected"
        };
        record_approval(tx, user, &current, &step, row_status, note, now).await?;
        if action == "approve" && step.sign_mode == "all" {
            let pending_left: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM workflow.workflow_request_step_approval \
                 WHERE step_id = $1 AND status = 'pending' AND deleted_at IS NULL",
            )
            .bind(step.id)
            .fetch_one(&mut **tx)
            .await?;
            step_completed = pending_left == 0;
        }
    }

    // 下一待处理步骤（跳过金额条件已置 skipped 的步骤）。
    let next_pending: Option<i32> = sqlx::query_scalar(
        "SELECT min(step_no) FROM workflow.workflow_request_step \
         WHERE tenant_id = $1 AND request_id = $2 AND step_no > $3 AND status = 'pending' AND deleted_at IS NULL",
    )
    .bind(user.tenant_id)
    .bind(current.id)
    .bind(step_no)
    .fetch_one(&mut **tx)
    .await?;

    let terminal_approved = action == "approve" && step_completed && next_pending.is_none();
    let (step_status, req_status, next_step_no, topic): (&str, &str, Option<i32>, &str) =
        if !step_completed {
            (
                "pending",
                "pending",
                Some(step_no),
                "workflow.request.countersign_progress",
            )
        } else {
            match action {
                "approve" if terminal_approved => (
                    "approved",
                    "approved",
                    current.current_step_no,
                    "workflow.request.approved",
                ),
                "approve" => (
                    "approved",
                    "pending",
                    next_pending,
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
            }
        };

    if step_completed {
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

        if action != "approve" || terminal_approved {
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
            "bizType": updated.biz_type, "bizId": updated.biz_id, "amountCents": updated.amount_cents,
            "stepNo": step_no, "stepName": step.name,
            "signMode": step.sign_mode,
            "status": updated.status,
            "decidedBy": user.user_id,
        }),
    )
    .await?;
    Ok(kernel::ApiResponse::new(updated))
}
