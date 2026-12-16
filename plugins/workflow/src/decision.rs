//! 审批决议接口，数据范围、版本和当前状态需同时满足。

use crate::api::{scope_sql, visible_sql};
use crate::model::{resolve_target_status, DecideWorkflowRequest, WorkflowRequestVo};
use crate::perm;
use kernel::prelude::*;

/// 审批决议（通过 / 驳回 / 撤回）。
#[utoipa::path(
    post,
    path = "/api/workflow/requests/{id}/decide",
    tag = "workflow",
    params(("id" = Uuid, Path, description = "审批单 ID")),
    request_body = DecideWorkflowRequest,
    responses(
        (status = 200, description = "状态流转后的审批单", body = ApiResponse<WorkflowRequestVo>),
        (status = 404, description = "审批单不存在或不可见"),
        (status = 409, description = "审批单版本过期"),
        (status = 422, description = "参数无效或审批单已处于终态")
    )
)]
pub(crate) async fn decide_request(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
    Json(req): Json<DecideWorkflowRequest>,
) -> ApiResult<WorkflowRequestVo> {
    perm::require(&user, perm::REQUEST_APPROVE)?;
    let target_status = resolve_target_status(&req.action)?;
    if let Some(note) = &req.note {
        if note.chars().count() > 500 {
            return Err(AppError::Validation("审批意见最长 500 字符".into()));
        }
    }

    // 多级流程先行分流：锁定单据行后按当前步骤决议（见 decision_step）。
    {
        let current_sql = format!(
            "SELECT w.id, w.code, w.title, w.biz_type, w.biz_id, w.status, w.amount_cents, \
                    w.remark, w.decision_note, w.decided_by, w.decided_at, \
                    w.created_by, w.created_at, w.version, w.flow_id, w.current_step_no, w.total_steps \
             FROM workflow.workflow_request w \
             WHERE w.id = $1 AND w.tenant_id = $2 AND w.deleted_at IS NULL {} FOR UPDATE",
            visible_sql("$3", "$4", "$5")
        );
        let current: Option<WorkflowRequestVo> = sqlx::query_as(&current_sql)
            .bind(id)
            .bind(user.tenant_id)
            .bind(&user.data_scope)
            .bind(user.user_id)
            .bind(user.dept_id)
            .fetch_optional(&mut *tx)
            .await?;
        if let Some(current) = current {
            if req.expected_version.is_some_and(|v| v != current.version) {
                return Err(AppError::Conflict("审批单已变更，请刷新后再试".into()));
            }
            if current.status != "pending" {
                return Err(AppError::Validation("仅待审批状态可操作".into()));
            }
            if current.total_steps > 0 {
                let item =
                    crate::decision_step::decide_multi_step(&user, &mut tx, current, &req).await?;
                tx.commit().await?;
                kernel::audit::record_user(
                    &state.db,
                    &user,
                    "workflow.request.decide",
                    "workflow_request",
                    Some(&item.data.id.to_string()),
                    Some(serde_json::json!({
                        "action": req.action, "status": item.data.status,
                        "version": item.data.version, "stepNo": item.data.current_step_no,
                    })),
                )
                .await;
                notify_initiator(&state, &user, &item.data).await;
                return Ok(item);
            }
        }
    }

    let sql = format!(
        r#"
        UPDATE workflow.workflow_request w
        SET status = $3,
            decision_note = $4,
            decided_by = $5,
            decided_at = now(),
            version = w.version + 1
        WHERE w.id = $1 AND w.tenant_id = $2 AND w.deleted_at IS NULL AND w.status = 'pending'
          AND ($9::integer IS NULL OR w.version = $9)
          {}
        RETURNING w.id, w.code, w.title, w.biz_type, w.biz_id, w.status, w.amount_cents,
                  w.remark, w.decision_note, w.decided_by, w.decided_at,
                  w.created_by, w.created_at, w.version, w.flow_id, w.current_step_no, w.total_steps
        "#,
        scope_sql("$6", "$7", "$8")
    );
    let updated = sqlx::query_as::<_, WorkflowRequestVo>(&sql)
        .bind(id)
        .bind(user.tenant_id)
        .bind(target_status)
        .bind(req.note.as_deref().map(str::trim).filter(|s| !s.is_empty()))
        .bind(user.user_id)
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .bind(req.expected_version)
        .fetch_optional(&mut *tx)
        .await?;

    let Some(item) = updated else {
        return Err(unapplied_decision(&mut tx, &user, id, req.expected_version).await?);
    };

    record_decision(&mut tx, &user, &item).await?;
    // 单级终态决议同样发布 Outbox 事件，供 CRM 合同激活等订阅者消费（与多级路径对齐）。
    let topic = match item.status.as_str() {
        "approved" => "workflow.request.approved",
        "rejected" => "workflow.request.rejected",
        _ => "workflow.request.cancelled",
    };
    kernel::outbox::record(
        &mut tx,
        user.tenant_id,
        user.user_id,
        topic,
        Some("workflow_request"),
        Some(&item.id.to_string()),
        serde_json::json!({
            "code": item.code, "bizType": item.biz_type, "bizId": item.biz_id,
            "amountCents": item.amount_cents, "status": item.status, "decidedBy": user.user_id,
        }),
    )
    .await?;
    tx.commit().await?;
    kernel::audit::record_user(
        &state.db,
        &user,
        "workflow.request.decide",
        "workflow_request",
        Some(&item.id.to_string()),
        Some(serde_json::json!({ "action": req.action, "status": item.status, "version": item.version })),
    )
    .await;
    notify_initiator(&state, &user, &item).await;
    Ok(ApiResponse::new(item))
}

/// 终态决议后通知发起人（提交后 best-effort 入队；入队失败只告警不回滚审批）。
async fn notify_initiator(state: &AppState, user: &CurrentUser, item: &WorkflowRequestVo) {
    if item.created_by == user.user_id
        || !matches!(item.status.as_str(), "approved" | "rejected" | "cancelled")
    {
        return;
    }
    let outcome = match item.status.as_str() {
        "approved" => "已通过",
        "rejected" => "已被驳回",
        _ => "已撤回",
    };
    if let Err(e) = kernel::notify::enqueue(
        &state.db,
        user.tenant_id,
        item.created_by,
        "workflow.decided",
        &format!("审批{}: {}", outcome, item.title),
        &format!("您的审批单《{}》{}。", item.title, outcome),
        serde_json::json!({ "requestId": item.id, "code": item.code, "status": item.status }),
        user.user_id,
    )
    .await
    {
        // best-effort：入队失败不回滚已提交审批（站内通知为增强项，审计已留痕）。
        let _ = e;
    }
}

/// 在状态更新事务内记录决议，历史写入失败时回滚审批状态。
async fn record_decision(
    tx: &mut TenantTx,
    user: &CurrentUser,
    item: &WorkflowRequestVo,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO workflow.workflow_request_decision
         (id, tenant_id, request_id, request_version, from_status, to_status, note, created_at, created_by)
         VALUES ($1, $2, $3, $4, 'pending', $5, $6, COALESCE($7, now()), $8)",
    )
    .bind(Uuid::now_v7())
    .bind(user.tenant_id)
    .bind(item.id)
    .bind(item.version)
    .bind(&item.status)
    .bind(&item.decision_note)
    .bind(item.decided_at)
    .bind(user.user_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// 条件更新未命中后重新查询可见记录，区分过期版本、终态与资源不存在。
async fn unapplied_decision(
    tx: &mut TenantTx,
    user: &CurrentUser,
    id: Uuid,
    expected_version: Option<i32>,
) -> Result<AppError, AppError> {
    let sql = format!(
        "SELECT w.version FROM workflow.workflow_request w
         WHERE w.id = $1 AND w.tenant_id = $2 AND w.deleted_at IS NULL {}",
        visible_sql("$3", "$4", "$5")
    );
    let version = sqlx::query_scalar::<_, i32>(&sql)
        .bind(id)
        .bind(user.tenant_id)
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .fetch_optional(&mut **tx)
        .await?;
    Ok(match version {
        None => AppError::NotFound,
        Some(actual) if expected_version.is_some_and(|expected| actual != expected) => {
            AppError::Conflict("审批单已变更，请刷新后再试".into())
        }
        Some(_) => AppError::Validation("仅待审批状态可操作".into()),
    })
}
