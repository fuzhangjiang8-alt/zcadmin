//! CRM 跟进记录的请求、响应和数据库投影类型。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

/// 允许创建的跟进类型。
pub const ACTIVITY_TYPES: &[&str] = &["phone", "visit", "email", "meeting", "note", "system"];

/// 客户跟进记录视图。
#[derive(Debug, Serialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ActivityVo {
    /// 记录 id。
    pub id: Uuid,
    /// 所属客户 id。
    pub customer_id: Uuid,
    /// 跟进类型。
    pub activity_type: String,
    /// 标题。
    pub subject: String,
    /// 跟进内容。
    pub content: String,
    /// 实际发生时间。
    pub occurred_at: DateTime<Utc>,
    /// 下一次联系时间。
    pub next_action_at: Option<DateTime<Utc>>,
    /// 下一次联系状态。
    pub next_action_status: String,
    /// 下一次联系完成人。
    pub next_action_completed_by: Option<Uuid>,
    /// 记录负责人。
    pub owner_id: Uuid,
    /// 负责人名称。
    pub owner_name: Option<String>,
    /// 创建时间。
    pub created_at: DateTime<Utc>,
    /// 乐观锁版本。
    pub version: i64,
}

/// 新建跟进记录请求。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateActivityRequest {
    /// 所属客户 id。
    pub customer_id: Uuid,
    /// 跟进类型。
    pub activity_type: String,
    /// 标题。
    pub subject: String,
    /// 跟进内容。
    #[serde(default)]
    pub content: String,
    /// 实际发生时间，省略时使用当前时间。
    pub occurred_at: Option<DateTime<Utc>>,
    /// 下一次联系时间。
    pub next_action_at: Option<DateTime<Utc>>,
    /// 客户端生成的幂等键。
    pub idempotency_key: String,
}

/// 完成下一次联系请求。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CompleteActivityRequest {
    /// 乐观锁期望版本，省略时不做版本限制。
    pub expected_version: Option<i64>,
}

/// 客户跟进记录查询参数。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ActivityQuery {
    /// 返回条数，默认 50，最大 100。
    pub limit: Option<i64>,
}

/// 提醒扫描候选记录。
#[derive(Debug, FromRow)]
pub struct ReminderCandidate {
    /// 租户 id。
    pub tenant_id: Uuid,
    /// 跟进记录 id。
    pub activity_id: Uuid,
    /// 收件人 id。
    pub owner_id: Uuid,
    /// 客户 id。
    pub customer_id: Uuid,
    /// 客户名称。
    pub customer_name: String,
    /// 跟进标题。
    pub subject: String,
    /// 下一次联系时间。
    pub next_action_at: DateTime<Utc>,
}
