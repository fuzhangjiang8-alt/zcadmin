//! 参数配置写接口：新建、更新、软删。
//!
//! 关键约束：值按 `value_type` 校验；内置参数（`is_system`）不可删除、不可改模块与排序，
//! 但允许修改取值；每次写入都记审计。

use super::{normalize_module, ConfigVo, CreateConfigRequest, UpdateConfigRequest};
use crate::auth::CurrentUser;
use crate::config_catalog::{self, ConfigValueType};
use crate::error::AppError;
use crate::response::ApiResponse;
use crate::state::AppState;
use crate::system::require_perm;
use crate::tenant::TenantTx;
use axum::extract::{Path, State};
use axum::Json;
use uuid::Uuid;

/// 新建配置。
#[utoipa::path(
    post,
    path = "/api/system/configs",
    tag = "system",
    request_body = CreateConfigRequest,
    responses((status = 200, description = "创建成功", body = ApiResponse<ConfigVo>))
)]
pub(crate) async fn create_config(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Json(req): Json<CreateConfigRequest>,
) -> Result<ApiResponse<ConfigVo>, AppError> {
    require_perm(&user, crate::perms::CONFIG_EDIT)?;
    let key = req.key.trim();
    if key.is_empty() || key.len() > 128 {
        return Err(AppError::Validation("配置键长度必须为 1~128 个字符".into()));
    }
    if req.name.trim().is_empty() {
        return Err(AppError::Validation("配置名称不能为空".into()));
    }
    let module = normalize_module(req.module.as_deref())?;
    let value_type = ConfigValueType::parse(req.value_type.as_deref().unwrap_or("string"));
    config_catalog::validate_value(value_type.as_str(), &req.value)?;
    let vo = sqlx::query_as::<_, ConfigVo>(
        "INSERT INTO sys.sys_config
            (id, tenant_id, key, value, name, remark, is_public, module, value_type, is_system, sort)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, false, 100)
         RETURNING id, key, value, name, remark, is_public, module, value_type, is_system, sort, updated_at",
    )
    .bind(Uuid::now_v7())
    .bind(user.tenant_id)
    .bind(key)
    .bind(&req.value)
    .bind(req.name.trim())
    .bind(&req.remark)
    .bind(req.is_public.unwrap_or(false))
    .bind(&module)
    .bind(value_type.as_str())
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| match e {
        sqlx::Error::Database(db) if db.code().as_deref() == Some("23505") => {
            AppError::Conflict("配置键已存在".into())
        }
        other => AppError::Database(other),
    })?;
    tx.commit().await?;
    crate::audit::record_user(
        &state.db,
        &user,
        "system.config.create",
        "sys_config",
        Some(&vo.id.to_string()),
        Some(serde_json::json!({ "key": vo.key, "module": vo.module })),
    )
    .await;
    Ok(ApiResponse::new(vo))
}

/// 更新配置。
#[utoipa::path(
    put,
    path = "/api/system/configs/{id}",
    tag = "system",
    params(("id" = Uuid, Path, description = "配置 id")),
    request_body = UpdateConfigRequest,
    responses((status = 200, description = "更新后的配置", body = ApiResponse<ConfigVo>))
)]
pub(crate) async fn update_config(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateConfigRequest>,
) -> Result<ApiResponse<ConfigVo>, AppError> {
    require_perm(&user, crate::perms::CONFIG_EDIT)?;

    let current: Option<(String, bool)> = sqlx::query_as(
        "SELECT value_type, is_system FROM sys.sys_config
         WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL",
    )
    .bind(id)
    .bind(user.tenant_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (value_type, is_system) = current.ok_or(AppError::NotFound)?;
    config_catalog::validate_value(&value_type, &req.value)?;
    if is_system && (req.module.is_some() || req.sort.is_some()) {
        return Err(AppError::Validation(
            "内置参数的模块与排序由系统维护，不能修改".into(),
        ));
    }
    let module = match &req.module {
        Some(raw) => Some(normalize_module(Some(raw))?),
        None => None,
    };

    let vo = sqlx::query_as::<_, ConfigVo>(
        "UPDATE sys.sys_config SET value = $3, name = COALESCE($4, name), remark = COALESCE($5, remark),
                is_public = COALESCE($6, is_public), module = COALESCE($7, module),
                sort = COALESCE($8, sort), updated_at = now()
         WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL
         RETURNING id, key, value, name, remark, is_public, module, value_type, is_system, sort, updated_at",
    )
    .bind(id)
    .bind(user.tenant_id)
    .bind(&req.value)
    .bind(&req.name)
    .bind(&req.remark)
    .bind(req.is_public)
    .bind(module.as_deref())
    .bind(req.sort)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;

    tx.commit().await?;
    crate::audit::record_user(
        &state.db,
        &user,
        "system.config.update",
        "sys_config",
        Some(&vo.id.to_string()),
        Some(serde_json::json!({ "key": vo.key, "value": vo.value })),
    )
    .await;
    Ok(ApiResponse::new(vo))
}

/// 删除参数配置（软删；内置参数不允许删除）。
#[utoipa::path(
    delete,
    path = "/api/system/configs/{id}",
    tag = "system",
    params(("id" = Uuid, Path, description = "配置 id")),
    responses((status = 200, description = "删除成功"))
)]
pub(crate) async fn delete_config(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> Result<ApiResponse<()>, AppError> {
    require_perm(&user, crate::perms::CONFIG_EDIT)?;
    let row: Option<(String, bool)> = sqlx::query_as(
        "SELECT key, is_system FROM sys.sys_config
         WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL",
    )
    .bind(id)
    .bind(user.tenant_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (key, is_system) = row.ok_or(AppError::NotFound)?;
    if is_system {
        return Err(AppError::Validation(
            "内置参数由系统维护，不允许删除；如需停用请清空数值".into(),
        ));
    }
    sqlx::query(
        "UPDATE sys.sys_config SET deleted_at = now(), updated_at = now()
         WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL",
    )
    .bind(id)
    .bind(user.tenant_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    crate::audit::record_user(
        &state.db,
        &user,
        "system.config.delete",
        "sys_config",
        Some(&id.to_string()),
        Some(serde_json::json!({ "key": key })),
    )
    .await;
    Ok(ApiResponse::new(()))
}
