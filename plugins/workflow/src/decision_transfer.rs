//! 审批步骤转交与加签（F3 补全）：当前审批人移交、插入加签步骤。
//!
//! 规则：转交只能由当前步审批人本人（或超管）发起，受让人不可为发起人；
//! 加签可由发起人、当前步审批人或超管发起，插入位置 before/after 当前步（缺省 after）。

use kernel::prelude::*;
use uuid::Uuid;

use crate::decision_common::{
    fetch_step_vo, is_current_approver, load_current_step, load_request_for_update,
    user_exists_active,
};
use crate::model::{RequestStepVo, TransferStepRequest};
use crate::perm;

/// 转交当前步骤给另一用户。
#[utoipa::path(
    post,
    path = "/api/workflow/requests/{id}/steps/{stepId}/transfer",
    tag = "workflow",
    params(
        ("id" = Uuid, Path, description = "审批单 ID"),
        ("stepId" = Uuid, Path, description = "步骤实例 ID（须为当前步）")
    ),
    request_body = TransferStepRequest,
    responses(
        (status = 200, description = "转交后的步骤", body = ApiResponse<RequestStepVo>),
        (status = 403, description = "无权转交"),
        (status = 404, description = "审批单不存在或不可见"),
        (status = 422, description = "参数无效或非当前步")
    )
)]
pub(crate) async fn transfer_step(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path((id, step_id)): Path<(Uuid, Uuid)>,
    Json(req): Json<TransferStepRequest>,
) -> ApiResult<RequestStepVo> {
    perm::require(&user, perm::REQUEST_APPROVE)?;
    if req.to_user_id.is_nil() || req.to_user_id == user.user_id {
        return Err(AppError::Validation("受让人非法（不可转给自己）".into()));
    }
    if let Some(note) = &req.note {
        if note.chars().count() > 500 {
            return Err(AppError::Validation("转交说明最长 500 字符".into()));
        }
    }
    let head = load_request_for_update(&mut tx, &user, id).await?;
    if head.status != "pending" {
        return Err(AppError::Validation("仅待审批状态可转交".into()));
    }
    let step_no = head
        .current_step_no
        .ok_or(AppError::Validation("无当前步骤".into()))?;
    let step = load_current_step(&mut tx, &user, id, step_no).await?;
    if step.id != step_id {
        return Err(AppError::Validation("只能转交当前步骤".into()));
    }
    if !is_current_approver(&mut tx, &user, &step).await? {
        return Err(AppError::Forbidden);
    }
    if req.to_user_id == head.created_by {
        return Err(AppError::Validation("不可转交给发起人（职责分离）".into()));
    }
    if !user_exists_active(&mut tx, user.tenant_id, req.to_user_id).await? {
        return Err(AppError::Validation("受让用户不存在或已停用".into()));
    }

    if matches!(step.sign_mode.as_str(), "any" | "all") {
        let already: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM workflow.workflow_request_step_approval \
             WHERE step_id = $1 AND user_id = $2 AND deleted_at IS NULL)",
        )
        .bind(step.id)
        .bind(req.to_user_id)
        .fetch_one(&mut *tx)
        .await?;
        if already {
            return Err(AppError::Validation("受让人已在本步审批人之列".into()));
        }
        let affected = sqlx::query(
            "UPDATE workflow.workflow_request_step_approval SET user_id = $1, updated_at = now(), \
             version = version + 1 \
             WHERE step_id = $2 AND user_id = $3 AND status = 'pending' AND deleted_at IS NULL",
        )
        .bind(req.to_user_id)
        .bind(step.id)
        .bind(user.user_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if affected == 0 {
            // 超管无预置行时补建受让人行。
            sqlx::query(
                "INSERT INTO workflow.workflow_request_step_approval \
                 (id, tenant_id, request_id, step_id, step_no, user_id, created_by) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7)",
            )
            .bind(Uuid::now_v7())
            .bind(user.tenant_id)
            .bind(id)
            .bind(step.id)
            .bind(step_no)
            .bind(req.to_user_id)
            .bind(user.user_id)
            .execute(&mut *tx)
            .await?;
        }
    } else {
        sqlx::query(
            "UPDATE workflow.workflow_request_step SET assignee_id = $1, updated_at = now(), \
             version = version + 1 WHERE id = $2",
        )
        .bind(req.to_user_id)
        .bind(step.id)
        .execute(&mut *tx)
        .await?;
    }

    // 转交也改变当前动作归属，旧的决议弹窗必须按版本冲突处理。
    sqlx::query("UPDATE workflow.workflow_request SET version = version + 1 WHERE id = $1 AND tenant_id = $2")
        .bind(id).bind(user.tenant_id).execute(&mut *tx).await?;

    kernel::outbox::record(
        &mut tx,
        user.tenant_id,
        user.user_id,
        "workflow.request.step_transferred",
        Some("workflow_request"),
        Some(&id.to_string()),
        serde_json::json!({
            "code": head.code, "stepNo": step_no, "fromUserId": user.user_id,
            "toUserId": req.to_user_id, "note": req.note,
        }),
    )
    .await?;
    let vo = fetch_step_vo(&mut tx, user.tenant_id, step.id).await?;
    tx.commit().await?;
    kernel::audit::record_user(
        &state.db,
        &user,
        "workflow.request.transfer",
        "workflow_request",
        Some(&id.to_string()),
        Some(serde_json::json!({ "stepNo": step_no, "toUserId": req.to_user_id })),
    )
    .await;
    Ok(ApiResponse::new(vo))
}
