//! 商机接口的视图与请求类型。
//!
//! 边界：接口实现在 `opportunity` / `opportunity_read`；本模块只放 DTO。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use utoipa::ToSchema;
use uuid::Uuid;

use kernel::response::PageQuery;

/// 商机视图对象。
#[derive(Debug, Serialize, FromRow, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OpportunityVo {
    /// 主键
    pub id: Uuid,
    /// customer_id（列表展示）
    pub customer_id: Uuid,
    /// 列表中的关联名称；无目标查看权限、不可见或非列表响应时为空。
    #[sqlx(default)]
    pub customer_name: Option<String>,
    /// name（列表展示）
    pub name: String,
    /// amount_cents（列表展示）
    pub amount_cents: Option<i32>,
    /// stage（列表展示）
    pub stage: String,
    /// expected_close
    pub expected_close: Option<DateTime<Utc>>,
    /// owner_id
    pub owner_id: Uuid,
    /// dept_id
    pub dept_id: Option<Uuid>,
    /// 创建时间
    pub created_at: DateTime<Utc>,
    /// 更新时间
    pub updated_at: Option<DateTime<Utc>>,
    /// 乐观锁版本号：更新时作为 `expectedVersion` 回传，失配返回 409（如看板拖拽推进）。
    pub version: i64,
    /// 看板分列查询按最近一次变更计算是否超过 14 天。
    #[sqlx(default)]
    pub is_stuck: Option<bool>,
}

/// 创建请求。
#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateOpportunityRequest {
    /// customer_id
    pub customer_id: Uuid,
    /// name
    pub name: String,
    /// amount_cents
    pub amount_cents: Option<i32>,
    /// stage
    pub stage: String,
    /// expected_close
    pub expected_close: Option<DateTime<Utc>>,
}

/// 更新请求（全部可选）。
#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateOpportunityRequest {
    /// customer_id
    pub customer_id: Option<Uuid>,
    /// name
    pub name: Option<String>,
    /// amount_cents
    pub amount_cents: Option<i32>,
    /// stage
    pub stage: Option<String>,
    /// expected_close
    pub expected_close: Option<DateTime<Utc>>,
    /// 乐观锁期望版本（可选，传入且失配返回 409）。
    pub expected_version: Option<i64>,
}

/// 列表查询参数。
#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OpportunityQuery {
    /// 分页参数。
    #[serde(flatten)]
    pub page: PageQuery,
    /// 关键字（模糊匹配可搜索字段）。
    pub keyword: Option<String>,
    /// 看板按阶段独立分页，不指定时查询全部。
    pub stage: Option<String>,
    /// 仅返回此客户下可见的商机。
    pub customer_id: Option<Uuid>,
}
