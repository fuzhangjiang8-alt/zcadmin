//! 参数配置读接口：列表（按模块/关键字筛选）、模块分组计数与公开参数。
//!
//! 边界：只读；写操作在 `configs::write`。公开参数只返回 `is_public = true` 的行。

use super::{ConfigModuleVo, ConfigQuery, ConfigVo};
use crate::auth::CurrentUser;
use crate::config_catalog;
use crate::error::AppError;
use crate::extract::Query;
use crate::response::{ApiResponse, Page, PageMeta};
use crate::state::AppState;
use crate::system::require_perm;
use crate::tenant::TenantTx;
use axum::extract::State;
use std::collections::HashMap;

/// 配置列表。
#[utoipa::path(
    get,
    path = "/api/system/configs",
    tag = "system",
    params(
        ("page" = Option<u64>, Query, description = "页码"),
        ("size" = Option<u64>, Query, description = "每页条数"),
        ("keyword" = Option<String>, Query, description = "键或名称模糊匹配"),
        ("module" = Option<String>, Query, description = "按模块筛选")
    ),
    responses((status = 200, description = "配置分页列表", body = ApiResponse<Page<ConfigVo>>))
)]
pub(crate) async fn list_configs(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Query(q): Query<ConfigQuery>,
) -> Result<ApiResponse<Page<ConfigVo>>, AppError> {
    require_perm(&user, crate::perms::CONFIG_LIST)?;
    let keyword = q
        .keyword
        .as_deref()
        .map(|v| format!("%{}%", v.trim()))
        .filter(|v| v != "%%");
    let module = q
        .module
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty() && *v != "all");
    let rows = sqlx::query_as::<_, ConfigVo>(
        "SELECT id, key, value, name, remark, is_public, module, value_type, is_system, sort, updated_at
         FROM sys.sys_config
         WHERE tenant_id = $1 AND deleted_at IS NULL
           AND ($2::text IS NULL OR key ILIKE $2 OR name ILIKE $2)
           AND ($5::text IS NULL OR module = $5)
         ORDER BY module, sort, key LIMIT $3 OFFSET $4",
    )
    .bind(user.tenant_id)
    .bind(keyword.as_deref())
    .bind(q.page.limit())
    .bind(q.page.offset())
    .bind(module)
    .fetch_all(&mut *tx)
    .await?;
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sys.sys_config
         WHERE tenant_id = $1 AND deleted_at IS NULL
           AND ($2::text IS NULL OR key ILIKE $2 OR name ILIKE $2)
           AND ($3::text IS NULL OR module = $3)",
    )
    .bind(user.tenant_id)
    .bind(keyword.as_deref())
    .bind(module)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(ApiResponse::new(Page {
        data: rows,
        page: PageMeta::new(q.page.page(), q.page.size(), total as u64),
    }))
}

/// 参数模块分组与计数。
#[utoipa::path(
    get,
    path = "/api/system/configs/modules",
    tag = "system",
    responses((status = 200, description = "模块分组列表", body = ApiResponse<Vec<ConfigModuleVo>>))
)]
pub(crate) async fn list_modules(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
) -> Result<ApiResponse<Vec<ConfigModuleVo>>, AppError> {
    require_perm(&user, crate::perms::CONFIG_LIST)?;
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT module, count(*) FROM sys.sys_config
         WHERE tenant_id = $1 AND deleted_at IS NULL GROUP BY module",
    )
    .bind(user.tenant_id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    let mut counts: HashMap<String, i64> = rows.into_iter().collect();
    let mut modules: Vec<ConfigModuleVo> = config_catalog::MODULES
        .iter()
        .map(|m| ConfigModuleVo {
            code: m.code.to_string(),
            name: m.name.to_string(),
            count: counts.remove(m.code).unwrap_or(0),
        })
        .collect();
    // 自定义模块（非目录内编码）追加在后，避免藏起来看不见
    let mut extra: Vec<(String, i64)> = counts.into_iter().collect();
    extra.sort_by(|a, b| a.0.cmp(&b.0));
    for (code, count) in extra {
        modules.push(ConfigModuleVo {
            name: code.clone(),
            code,
            count,
        });
    }
    Ok(ApiResponse::new(modules))
}

/// 前端可读的公开配置（登录即可访问）。
#[utoipa::path(
    get,
    path = "/api/system/configs/public",
    tag = "system",
    responses((status = 200, description = "公开配置键值对"))
)]
pub(crate) async fn public_configs(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
) -> Result<ApiResponse<HashMap<String, String>>, AppError> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT key, value FROM sys.sys_config WHERE tenant_id = $1 AND is_public = true AND deleted_at IS NULL",
    )
    .bind(user.tenant_id)
    .fetch_all(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(ApiResponse::new(rows.into_iter().collect()))
}
