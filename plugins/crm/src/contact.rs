//! 联系人（由 `cargo xtask gen` 生成）
//!
//! 生成后请在插件 `lib.rs` 中挂载（见生成命令的输出）。

#![allow(clippy::too_many_arguments)]
#![allow(unused_imports)]

use chrono::{DateTime, Utc};
use kernel::prelude::*;
use kernel::response::{Page, PageMeta, PageQuery};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use utoipa::ToSchema;

pub use crate::contact_read::{__path_detail, __path_list, detail, list};
pub use crate::contact_types::*;

/// 路由。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/contacts", get(list).post(create))
        .route("/contacts/{id}", get(detail).patch(update).delete(delete))
}

/// 创建。
#[utoipa::path(
    post,
    path = "/api/crm/contacts",
    tag = "crm",
    request_body = CreateContactRequest,
    responses((status = 200, description = "创建成功", body = ApiResponse<ContactVo>))
)]
pub async fn create(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Json(req): Json<CreateContactRequest>,
) -> ApiResult<ContactVo> {
    crate::perm::require(&user, crate::perm::CONTACT_ADD)?;
    crate::sensitive::reject_masked(req.phone.as_deref(), req.email.as_deref())?;
    // 父实体必须可见：否则可以把联系人挂到别部门/别租户的客户上（写侧 IDOR）
    crate::api::ensure_customer_visible(&mut tx, &user, req.customer_id).await?;
    let id = Uuid::now_v7();
    let sealed = crate::sensitive::seal_fields(
        &state.crypto,
        user.tenant_id,
        "contact",
        id,
        req.phone.as_deref(),
        req.email.as_deref(),
    )?;
    let sql = r#"
        INSERT INTO crm.contact
            (id, tenant_id, customer_id, name, phone_enc, email_enc, phone_blind, email_blind,
             is_primary, owner_id, dept_id, created_by)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $10)
        RETURNING id, customer_id, name, phone, phone_enc, phone_blind, email, email_enc, email_blind,
                  is_primary, owner_id, dept_id, created_at, updated_at
    "#;

    let vo = sqlx::query_as::<_, crate::sensitive::ContactRow>(sql)
        .bind(id)
        .bind(user.tenant_id)
        .bind(req.customer_id)
        .bind(req.name)
        .bind(&sealed.phone_enc)
        .bind(&sealed.email_enc)
        .bind(&sealed.phone_blind)
        .bind(&sealed.email_blind)
        .bind(req.is_primary)
        .bind(user.user_id)
        .bind(user.dept_id)
        .bind(user.user_id)
        .fetch_one(&mut *tx)
        .await?;

    tx.commit().await?;

    kernel::audit::record_user(
        &state.db,
        &user,
        "crm.contact.create",
        "contact",
        Some(&vo.id.to_string()),
        Some(serde_json::json!({ "name": vo.name })),
    )
    .await;
    Ok(ApiResponse::new(crate::sensitive::contact_from_row(
        &state.crypto,
        &user,
        vo,
    )?))
}

/// 更新。
#[utoipa::path(
    patch,
    path = "/api/crm/contacts/{id}",
    tag = "crm",
    params(("id" = Uuid, Path, description = "主键")),
    request_body = UpdateContactRequest,
    responses((status = 200, description = "更新后的记录", body = ApiResponse<ContactVo>))
)]
pub async fn update(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateContactRequest>,
) -> ApiResult<ContactVo> {
    crate::perm::require(&user, crate::perm::CONTACT_EDIT)?;
    crate::sensitive::reject_masked(req.phone.as_deref(), req.email.as_deref())?;
    if let Some(customer_id) = req.customer_id {
        crate::api::ensure_customer_visible(&mut tx, &user, customer_id).await?;
    }
    let before = kernel::audit::snapshot(&mut tx, "crm.contact", id, user.tenant_id).await?;
    let sealed = crate::sensitive::seal_fields(
        &state.crypto,
        user.tenant_id,
        "contact",
        id,
        req.phone.as_deref(),
        req.email.as_deref(),
    )?;
    let sql = r#"
        UPDATE crm.contact t SET
            customer_id = COALESCE($4, t.customer_id),
            name = COALESCE($5, t.name),
            phone_enc = COALESCE($6, t.phone_enc),
            phone_blind = COALESCE($7, t.phone_blind),
            email_enc = COALESCE($8, t.email_enc),
            email_blind = COALESCE($9, t.email_blind),
            phone = CASE WHEN $6 IS NOT NULL THEN NULL ELSE t.phone END,
            email = CASE WHEN $8 IS NOT NULL THEN NULL ELSE t.email END,
            is_primary = COALESCE($10, t.is_primary),
            updated_at = now(),
            updated_by = $3,
            version = t.version + 1
        WHERE t.id = $1 AND t.tenant_id = $2 AND t.deleted_at IS NULL

          AND (
                $11 LIKE '%all%'
             OR ($11 LIKE '%self%' AND t.owner_id = $12)
             OR ($11 LIKE '%dept%' AND t.dept_id = $13)
             OR ($11 LIKE '%custom%' AND t.dept_id IN (
                    SELECT rd.dept_id
                    FROM sys.sys_role_dept rd
                    JOIN sys.sys_user_role ur ON ur.role_id = rd.role_id
                    WHERE ur.user_id = $12
                      AND rd.tenant_id = current_setting('app.tenant_id')::uuid
                ))
OR ($11 LIKE '%child%' AND t.dept_id IN (
                    WITH RECURSIVE sub AS (
                        SELECT id FROM sys.sys_dept WHERE id = $13
                        UNION ALL
                        SELECT d.id FROM sys.sys_dept d JOIN sub ON d.parent_id = sub.id
                    )
                    SELECT id FROM sub
                ))
          )

          AND ($14::bigint IS NULL OR t.version = $14)
        RETURNING id, customer_id, name, phone, phone_enc, phone_blind, email, email_enc, email_blind,
                  is_primary, owner_id, dept_id, created_at, updated_at
    "#;

    let vo = sqlx::query_as::<_, crate::sensitive::ContactRow>(sql)
        .bind(id)
        .bind(user.tenant_id)
        .bind(user.user_id)
        .bind(req.customer_id)
        .bind(req.name)
        .bind(&sealed.phone_enc)
        .bind(&sealed.phone_blind)
        .bind(&sealed.email_enc)
        .bind(&sealed.email_blind)
        .bind(req.is_primary)
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .bind(req.expected_version)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| {
            if req.expected_version.is_some() && before.is_some() {
                AppError::Conflict("记录已变更，请刷新后重试".into())
            } else {
                AppError::NotFound
            }
        })?;

    let after = kernel::audit::snapshot(&mut tx, "crm.contact", id, user.tenant_id).await?;

    tx.commit().await?;

    kernel::audit::record_user(
        &state.db,
        &user,
        "crm.contact.update",
        "contact",
        Some(&vo.id.to_string()),
        Some(serde_json::json!({ "before": before, "after": after })),
    )
    .await;
    Ok(ApiResponse::new(crate::sensitive::contact_from_row(
        &state.crypto,
        &user,
        vo,
    )?))
}

/// 删除（软删）。
#[utoipa::path(
    delete,
    path = "/api/crm/contacts/{id}",
    tag = "crm",
    params(("id" = Uuid, Path, description = "主键")),
    responses((status = 200, description = "删除成功"))
)]
pub async fn delete(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> ApiResult<()> {
    crate::perm::require(&user, crate::perm::CONTACT_DELETE)?;
    let sql = r#"
        UPDATE crm.contact t
        SET deleted_at = now(), updated_by = $3, version = t.version + 1
        WHERE t.id = $1 AND t.tenant_id = $2 AND t.deleted_at IS NULL
        
          AND (
                $4 LIKE '%all%'
             OR ($4 LIKE '%self%' AND t.owner_id = $5)
             OR ($4 LIKE '%dept%' AND t.dept_id = $6)
             OR ($4 LIKE '%custom%' AND t.dept_id IN (
                    SELECT rd.dept_id
                    FROM sys.sys_role_dept rd
                    JOIN sys.sys_user_role ur ON ur.role_id = rd.role_id
                    WHERE ur.user_id = $5
                      AND rd.tenant_id = current_setting('app.tenant_id')::uuid
                ))
OR ($4 LIKE '%child%' AND t.dept_id IN (
                    WITH RECURSIVE sub AS (
                        SELECT id FROM sys.sys_dept WHERE id = $6
                        UNION ALL
                        SELECT d.id FROM sys.sys_dept d JOIN sub ON d.parent_id = sub.id
                    )
                    SELECT id FROM sub
                ))
          )

    "#;

    let affected = sqlx::query(sql)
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
    tx.commit().await?;

    kernel::audit::record_user(
        &state.db,
        &user,
        "crm.contact.delete",
        "contact",
        Some(&id.to_string()),
        None,
    )
    .await;
    Ok(ApiResponse::new(()))
}
