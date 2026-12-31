//! CRM 跟进记录查询接口。

use axum::extract::{Path, Query, State};
use kernel::prelude::*;

use crate::activity_repository;
use crate::activity_types::{ActivityQuery, ActivityVo};

/// 查询客户跟进时间线。
#[utoipa::path(
    get,
    path = "/api/crm/customers/{id}/activities",
    tag = "crm",
    params(
        ("id" = Uuid, Path, description = "客户 id"),
        ("limit" = Option<i64>, Query, description = "返回条数，默认 50，最大 100")
    ),
    responses((status = 200, description = "客户跟进时间线", body = ApiResponse<Vec<ActivityVo>>))
)]
pub async fn customer_activities(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
    Query(query): Query<ActivityQuery>,
) -> ApiResult<Vec<ActivityVo>> {
    crate::perm::require(&user, crate::perm::ACTIVITY_LIST)?;
    crate::api::ensure_customer_visible(&mut tx, &user, id).await?;
    let limit = query.limit.unwrap_or(50).clamp(1, 100);
    let rows = activity_repository::list_for_customer(&mut tx, &user, id, limit).await?;
    tx.commit().await?;
    Ok(ApiResponse::new(rows))
}
