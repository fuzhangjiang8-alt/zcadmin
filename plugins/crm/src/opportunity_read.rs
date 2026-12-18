//! 商机查询：列表与详情。
//!
//! 边界：商机写操作在 `opportunity`；本模块只读。
//! 关键约束：按数据权限过滤，详情校验可见性。

use axum::extract::{Path, Query, State};
use kernel::prelude::*;
use kernel::response::Page;

use crate::opportunity_types::*;

/// 按租户和数据权限分页查询商机，支持客户与名称筛选。
///
/// `q` 包含分页、关键字与可选客户 ID。返回可见商机及匹配总数。
#[utoipa::path(
    get,
    path = "/api/crm/opportunities",
    tag = "crm",
    params(
        ("page" = Option<u64>, Query, description = "页码"),
        ("size" = Option<u64>, Query, description = "每页条数"),
        ("keyword" = Option<String>, Query, description = "商机名称模糊匹配"),
        ("stage" = Option<String>, Query, description = "仅此商机阶段"),
        ("customerId" = Option<Uuid>, Query, description = "所属客户")
    ),
    responses((status = 200, description = "分页列表", body = ApiResponse<Page<OpportunityVo>>))
)]
pub async fn list(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Query(q): Query<OpportunityQuery>,
) -> ApiResult<Page<OpportunityVo>> {
    crate::perm::require(&user, crate::perm::OPPORTUNITY_LIST)?;
    let keyword = q
        .keyword
        .as_deref()
        .map(|s| format!("%{}%", s.trim()))
        .filter(|s| s != "%%");

    // 仅投影可查看的关联名称，LEFT JOIN 不改变主列表的行数及分页口径。
    let related = kernel::scope::condition("r", "$5", "$6", "$7");
    let allowed = user.has_permission(crate::perm::CUSTOMER_GET);
    let sql = format!(
        r#"
        SELECT t.id, t.customer_id, t.name, t.amount_cents, t.stage, t.expected_close, t.owner_id, t.dept_id, t.created_at, t.updated_at, t.version,
               r.name AS customer_name,
               CASE WHEN $9::text IS NOT NULL AND t.stage NOT IN ('won','lost') THEN
                 (SELECT h.changed_at < now() - interval '14 days' FROM crm.opportunity_stage_history h
                  WHERE h.tenant_id=t.tenant_id AND h.opportunity_id=t.id ORDER BY h.changed_at DESC,h.id DESC LIMIT 1)
               END AS is_stuck
        FROM crm.opportunity t
        LEFT JOIN crm.customer r ON {allowed} AND r.id=t.customer_id AND r.tenant_id=t.tenant_id
            AND r.deleted_at IS NULL {related}
        WHERE t.deleted_at IS NULL
          AND t.tenant_id = $2
          AND ($1::text IS NULL OR t.name ILIKE $1)
          AND ($8::uuid IS NULL OR t.customer_id = $8)
          AND ($9::text IS NULL OR t.stage = $9)
          
          AND (
                $5 LIKE '%all%'
             OR ($5 LIKE '%self%' AND t.owner_id = $6)
             OR ($5 LIKE '%dept%' AND t.dept_id = $7)
             OR ($5 LIKE '%custom%' AND t.dept_id IN (
                    SELECT rd.dept_id
                    FROM sys.sys_role_dept rd
                    JOIN sys.sys_user_role ur ON ur.role_id = rd.role_id
                    WHERE ur.user_id = $6
                      AND rd.tenant_id = current_setting('app.tenant_id')::uuid
                ))
OR ($5 LIKE '%child%' AND t.dept_id IN (
                    WITH RECURSIVE sub AS (
                        SELECT id FROM sys.sys_dept WHERE id = $7
                        UNION ALL
                        SELECT d.id FROM sys.sys_dept d JOIN sub ON d.parent_id = sub.id
                    )
                    SELECT id FROM sub
                ))
          )

        ORDER BY t.created_at DESC, t.id
        LIMIT $3 OFFSET $4
    "#
    );

    let rows = sqlx::query_as::<_, OpportunityVo>(&sql)
        .bind(keyword.as_deref())
        .bind(user.tenant_id)
        .bind(q.page.limit())
        .bind(q.page.offset())
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .bind(q.customer_id)
        .bind(q.stage.as_deref())
        .fetch_all(&mut *tx)
        .await?;

    let total: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*) FROM crm.opportunity t
        WHERE t.deleted_at IS NULL
          AND t.tenant_id = $2
          AND ($1::text IS NULL OR t.name ILIKE $1)
          AND ($6::uuid IS NULL OR t.customer_id = $6)
          AND ($7::text IS NULL OR t.stage = $7)
          
          AND (
                $3 LIKE '%all%'
             OR ($3 LIKE '%self%' AND t.owner_id = $4)
             OR ($3 LIKE '%dept%' AND t.dept_id = $5)
             OR ($3 LIKE '%custom%' AND t.dept_id IN (
                    SELECT rd.dept_id
                    FROM sys.sys_role_dept rd
                    JOIN sys.sys_user_role ur ON ur.role_id = rd.role_id
                    WHERE ur.user_id = $4
                      AND rd.tenant_id = current_setting('app.tenant_id')::uuid
                ))
OR ($3 LIKE '%child%' AND t.dept_id IN (
                    WITH RECURSIVE sub AS (
                        SELECT id FROM sys.sys_dept WHERE id = $5
                        UNION ALL
                        SELECT d.id FROM sys.sys_dept d JOIN sub ON d.parent_id = sub.id
                    )
                    SELECT id FROM sub
                ))
          )

        "#,
    )
    .bind(keyword.as_deref())
    .bind(user.tenant_id)
    .bind(&user.data_scope)
    .bind(user.user_id)
    .bind(user.dept_id)
    .bind(q.customer_id)
    .bind(q.stage.as_deref())
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(ApiResponse::new(Page {
        data: rows,
        page: PageMeta::new(q.page.page(), q.page.size(), total as u64),
    }))
}

/// 详情。
#[utoipa::path(
    get,
    path = "/api/crm/opportunities/{id}",
    tag = "crm",
    params(("id" = Uuid, Path, description = "主键")),
    responses((status = 200, description = "详情", body = ApiResponse<OpportunityVo>))
)]
pub async fn detail(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> ApiResult<OpportunityVo> {
    crate::perm::require(&user, crate::perm::OPPORTUNITY_LIST)?;
    let sql = r#"
        SELECT t.id, t.customer_id, t.name, t.amount_cents, t.stage, t.expected_close, t.owner_id, t.dept_id, t.created_at, t.updated_at, t.version
        FROM crm.opportunity t
        WHERE t.id = $1 AND t.tenant_id = $2 AND t.deleted_at IS NULL
        
          AND (
                $3 LIKE '%all%'
             OR ($3 LIKE '%self%' AND t.owner_id = $4)
             OR ($3 LIKE '%dept%' AND t.dept_id = $5)
             OR ($3 LIKE '%custom%' AND t.dept_id IN (
                    SELECT rd.dept_id
                    FROM sys.sys_role_dept rd
                    JOIN sys.sys_user_role ur ON ur.role_id = rd.role_id
                    WHERE ur.user_id = $4
                      AND rd.tenant_id = current_setting('app.tenant_id')::uuid
                ))
OR ($3 LIKE '%child%' AND t.dept_id IN (
                    WITH RECURSIVE sub AS (
                        SELECT id FROM sys.sys_dept WHERE id = $5
                        UNION ALL
                        SELECT d.id FROM sys.sys_dept d JOIN sub ON d.parent_id = sub.id
                    )
                    SELECT id FROM sub
                ))
          )

    "#;

    let vo = sqlx::query_as::<_, OpportunityVo>(sql)
        .bind(id)
        .bind(user.tenant_id)
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(AppError::NotFound)?;

    tx.commit().await?;
    Ok(ApiResponse::new(vo))
}
