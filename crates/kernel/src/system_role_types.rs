//! 角色相关的请求/响应类型。
//!
//! 从 `system_roles` 拆出：处理器文件已接近单文件 300 行上限（arch-check R3），
//! 而 DTO 与业务逻辑本来就是两件事。`system_roles` 里用 `pub use` 重新导出，
//! 外部路径（含 OpenAPI 的 schema 引用）保持不变。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

/// 角色视图对象。
#[derive(Debug, Serialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoleVo {
    /// 角色 id。
    pub id: Uuid,
    /// 角色编码，例如 super_admin。
    pub code: String,
    /// 角色名称。
    pub name: String,
    /// 描述。
    pub description: Option<String>,
    /// 数据范围：all / dept_and_child / custom / dept / self。
    pub data_scope: String,
    /// 是否内置角色。
    pub is_system: bool,
    /// 创建时间。
    pub created_at: DateTime<Utc>,
}

/// 角色列表查询参数。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct RoleQuery {
    /// 关键字：匹配角色编码、名称或描述（可选）。
    pub keyword: Option<String>,
}

/// 创建角色请求体。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateRoleRequest {
    /// 角色编码，租户内唯一，例如 sales_manager。
    pub code: String,
    /// 角色名称。
    pub name: String,
    /// 描述。
    pub description: Option<String>,
    /// 数据范围，默认 self（最小权限）。
    #[serde(default = "default_data_scope")]
    pub data_scope: String,
}

/// 更新角色请求体。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateRoleRequest {
    /// 角色名称。
    pub name: String,
    /// 描述。
    pub description: Option<String>,
    /// 数据范围：all / dept_and_child / custom / dept / self。
    pub data_scope: String,
}

/// 数据范围默认值：self（最小权限）。
pub fn default_data_scope() -> String {
    "self".to_string()
}
