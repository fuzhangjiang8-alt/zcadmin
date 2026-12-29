//! 设备监测契约，归属与告警状态只能由服务端产生。
use chrono::{DateTime, Utc};
use kernel::prelude::*;
use utoipa::ToSchema;

/// 每页 20 台，最多翻至第 5000 页。
#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub(super) struct DeviceFilter {
    /// 按编码或名称搜索。
    pub q: Option<String>,
    /// 只看当前超限设备。
    pub alarms: Option<bool>,
    /// 页码，从 1 起。
    pub page: Option<i32>,
}

/// 登记单指标监测设备。
#[derive(Deserialize, ToSchema)]
pub(super) struct RegisterDevice {
    /// 设备编码，1～40 个字母、数字、点、横线或下划线。
    pub code: String,
    /// 设备名称，最多 80 字。
    pub name: String,
    /// 指标名，最多 40 字。
    pub metric: String,
    /// 单位，最多 16 字。
    pub unit: String,
    /// 固定告警上限，绝对值不超过一万亿。
    pub upper_limit: f64,
}

/// 设备当前快照与本轮告警。
#[derive(Serialize, sqlx::FromRow, ToSchema)]
pub(super) struct DeviceView {
    /// 设备 ID。
    pub id: Uuid,
    /// 设备编码，1～40 个字母、数字、点、横线或下划线。
    pub code: String,
    /// 设备名称，最多 80 字。
    pub name: String,
    /// 指标名，最多 40 字。
    pub metric: String,
    /// 单位，最多 16 字。
    pub unit: String,
    /// 固定告警上限，绝对值不超过一万亿。
    pub upper_limit: f64,
    /// 最新读数，未录入为空。
    pub last_value: Option<f64>,
    /// 最近录入时间。
    pub last_at: Option<DateTime<Utc>>,
    /// 活动告警 ID。
    pub alarm_id: Option<Uuid>,
    /// 本轮首次超限时间。
    pub raised_at: Option<DateTime<Utc>>,
    /// 本轮首次确认时间。
    pub ack_at: Option<DateTime<Utc>>,
}

/// 录入单条测量值。
#[derive(Deserialize, ToSchema)]
pub(super) struct RecordReading {
    /// 客户端生成，重试须沿用。
    pub request_id: Uuid,
    /// 读数，绝对值不超过一万亿。
    pub value: f64,
}

/// 历史读数。
#[derive(Serialize, sqlx::FromRow, ToSchema)]
pub(super) struct ReadingView {
    /// 读数 ID。
    pub id: Uuid,
    /// 实测值。
    pub value: f64,
    /// raised 首次超限、high 持续超限、normal 正常、cleared 恢复。
    pub event: String,
    /// 录入时间。
    pub created_at: DateTime<Utc>,
    /// 该读数触发告警的确认时间。
    pub ack_at: Option<DateTime<Utc>>,
}

/// 固定大小的分页结果。
#[derive(Serialize, ToSchema)]
pub(super) struct DeviceList {
    /// 本页记录。
    pub items: Vec<DeviceView>,
    /// 是否还有下一页。
    pub has_next: bool,
}

/// 告警筛选，按首次超限时间倒序。
#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub(super) struct AlarmFilter {
    /// all 全部、pending 待确认、acknowledged 活动已确认、cleared 已恢复。
    pub status: Option<String>,
    /// 从 1 起，每页 20 条。
    pub page: Option<i32>,
}

/// 单轮告警记录。恢复不代表曾被人工确认。
#[derive(Serialize, sqlx::FromRow, ToSchema)]
pub(super) struct AlarmView {
    /// 首次超限读数 ID。
    pub alarm_id: Uuid,
    /// 授权设备 ID。
    pub device_id: Uuid,
    /// 设备名称。
    pub name: String,
    /// 设备编码。
    pub code: String,
    /// 监测指标。
    pub metric: String,
    /// 单位。
    pub unit: String,
    /// 固定上限。
    pub upper_limit: f64,
    /// 首次超限值。
    pub value: f64,
    /// 触发时间。
    pub raised_at: DateTime<Utc>,
    /// 人工确认时间。
    pub ack_at: Option<DateTime<Utc>>,
    /// 是否仍为当前活动告警。
    pub active: bool,
    /// 本轮恢复时间。
    pub cleared_at: Option<DateTime<Utc>>,
}

/// 授权范围内的告警页。
#[derive(Serialize, ToSchema)]
pub(super) struct AlarmPage {
    /// 本页记录。
    pub items: Vec<AlarmView>,
    /// 是否有下一页。
    pub has_next: bool,
}
