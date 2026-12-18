//! 合同接口的视图与请求类型。
//!
//! 边界：接口实现在 `contract` / `contract_read`；本模块只放 DTO。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use utoipa::ToSchema;
use uuid::Uuid;

use kernel::response::PageQuery;

/// 合同视图对象。
#[derive(Debug, Serialize, FromRow, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ContractVo {
    /// 主键
    pub id: Uuid,
    /// customer_id（列表展示）
    pub customer_id: Uuid,
    /// 列表中的关联名称；无目标查看权限、不可见或非列表响应时为空。
    #[sqlx(default)]
    pub customer_name: Option<String>,
    /// 来源商机（可空）
    pub opportunity_id: Option<Uuid>,
    /// contract_no（列表展示）
    pub contract_no: String,
    /// name（列表展示）
    pub name: String,
    /// amount_cents（列表展示）
    pub amount_cents: i32,
    /// 已回款金额（分，触发器维护）
    pub paid_cents: i64,
    /// status（列表展示）
    pub status: String,
    /// signed_at
    pub signed_at: Option<DateTime<Utc>>,
    /// owner_id
    pub owner_id: Uuid,
    /// dept_id
    pub dept_id: Option<Uuid>,
    /// 创建时间
    pub created_at: DateTime<Utc>,
    /// 更新时间
    pub updated_at: Option<DateTime<Utc>>,
}

/// 创建请求。
#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateContractRequest {
    /// customer_id
    pub customer_id: Uuid,
    /// 来源商机（可空）
    pub opportunity_id: Option<Uuid>,
    /// contract_no
    pub contract_no: String,
    /// name
    pub name: String,
    /// amount_cents
    pub amount_cents: i32,
    /// status
    pub status: String,
    /// signed_at
    pub signed_at: Option<DateTime<Utc>>,
}

/// 更新请求（全部可选）。
#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateContractRequest {
    /// customer_id
    pub customer_id: Option<Uuid>,
    /// 来源商机（可空）
    pub opportunity_id: Option<Uuid>,
    /// contract_no
    pub contract_no: Option<String>,
    /// name
    pub name: Option<String>,
    /// amount_cents
    pub amount_cents: Option<i32>,
    /// status
    pub status: Option<String>,
    /// signed_at
    pub signed_at: Option<DateTime<Utc>>,
    /// 乐观锁期望版本（可选，传入且失配返回 409）。
    pub expected_version: Option<i64>,
}

/// 列表查询参数。
#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ContractQuery {
    /// 分页参数。
    #[serde(flatten)]
    pub page: PageQuery,
    /// 关键字（模糊匹配可搜索字段）。
    pub keyword: Option<String>,
}
