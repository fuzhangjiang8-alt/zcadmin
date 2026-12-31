//! CRM 跟进记录写接口与提醒任务入口。

use axum::extract::{Path, State};
use kernel::prelude::*;

use crate::activity_repository;
use crate::activity_service;
use crate::activity_types::{ActivityVo, CompleteActivityRequest, CreateActivityRequest};

/// 跟进记录路由。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/activities", post(create))
        .route("/activities/{id}/complete", post(complete))
        .route("/activities/{id}", delete(remove))
}

/// 创建客户跟进记录。
#[utoipa::path(
    post,
    path = "/api/crm/activities",
    tag = "crm",
    request_body = CreateActivityRequest,
    responses((status = 200, description = "创建成功", body = ApiResponse<ActivityVo>))
)]
pub async fn create(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Json(req): Json<CreateActivityRequest>,
) -> ApiResult<ActivityVo> {
    crate::perm::require(&user, crate::perm::ACTIVITY_ADD)?;
    let row = activity_service::create(&mut tx, &user, &req).await?;
    tx.commit().await?;
    kernel::audit::record_user(
        &state.db,
        &user,
        "crm.activity.create",
        "activity",
        Some(&row.id.to_string()),
        Some(serde_json::json!({
            "customerId": row.customer_id,
            "activityType": row.activity_type,
            "nextActionAt": row.next_action_at,
            "idempotencyKey": req.idempotency_key,
        })),
    )
    .await;
    Ok(ApiResponse::new(row))
}

/// 完成下一次联系，重复调用保持幂等。
#[utoipa::path(
    post,
    path = "/api/crm/activities/{id}/complete",
    tag = "crm",
    params(("id" = Uuid, Path, description = "跟进记录 id")),
    request_body = CompleteActivityRequest,
    responses((status = 200, description = "已完成", body = ApiResponse<ActivityVo>))
)]
pub async fn complete(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
    Json(req): Json<CompleteActivityRequest>,
) -> ApiResult<ActivityVo> {
    crate::perm::require(&user, crate::perm::ACTIVITY_EDIT)?;
    let row = activity_service::complete(&mut tx, &user, id, req.expected_version).await?;
    tx.commit().await?;
    kernel::audit::record_user(
        &state.db,
        &user,
        "crm.activity.complete",
        "activity",
        Some(&id.to_string()),
        Some(serde_json::json!({ "version": row.version })),
    )
    .await;
    Ok(ApiResponse::new(row))
}

/// 软删除客户跟进记录。
#[utoipa::path(
    delete,
    path = "/api/crm/activities/{id}",
    tag = "crm",
    params(("id" = Uuid, Path, description = "跟进记录 id")),
    responses((status = 200, description = "删除成功"))
)]
pub async fn remove(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> ApiResult<()> {
    crate::perm::require(&user, crate::perm::ACTIVITY_DELETE)?;
    if !activity_repository::soft_delete(&mut tx, &user, id).await? {
        return Err(AppError::NotFound);
    }
    tx.commit().await?;
    kernel::audit::record_user(
        &state.db,
        &user,
        "crm.activity.delete",
        "activity",
        Some(&id.to_string()),
        None,
    )
    .await;
    Ok(ApiResponse::new(()))
}
