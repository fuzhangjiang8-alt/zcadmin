//! 客户负责人转移与公海池认领/释放（P1-5）。
//!
//! - 转移：批量改 owner（目标用户须为本租户活跃用户），可选级联未终态商机负责人；
//! - 释放：置 `is_public=true` 进入公海（owner 保留原负责人，仅作标记）；
//! - 认领：公海客户改归认领人并退出公海，重复认领返回 409。
//!
//! 写路径保留数据范围过滤（释放/转移）或公海可见性（认领），并写审计 + Outbox。

use axum::extract::{Path, State};
use kernel::prelude::*;
use serde::Deserialize;

use crate::api::scope_filter;

/// 负责人转移请求。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TransferCustomersRequest {
    /// 客户 id 列表（1~200）。
    pub customer_ids: Vec<Uuid>,
    /// 目标负责人用户 id。
    pub to_user_id: Uuid,
    /// 是否级联转移未终态（非 won/lost）商机负责人。
    #[serde(default)]
    pub cascade_opportunities: Option<bool>,
}

/// 目标用户部门（无部门返回 None）；用户不存在返回 404。
async fn target_dept(
    tx: &mut TenantTx,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<Option<Uuid>, AppError> {
    let row: Option<(Option<Uuid>,)> = sqlx::query_as(
        "SELECT dept_id FROM sys.sys_user WHERE id = $1 AND tenant_id = $2 AND status = 'active' AND deleted_at IS NULL",
    )
    .bind(user_id)
    .bind(tenant_id)
    .fetch_optional(&mut **tx)
    .await?;
    row.map(|(d,)| d).ok_or(AppError::NotFound)
}

/// 批量转移客户负责人。
#[utoipa::path(
    post,
    path = "/api/crm/customers/transfer",
    tag = "crm",
    request_body = TransferCustomersRequest,
    responses((status = 200, description = "转移完成数", body = ApiResponse<i64>))
)]
pub async fn transfer(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Json(req): Json<TransferCustomersRequest>,
) -> ApiResult<i64> {
    crate::perm::require(&user, crate::perm::CUSTOMER_EDIT)?;
    if req.customer_ids.is_empty() || req.customer_ids.len() > 200 {
        return Err(AppError::Validation("customerIds 数量须为 1~200".into()));
    }
    let target_dept = target_dept(&mut tx, user.tenant_id, req.to_user_id).await?;
    let mut transferred: i64 = 0;
    for cid in &req.customer_ids {
        let prev: Option<(Uuid,)> = sqlx::query_as(
            "SELECT owner_id FROM crm.customer WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL",
        )
        .bind(cid)
        .bind(user.tenant_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((from_owner,)) = prev else { continue };
        let sql = format!(
            "UPDATE crm.customer c SET owner_id = $3, dept_id = $4, is_public = false, \
             updated_at = now(), updated_by = $5, version = c.version + 1 \
             WHERE c.id = $1 AND c.tenant_id = $2 AND c.deleted_at IS NULL {}",
            scope_filter("$6", "$7", "$8")
        );
        let affected = sqlx::query(&sql)
            .bind(cid)
            .bind(user.tenant_id)
            .bind(req.to_user_id)
            .bind(target_dept)
            .bind(user.user_id)
            .bind(&user.data_scope)
            .bind(user.user_id)
            .bind(user.dept_id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if affected == 0 {
            continue;
        }
        transferred += 1;
        if req.cascade_opportunities == Some(true) {
            sqlx::query(
                "UPDATE crm.opportunity SET owner_id = $3, updated_at = now(), version = version + 1 \
                 WHERE tenant_id = $1 AND customer_id = $2 AND deleted_at IS NULL AND stage NOT IN ('won', 'lost')",
            )
            .bind(user.tenant_id)
            .bind(cid)
            .bind(req.to_user_id)
            .execute(&mut *tx)
            .await?;
        }
        kernel::outbox::record(
            &mut tx,
            user.tenant_id,
            user.user_id,
            "crm.customer.transferred",
            Some("customer"),
            Some(&cid.to_string()),
            serde_json::json!({ "fromOwnerId": from_owner, "toOwnerId": req.to_user_id }),
        )
        .await?;
    }
    tx.commit().await?;
    kernel::audit::record_user(
        &state.db,
        &user,
        "crm.customer.transfer",
        "customer",
        None,
        Some(serde_json::json!({ "count": transferred, "toUserId": req.to_user_id })),
    )
    .await;
    Ok(ApiResponse::new(transferred))
}

/// 释放到公海池。
#[utoipa::path(
    post, path = "/api/crm/customers/{id}/release", tag = "crm",
    params(("id" = Uuid, Path, description = "客户 ID")),
    responses((status = 200, description = "已释放到公海池"))
)]
pub async fn release(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> ApiResult<()> {
    crate::perm::require(&user, crate::perm::CUSTOMER_EDIT)?;
    let sql = format!(
        "UPDATE crm.customer c SET is_public = true, updated_at = now(), updated_by = $3, version = c.version + 1 \
         WHERE c.id = $1 AND c.tenant_id = $2 AND c.deleted_at IS NULL {}",
        scope_filter("$4", "$5", "$6")
    );
    let affected = sqlx::query(&sql)
        .bind(id)
        .bind(user.tenant_id)
        .bind(user.user_id)
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if affected == 0 {
        return Err(AppError::NotFound);
    }
    kernel::outbox::record(
        &mut tx,
        user.tenant_id,
        user.user_id,
        "crm.customer.released",
        Some("customer"),
        Some(&id.to_string()),
        serde_json::json!({ "id": id }),
    )
    .await?;
    tx.commit().await?;
    kernel::audit::record_user(
        &state.db,
        &user,
        "crm.customer.release",
        "customer",
        Some(&id.to_string()),
        None,
    )
    .await;
    Ok(ApiResponse::new(()))
}

/// 认领公海客户（改归当前用户；已被认领返回 409）。
#[utoipa::path(
    post, path = "/api/crm/customers/{id}/claim", tag = "crm",
    params(("id" = Uuid, Path, description = "客户 ID")),
    responses((status = 200, description = "认领成功"), (status = 409, description = "已被认领或不在公海池"))
)]
pub async fn claim(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> ApiResult<()> {
    crate::perm::require(&user, crate::perm::CUSTOMER_EDIT)?;
    let affected = sqlx::query(
        "UPDATE crm.customer SET owner_id = $3, dept_id = $4, is_public = false, \
         updated_at = now(), updated_by = $3, version = version + 1 \
         WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL AND is_public",
    )
    .bind(id)
    .bind(user.tenant_id)
    .bind(user.user_id)
    .bind(user.dept_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if affected == 0 {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM crm.customer WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL)",
        )
        .bind(id)
        .bind(user.tenant_id)
        .fetch_one(&mut *tx)
        .await?;
        return Err(if exists {
            AppError::Conflict("客户已被认领或不在公海池".into())
        } else {
            AppError::NotFound
        });
    }
    kernel::outbox::record(
        &mut tx,
        user.tenant_id,
        user.user_id,
        "crm.customer.claimed",
        Some("customer"),
        Some(&id.to_string()),
        serde_json::json!({ "id": id, "ownerId": user.user_id }),
    )
    .await?;
    tx.commit().await?;
    kernel::audit::record_user(
        &state.db,
        &user,
        "crm.customer.claim",
        "customer",
        Some(&id.to_string()),
        None,
    )
    .await;
    Ok(ApiResponse::new(()))
}
