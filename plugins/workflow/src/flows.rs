//! 审批流程定义 API（F3）：流程与步骤 CRUD + 发起时快照实例化。
//!
//! 边界：定义变更不影响已发起单据的步骤快照；快照在 `api::create_request` 同事务写入。

use axum::extract::{Path, State};
use axum::routing::{post, put};
use axum::Router;
use chrono::{DateTime, Utc};
use kernel::prelude::*;
use uuid::Uuid;

use crate::flows_query::insert_steps;
use crate::flows_query::load_flow;
use crate::model::{CreateFlowRequest, FlowStepVo, FlowVo};
use crate::perm;

/// 流程路由（挂载在 `/api/workflow` 下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/flows", post(create_flow))
        .route("/flows/{id}", put(update_flow))
        .merge(crate::flows_query::router())
}

/// 创建流程定义。
#[utoipa::path(
    post,
    path = "/api/workflow/flows",
    tag = "workflow",
    request_body = CreateFlowRequest,
    responses(
        (status = 200, description = "创建成功", body = ApiResponse<FlowVo>),
        (status = 409, description = "流程编码已存在"),
        (status = 422, description = "参数无效")
    )
)]
pub async fn create_flow(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Json(req): Json<CreateFlowRequest>,
) -> ApiResult<FlowVo> {
    perm::require(&user, perm::FLOW_MANAGE)?;
    req.validate()?;
    let id = Uuid::now_v7();
    let inserted = sqlx::query(
        "INSERT INTO workflow.workflow_flow (id, tenant_id, code, name, biz_type, enabled, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(id)
    .bind(user.tenant_id)
    .bind(req.code.trim())
    .bind(req.name.trim())
    .bind(req.biz_type.trim())
    .bind(req.enabled)
    .bind(user.user_id)
    .execute(&mut *tx)
    .await;
    match inserted {
        Ok(_) => {}
        Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("23505") => {
            return Err(AppError::Conflict("流程编码已存在".into()));
        }
        Err(e) => return Err(AppError::Database(e)),
    }
    insert_steps(&mut tx, user.tenant_id, id, user.user_id, &req.steps).await?;
    let flow = load_flow(&mut tx, user.tenant_id, id).await?;
    tx.commit().await?;
    kernel::audit::record_user(
        &state.db,
        &user,
        "workflow.flow.create",
        "workflow_flow",
        Some(&id.to_string()),
        Some(serde_json::json!({ "code": flow.code, "steps": flow.steps.len() })),
    )
    .await;
    Ok(ApiResponse::new(flow))
}

/// 更新流程定义（替换步骤；不影响已发起单据的快照）。
#[utoipa::path(
    put,
    path = "/api/workflow/flows/{id}",
    tag = "workflow",
    params(("id" = Uuid, Path, description = "流程 ID")),
    request_body = CreateFlowRequest,
    responses(
        (status = 200, description = "更新成功", body = ApiResponse<FlowVo>),
        (status = 404, description = "流程不存在"),
        (status = 422, description = "参数无效")
    )
)]
pub async fn update_flow(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
    Json(req): Json<CreateFlowRequest>,
) -> ApiResult<FlowVo> {
    perm::require(&user, perm::FLOW_MANAGE)?;
    req.validate()?;
    let affected = sqlx::query(
        "UPDATE workflow.workflow_flow SET code = $3, name = $4, biz_type = $5, enabled = $6, \
         updated_at = now(), version = version + 1 \
         WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL",
    )
    .bind(user.tenant_id)
    .bind(id)
    .bind(req.code.trim())
    .bind(req.name.trim())
    .bind(req.biz_type.trim())
    .bind(req.enabled)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if affected == 0 {
        return Err(AppError::NotFound);
    }
    sqlx::query(
        "UPDATE workflow.workflow_flow_step SET deleted_at = now(), version = version + 1 \
         WHERE tenant_id = $1 AND flow_id = $2 AND deleted_at IS NULL",
    )
    .bind(user.tenant_id)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    insert_steps(&mut tx, user.tenant_id, id, user.user_id, &req.steps).await?;
    let flow = load_flow(&mut tx, user.tenant_id, id).await?;
    tx.commit().await?;
    kernel::audit::record_user(
        &state.db,
        &user,
        "workflow.flow.update",
        "workflow_flow",
        Some(&id.to_string()),
        Some(serde_json::json!({ "code": flow.code, "steps": flow.steps.len() })),
    )
    .await;
    Ok(ApiResponse::new(flow))
}

/// 发起时加载并校验流程（须启用且 biz 匹配：精确匹配或流程为 general）。
pub(crate) async fn load_enabled_flow(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    flow_id: Uuid,
    biz_type: &str,
) -> Result<(FlowVo, Vec<FlowStepVo>), AppError> {
    let flow = load_flow(conn, tenant_id, flow_id).await?;
    if !flow.enabled {
        return Err(AppError::Validation("审批流程未启用".into()));
    }
    if flow.biz_type != "general" && flow.biz_type != biz_type {
        return Err(AppError::Validation("审批流程与业务类型不匹配".into()));
    }
    if flow.steps.is_empty() {
        return Err(AppError::Validation("审批流程没有步骤".into()));
    }
    let steps = flow.steps.clone();
    Ok((flow, steps))
}

/// 把流程步骤快照为请求步骤实例（同事务）。
pub(crate) async fn insert_request_steps(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    request_id: Uuid,
    created_by: Uuid,
    steps: &[FlowStepVo],
) -> Result<(), AppError> {
    let now = Utc::now();
    for step in steps {
        let assignee_id = if step.approver_kind == "user" {
            Some(step.approver_ref)
        } else {
            None
        };
        let due_at: Option<DateTime<Utc>> = step
            .timeout_hours
            .map(|h| now + chrono::Duration::hours(i64::from(h)));
        sqlx::query(
            "INSERT INTO workflow.workflow_request_step \
             (id, tenant_id, request_id, step_no, name, approver_kind, approver_ref, assignee_id, due_at, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(Uuid::now_v7())
        .bind(tenant_id)
        .bind(request_id)
        .bind(step.step_no)
        .bind(&step.name)
        .bind(&step.approver_kind)
        .bind(step.approver_ref)
        .bind(assignee_id)
        .bind(due_at)
        .bind(created_by)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}
