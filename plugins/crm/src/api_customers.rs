//! CRM 客户查询：列表与详情。
//!
//! 边界：客户写操作在 `api_customer_write`；关联查询在 `api_relations`。
//! 关键约束：列表与详情都按数据权限过滤。

use axum::extract::{Path, Query, State};
use kernel::prelude::*;
use kernel::response::{Page, PageMeta};

use crate::api::scope_filter;
use crate::model::{CustomerQuery, CustomerVo};

/// 客户列表。
#[utoipa::path(
    get,
    path = "/api/crm/customers",
    tag = "crm",
    params(
        ("page" = Option<u64>, Query, description = "页码，从 1 开始"),
        ("size" = Option<u64>, Query, description = "每页条数，最大 200"),
        ("keyword" = Option<String>, Query, description = "编码或名称模糊匹配"),
        ("level" = Option<String>, Query, description = "客户等级"),
        ("status" = Option<String>, Query, description = "生命周期状态"),
        ("source" = Option<String>, Query, description = "客户来源"),
        ("industry" = Option<String>, Query, description = "所属行业"),
        ("publicOnly" = Option<bool>, Query, description = "true 时仅看公海池客户")
    ),
    responses((status = 200, description = "客户分页列表", body = ApiResponse<Page<CustomerVo>>))
)]
pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Query(q): Query<CustomerQuery>,
) -> ApiResult<Page<CustomerVo>> {
    crate::perm::require(&user, crate::perm::CUSTOMER_LIST)?;
    let keyword = q
        .keyword
        .as_deref()
        .map(|s| format!("%{}%", s.trim()))
        .filter(|s| s != "%%");

    // 列表与计数共享租户、可见范围和业务筛选条件，避免分页总数漂移。
    // 公海视图（P1-5）：publicOnly=true 时放宽为全租户公海客户（仍需 CUSTOMER_LIST 权限）。
    // 始终保留 $7~$9 数据范围占位引用，避免「按条件省略占位符但仍绑定参数」的驱动兼容风险。
    let scope_cond = scope_filter("$7", "$8", "$9");
    let scope_inner = scope_cond
        .trim()
        .strip_prefix("AND")
        .unwrap_or(scope_cond.trim())
        .trim()
        .to_string();
    let where_clause = format!(
        "WHERE c.deleted_at IS NULL AND c.tenant_id = $1
          AND ($2::text IS NULL OR c.code ILIKE $2 OR c.name ILIKE $2)
          AND ($3::text IS NULL OR c.level = $3)
          AND ($4::text IS NULL OR c.status = $4)
          AND ($5::text IS NULL OR c.source = $5)
          AND ($6::text IS NULL OR c.industry = $6)
          AND (($10::boolean IS TRUE AND c.is_public)
               OR ($10::boolean IS NOT TRUE AND {scope_inner}))"
    );
    let sql = format!(
        "SELECT c.id, c.code, c.name, c.level, c.status, c.source, c.industry,
                c.owner_id, c.dept_id, c.phone, c.phone_enc, c.phone_blind, c.email, c.email_enc, c.email_blind, c.remark, c.created_at, c.updated_at
         FROM crm.customer c {where_clause}
         ORDER BY c.created_at DESC, c.id LIMIT $11 OFFSET $12"
    );
    let count_sql = format!("SELECT count(*) FROM crm.customer c {where_clause}");
    let rows = sqlx::query_as::<_, crate::sensitive::CustomerRow>(&sql)
        .bind(user.tenant_id)
        .bind(keyword.as_deref())
        .bind(q.level.as_deref())
        .bind(q.status.as_deref())
        .bind(q.source.as_deref())
        .bind(q.industry.as_deref())
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .bind(q.public_only)
        .bind(q.page.limit())
        .bind(q.page.offset())
        .fetch_all(&mut *tx)
        .await?;
    let total: i64 = sqlx::query_scalar(&count_sql)
        .bind(user.tenant_id)
        .bind(keyword.as_deref())
        .bind(q.level.as_deref())
        .bind(q.status.as_deref())
        .bind(q.source.as_deref())
        .bind(q.industry.as_deref())
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .bind(q.public_only)
        .fetch_one(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(ApiResponse::new(Page {
        data: rows
            .into_iter()
            .map(|r| crate::sensitive::customer_from_row(&state.crypto, &user, r))
            .collect::<Result<_, _>>()?,
        page: PageMeta::new(q.page.page(), q.page.size(), total as u64),
    }))
}

/// 客户详情。
#[utoipa::path(
    get,
    path = "/api/crm/customers/{id}",
    tag = "crm",
    params(("id" = Uuid, Path, description = "客户 id")),
    responses((status = 200, description = "客户详情", body = ApiResponse<CustomerVo>))
)]
pub async fn get(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> ApiResult<CustomerVo> {
    crate::perm::require(&user, crate::perm::CUSTOMER_GET)?;
    let sql = format!(
        r#"
        SELECT c.id, c.code, c.name, c.level, c.status, c.source, c.industry,
               c.owner_id, c.dept_id, c.phone, c.phone_enc, c.phone_blind, c.email, c.email_enc, c.email_blind, c.remark, c.created_at, c.updated_at
        FROM crm.customer c
        WHERE c.id = $1 AND c.tenant_id = $2 AND c.deleted_at IS NULL
          {}
        "#,
        scope_filter("$3", "$4", "$5")
    );

    let vo = sqlx::query_as::<_, crate::sensitive::CustomerRow>(&sql)
        .bind(id)
        .bind(user.tenant_id)
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .fetch_optional(&mut *tx)
        .await?
        // 越权与不存在都返回 404，避免探测资源是否存在
        .ok_or(AppError::NotFound)?;

    tx.commit().await?;
    Ok(ApiResponse::new(crate::sensitive::customer_from_row(
        &state.crypto,
        &user,
        vo,
    )?))
}
