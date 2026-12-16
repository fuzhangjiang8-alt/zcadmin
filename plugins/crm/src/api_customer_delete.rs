//! 客户软删（从 `api_customer_write` 拆出，控制单文件行数）：名下有商机/合同时拒绝删除。

use axum::extract::{Path, State};
use kernel::prelude::*;

use crate::api::scope_filter;

/// 删除客户（软删）。
#[utoipa::path(
    delete,
    path = "/api/crm/customers/{id}",
    tag = "crm",
    params(("id" = Uuid, Path, description = "客户 id")),
    responses((status = 200, description = "删除成功"))
)]
pub async fn delete(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> ApiResult<()> {
    crate::perm::require(&user, crate::perm::CUSTOMER_DELETE)?;
    crate::api::ensure_customer_visible(&mut tx, &user, id).await?;
    let blocked: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM crm.contract WHERE tenant_id = $1 AND customer_id = $2 AND deleted_at IS NULL)          OR EXISTS(SELECT 1 FROM crm.opportunity WHERE tenant_id = $1 AND customer_id = $2 AND deleted_at IS NULL)",
    )
    .bind(user.tenant_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if blocked {
        return Err(AppError::Conflict(
            "客户名下存在未删除的商机或合同，无法删除".into(),
        ));
    }
    let sql = format!(
        r#"
        UPDATE crm.customer c SET deleted_at = now(), updated_by = $3, version = c.version + 1
        WHERE c.id = $1 AND c.tenant_id = $2 AND c.deleted_at IS NULL
          {}
        "#,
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
        "crm.customer.deleted",
        Some("customer"),
        Some(&id.to_string()),
        serde_json::json!({ "id": id }),
    )
    .await?;
    tx.commit().await?;

    kernel::audit::record_user(
        &state.db,
        &user,
        "crm.customer.delete",
        "customer",
        Some(&id.to_string()),
        None,
    )
    .await;
    Ok(ApiResponse::new(()))
}
