//! 参数配置（按模块分组的键值对参数；`is_public = false` 的参数不通过公开接口下发）。
//!
//! # 边界
//!
//! - 内置参数（`is_system = true`）由 [`crate::config_catalog`] 同步维护：可改值、
//!   不可删除；模块/类型/排序由目录决定；
//! - 自定义参数可自由增删改，但同样按键与类型校验；
//! - 值统一存字符串，由使用方按 `value_type` 解析（见 `config_catalog::get_*`）；
//! - 读接口在 [`read`]，写接口在 [`write`]，本文件只放 DTO、路由、模块校验与 OpenAPI。

use crate::error::AppError;
use axum::routing::{get, put};
use axum::Router;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

mod read;
mod write;

/// 配置视图对象。
#[derive(Debug, Serialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConfigVo {
    /// 配置 id。
    pub id: Uuid,
    /// 配置键，租户内唯一。
    pub key: String,
    /// 配置值（统一存字符串，由使用方解析）。
    pub value: String,
    /// 展示名称。
    pub name: String,
    /// 备注。
    pub remark: Option<String>,
    /// 是否允许前端读取。
    pub is_public: bool,
    /// 所属模块编码：site/crm/workflow/iot/im/file/notify/export/system。
    pub module: String,
    /// 值类型：string/number/boolean/json。
    pub value_type: String,
    /// 是否内置参数（不可删除）。
    pub is_system: bool,
    /// 模块内排序号。
    pub sort: i32,
    /// 更新时间。
    pub updated_at: Option<DateTime<Utc>>,
}

/// 模块分组视图（前端分组标签与新建下拉使用）。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConfigModuleVo {
    /// 模块编码。
    pub code: String,
    /// 模块中文名。
    pub name: String,
    /// 该模块下的参数条数（含内置与自定义）。
    pub count: i64,
}

/// 列表查询参数。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConfigQuery {
    /// 分页参数。
    #[serde(flatten)]
    pub page: crate::response::PageQuery,
    /// 键或名称模糊匹配。
    pub keyword: Option<String>,
    /// 按模块筛选。
    pub module: Option<String>,
}

/// 新建配置请求。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateConfigRequest {
    /// 配置键。
    pub key: String,
    /// 配置值。
    pub value: String,
    /// 展示名称。
    pub name: String,
    /// 备注。
    pub remark: Option<String>,
    /// 是否允许前端读取。
    pub is_public: Option<bool>,
    /// 所属模块，缺省为 system。
    pub module: Option<String>,
    /// 值类型，缺省为 string。
    pub value_type: Option<String>,
}

/// 更新配置请求（键不可改）。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateConfigRequest {
    /// 配置值。
    pub value: String,
    /// 展示名称。
    pub name: Option<String>,
    /// 备注。
    pub remark: Option<String>,
    /// 是否允许前端读取。
    pub is_public: Option<bool>,
    /// 所属模块（仅自定义参数可改）。
    pub module: Option<String>,
    /// 模块内排序号（仅自定义参数可改）。
    pub sort: Option<i32>,
}

/// 路由。
pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/configs",
            get(read::list_configs).post(write::create_config),
        )
        .route("/configs/modules", get(read::list_modules))
        .route("/configs/public", get(read::public_configs))
        .route(
            "/configs/{id}",
            put(write::update_config).delete(write::delete_config),
        )
}

/// 校验模块编码：1~32 位小写字母/数字/下划线（目录内编码或自定义编码）。
pub(crate) fn normalize_module(raw: Option<&str>) -> Result<String, AppError> {
    let module = raw.unwrap_or("system").trim();
    if module.is_empty() || module.chars().count() > 32 {
        return Err(AppError::Validation(
            "模块编码长度必须为 1~32 个字符".into(),
        ));
    }
    if !module
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(AppError::Validation(
            "模块编码只能包含小写字母、数字和下划线".into(),
        ));
    }
    Ok(module.to_string())
}

use crate::state::AppState;

/// OpenAPI 片段。
#[derive(utoipa::OpenApi)]
#[openapi(
    paths(
        read::list_configs,
        read::list_modules,
        read::public_configs,
        write::create_config,
        write::update_config,
        write::delete_config
    ),
    components(schemas(
        ConfigVo,
        ConfigModuleVo,
        ConfigQuery,
        CreateConfigRequest,
        UpdateConfigRequest
    )),
    tags((name = "system", description = "系统管理：用户/角色/权限/菜单/字典"))
)]
pub struct ConfigApi;
