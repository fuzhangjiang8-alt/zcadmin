//! 加签（从 `decision_transfer` 拆出，控制单文件 ≤ 300 行）。

use kernel::prelude::*;
use uuid::Uuid;

use crate::decision_common::{
    fetch_step_vo, is_current_approver, load_current_step, load_request_for_update,
    user_exists_active,
};
use crate::model::{AddSignRequest, RequestStepVo};
use crate::perm;

/// 加签：在当前步之前/之后插入新步骤（单人，用户型）。
#[utoipa::path(
    post,
    path = "/api/workflow/requests/{id}/add-sign",
    tag = "workflow",
    params(("id" = Uuid, Path, description = "审批单 ID")),
    request_body = AddSignRequest,
    responses(
        (status = 200, description = "新增步骤", body = ApiResponse<RequestStepVo>),
        (status = 403, description = "无权加签"),
        (status = 404, description = "审批单不存在或不可见"),
        (status = 422, description = "参数无效")
    )
)]
pub(crate) async fn add_sign(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
    Json(req): Json<AddSignRequest>,
) -> ApiResult<RequestStepVo> {
    perm::require(&user, perm::REQUEST_APPROVE)?;
    let position = req
        .position
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("after_current");
    if !matches!(position, "after_current" | "before_current") {
        return Err(AppError::Validation(
            "position 只支持 after_current / before_current".into(),
        ));
    }
    if req.user_id.is_nil() {
        return Err(AppError::Validation("加签用户非法".into()));
    }
    let name = req
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("加签审批");
    if name.chars().count() > 128 {
        return Err(AppError::Validation("步骤名称最长 128 字符".into()));
    }
    let head = load_request_for_update(&mut tx, &user, id).await?;
    if head.status != "pending" {
        return Err(AppError::Validation("仅待审批状态可加签".into()));
    }
    let step_no = head
        .current_step_no
        .ok_or(AppError::Validation("无当前步骤".into()))?;
    let step = load_current_step(&mut tx, &user, id, step_no).await?;
    let is_initiator = user.user_id == head.created_by;
    if !is_initiator && !is_current_approver(&mut tx, &user, &step).await? {
        return Err(AppError::Forbidden);
    }
    if req.user_id == head.created_by {
        return Err(AppError::Validation("不可加签给发起人（职责分离）".into()));
    }
    if !user_exists_active(&mut tx, user.tenant_id, req.user_id).await? {
        return Err(AppError::Validation("加签用户不存在或已停用".into()));
    }

    let insert_at = if position == "before_current" {
        step_no
    } else {
        step_no + 1
    };
    // 两阶段移位避免唯一索引瞬时冲突（+1000 后回落 +1）。
    sqlx::query(
        "UPDATE workflow.workflow_request_step SET step_no = step_no + 1000 \
         WHERE tenant_id = $1 AND request_id = $2 AND step_no >= $3 AND deleted_at IS NULL",
    )
    .bind(user.tenant_id)
    .bind(id)
    .bind(insert_at)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE workflow.workflow_request_step SET step_no = step_no - 999 \
         WHERE tenant_id = $1 AND request_id = $2 AND step_no > 1000 AND deleted_at IS NULL",
    )
    .bind(user.tenant_id)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    let new_step_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO workflow.workflow_request_step \
         (id, tenant_id, request_id, step_no, name, approver_kind, approver_ref, assignee_id, sign_mode, created_by) \
         VALUES ($1, $2, $3, $4, $5, 'user', $6, $6, 'single', $7)",
    )
    .bind(new_step_id)
    .bind(user.tenant_id)
    .bind(id)
    .bind(insert_at)
    .bind(name)
    .bind(req.user_id)
    .bind(user.user_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE workflow.workflow_request SET total_steps = total_steps + 1, version = version + 1 \
         WHERE id = $1 AND tenant_id = $2",
    )
    .bind(id)
    .bind(user.tenant_id)
    .execute(&mut *tx)
    .await?;

    kernel::outbox::record(
        &mut tx,
        user.tenant_id,
        user.user_id,
        "workflow.request.step_added",
        Some("workflow_request"),
        Some(&id.to_string()),
        serde_json::json!({
            "code": head.code, "stepNo": insert_at, "position": position, "userId": req.user_id,
        }),
    )
    .await?;
    let vo = fetch_step_vo(&mut tx, user.tenant_id, new_step_id).await?;
    tx.commit().await?;
    kernel::audit::record_user(
        &state.db,
        &user,
        "workflow.request.add_sign",
        "workflow_request",
        Some(&id.to_string()),
        Some(
            serde_json::json!({ "stepNo": insert_at, "position": position, "userId": req.user_id }),
        ),
    )
    .await;
    Ok(ApiResponse::new(vo))
}
