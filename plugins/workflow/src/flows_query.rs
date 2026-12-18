//! 审批流程查询接口（从 `flows` 拆出，控制单文件 ≤ 300 行）。

use axum::extract::{Path, State};
use axum::routing::get;
use axum::Router;
use kernel::prelude::*;
use sqlx::FromRow;
use uuid::Uuid;

use crate::model::{FlowStepInput, FlowStepVo, FlowVo, RequestStepVo};
use crate::perm;

/// 查询路由（挂载在 `/api/workflow` 下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/flows", get(list_flows))
        .route("/flows/{id}", get(get_flow))
        .route("/requests/{id}/steps", get(list_request_steps))
}

/// 流程定义行。
#[derive(Debug, FromRow)]
struct FlowRow {
    id: Uuid,
    code: String,
    name: String,
    biz_type: String,
    enabled: bool,
    version: i32,
}

pub(crate) async fn steps_of(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    flow_id: Uuid,
) -> Result<Vec<FlowStepVo>, AppError> {
    Ok(sqlx::query_as(
        "SELECT id, step_no, name, approver_kind, approver_ref, timeout_hours, \
                sign_mode, approver_user_ids, condition_min_amount_cents \
         FROM workflow.workflow_flow_step \
         WHERE tenant_id = $1 AND flow_id = $2 AND deleted_at IS NULL ORDER BY step_no",
    )
    .bind(tenant_id)
    .bind(flow_id)
    .fetch_all(&mut *conn)
    .await?)
}

fn to_vo(row: FlowRow, steps: Vec<FlowStepVo>) -> FlowVo {
    FlowVo {
        id: row.id,
        code: row.code,
        name: row.name,
        biz_type: row.biz_type,
        enabled: row.enabled,
        steps,
        version: row.version,
    }
}

/// 流程列表。
#[utoipa::path(
    get,
    path = "/api/workflow/flows",
    tag = "workflow",
    responses((status = 200, description = "流程列表", body = ApiResponse<Vec<FlowVo>>))
)]
pub async fn list_flows(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
) -> ApiResult<Vec<FlowVo>> {
    perm::require(&user, perm::REQUEST_LIST)?;
    let rows: Vec<FlowRow> = sqlx::query_as(
        "SELECT id, code, name, biz_type, enabled, version FROM workflow.workflow_flow \
         WHERE tenant_id = $1 AND deleted_at IS NULL ORDER BY code",
    )
    .bind(user.tenant_id)
    .fetch_all(&mut *tx)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let steps = steps_of(&mut tx, user.tenant_id, row.id).await?;
        out.push(to_vo(row, steps));
    }
    tx.commit().await?;
    Ok(ApiResponse::new(out))
}

pub(crate) async fn load_flow(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    id: Uuid,
) -> Result<FlowVo, AppError> {
    let row: Option<FlowRow> = sqlx::query_as(
        "SELECT id, code, name, biz_type, enabled, version FROM workflow.workflow_flow \
         WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL",
    )
    .bind(tenant_id)
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;
    let row = row.ok_or(AppError::NotFound)?;
    let steps = steps_of(conn, tenant_id, row.id).await?;
    Ok(to_vo(row, steps))
}

/// 流程详情。
#[utoipa::path(
    get,
    path = "/api/workflow/flows/{id}",
    tag = "workflow",
    params(("id" = Uuid, Path, description = "流程 ID")),
    responses((status = 200, description = "流程详情", body = ApiResponse<FlowVo>))
)]
pub async fn get_flow(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> ApiResult<FlowVo> {
    perm::require(&user, perm::REQUEST_LIST)?;
    let flow = load_flow(&mut tx, user.tenant_id, id).await?;
    tx.commit().await?;
    Ok(ApiResponse::new(flow))
}

pub(crate) async fn insert_steps(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    flow_id: Uuid,
    created_by: Uuid,
    steps: &[FlowStepInput],
) -> Result<(), AppError> {
    for step in steps {
        sqlx::query(
            "INSERT INTO workflow.workflow_flow_step \
             (id, tenant_id, flow_id, step_no, name, approver_kind, approver_ref, timeout_hours, \
              sign_mode, approver_user_ids, condition_min_amount_cents, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
        )
        .bind(Uuid::now_v7())
        .bind(tenant_id)
        .bind(flow_id)
        .bind(step.step_no)
        .bind(step.name.trim())
        .bind(&step.approver_kind)
        .bind(step.approver_ref)
        .bind(step.timeout_hours)
        .bind(&step.sign_mode)
        .bind(&step.approver_user_ids)
        .bind(step.condition_min_amount_cents)
        .bind(created_by)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// 单据步骤实例列表（详情页展示）。
#[utoipa::path(
    get,
    path = "/api/workflow/requests/{id}/steps",
    tag = "workflow",
    params(("id" = Uuid, Path, description = "审批单 ID")),
    responses((status = 200, description = "步骤列表", body = ApiResponse<Vec<RequestStepVo>>))
)]
pub async fn list_request_steps(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> ApiResult<Vec<RequestStepVo>> {
    perm::require(&user, perm::REQUEST_GET)?;
    // 与单据详情同一可见性口径：先确认单据可见（越权统一 404）。
    let visible: bool = sqlx::query_scalar(&format!(
        "SELECT EXISTS(SELECT 1 FROM workflow.workflow_request w \
             WHERE w.id = $1 AND w.tenant_id = $2 AND w.deleted_at IS NULL {})",
        crate::api::visible_sql("$3", "$4", "$5")
    ))
    .bind(id)
    .bind(user.tenant_id)
    .bind(&user.data_scope)
    .bind(user.user_id)
    .bind(user.dept_id)
    .fetch_one(&mut *tx)
    .await?;
    if !visible {
        return Err(AppError::NotFound);
    }
    let rows: Vec<RequestStepVo> = sqlx::query_as(
        "SELECT s.id, s.step_no, s.name, s.approver_kind, s.approver_ref, s.assignee_id, s.status, \
                s.note, s.decided_by, s.decided_at, s.due_at, s.sign_mode, \
                (SELECT count(*) FROM workflow.workflow_request_step_approval a \
                 WHERE a.step_id = s.id AND a.deleted_at IS NULL AND a.status = 'approved') AS approval_done, \
                (SELECT count(*) FROM workflow.workflow_request_step_approval a \
                 WHERE a.step_id = s.id AND a.deleted_at IS NULL) AS approval_total, \
                CASE WHEN s.approver_kind = 'user' THEN \
                    (SELECT COALESCE(u.display_name, u.username) FROM sys.sys_user u \
                     WHERE u.id = s.approver_ref) \
                ELSE \
                    (SELECT r.name FROM sys.sys_role r WHERE r.id = s.approver_ref) \
                END AS approver_name, \
                (SELECT COALESCE(u.display_name, u.username) FROM sys.sys_user u WHERE u.id = s.assignee_id) AS assignee_name, \
                (SELECT COALESCE(u.display_name, u.username) FROM sys.sys_user u WHERE u.id = s.decided_by) AS decided_by_name \
         FROM workflow.workflow_request_step s \
         WHERE s.tenant_id = $1 AND s.request_id = $2 AND s.deleted_at IS NULL ORDER BY s.step_no",
    )
    .bind(user.tenant_id)
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    // 会签/或签：补全每位审批人姓名与表态状态（single 步骤不落表态行，保持空集合）。
    #[derive(FromRow)]
    struct ApprovalRow {
        step_id: Uuid,
        user_id: Uuid,
        name: String,
        status: String,
    }
    let approvals: Vec<ApprovalRow> = sqlx::query_as(
        "SELECT a.step_id, a.user_id, COALESCE(u.display_name, u.username) AS name, a.status \
         FROM workflow.workflow_request_step_approval a \
         JOIN sys.sys_user u ON u.id = a.user_id \
         WHERE a.tenant_id = $1 AND a.request_id = $2 AND a.deleted_at IS NULL \
         ORDER BY a.step_no, a.user_id",
    )
    .bind(user.tenant_id)
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    let mut by_step: std::collections::HashMap<Uuid, Vec<crate::model::StepApproverVo>> =
        std::collections::HashMap::new();
    for a in approvals {
        by_step
            .entry(a.step_id)
            .or_default()
            .push(crate::model::StepApproverVo {
                user_id: a.user_id,
                name: a.name,
                status: a.status,
            });
    }
    let mut rows = rows;
    for row in &mut rows {
        if let Some(list) = by_step.remove(&row.id) {
            row.approvers = list;
        }
    }
    tx.commit().await?;
    Ok(ApiResponse::new(rows))
}
