//! 小智设备心跳、远程任务和版本清单的 HTTP 契约。
use chrono::{DateTime, Utc};
use kernel::prelude::*;
use utoipa::ToSchema;

/// 一次同步，可携带上一任务回执或一条待审批的语音申请。
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct DevicePulse {
    /// 固件编译时板型。
    pub board: String,
    /// 实际运行的版本。
    pub firmware: String,
    /// 当前电量百分比，无检测电路时省略。
    pub battery: Option<i32>,
    /// Wi-Fi 信号强度 dBm。
    pub rssi: Option<i32>,
    /// 已安装且可用的动作键。
    pub capabilities: Vec<String>,
    /// 已领取任务的执行结果。
    pub receipt: Option<DeviceReceipt>,
    /// 本地语音请求，必须再经操作员批准。
    pub voice: Option<DeviceAction>,
}

/// 指令请求。参数仅允许绝对值、预置键或已登记的版本编号。
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct DeviceAction {
    /// 操作幂等键。
    pub request_id: Uuid,
    /// 动作名称。
    pub kind: String,
    /// 目标参数。
    pub argument: String,
}

/// 按任务编号回传，重复回执须与首次结果相同。
#[derive(Deserialize, ToSchema)]
pub(super) struct DeviceReceipt {
    /// 对应任务。
    pub id: Uuid,
    /// 是否成功。
    pub success: bool,
    /// 传感器数值或设备结果键。
    pub result: Option<String>,
}

/// 硬件身份与最近一次设备心跳。
#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub(super) struct DeviceHealth {
    /// 最近 180 秒内是否收到有效心跳。
    pub online: bool,
    /// 服务端接收时间，空值表示从未同步。
    pub heartbeat_at: Option<DateTime<Utc>>,
    /// 电量百分比。
    pub battery: Option<i32>,
    /// Wi-Fi dBm。
    pub rssi: Option<i32>,
    /// 板型。
    pub board: Option<String>,
    /// 当前版本。
    pub firmware: Option<String>,
    /// 本次同步声明的可用动作。
    pub capabilities: Vec<String>,
}

/// 版本制品清单，不接收任意下载地址。
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct FirmwareManifest {
    /// 板型。
    pub board: String,
    /// 目标版本。
    pub target: String,
    /// 已签名固件摘要，64 位小写十六进制。
    pub digest: String,
}

/// 已登记的不可变固件。
#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub(super) struct DeviceRelease {
    /// 版本记录编号。
    pub id: Uuid,
    /// 板型。
    pub board: String,
    /// 版本。
    pub target: String,
    /// 制品摘要。
    pub digest: String,
}

/// 下发指令。设备只应在本地再次核对能力后执行。
#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub(super) struct DeviceDelivery {
    /// 任务编号。
    pub id: Uuid,
    /// 操作。
    pub kind: String,
    /// 参数。
    pub argument: String,
    /// 升级版本。
    pub target: Option<String>,
    /// 升级摘要。
    pub digest: Option<String>,
}

/// 设备任务与状态。
#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub(super) struct DeviceJob {
    /// 任务编号。
    pub id: Uuid,
    /// 动作。
    pub kind: String,
    /// 目标值。
    pub argument: String,
    /// 语音申请标志。
    pub voice: bool,
    /// 服务端状态，已下发超时为 unknown。
    pub status: String,
    /// 创建时间。
    pub created_at: DateTime<Utc>,
    /// 回执结果。
    pub result: Option<String>,
    /// 升级目标版本。
    pub target: Option<String>,
}

/// 控制台快照，最近 20 条任务及授权版本清单。
#[derive(Serialize, ToSchema)]
pub(super) struct DeviceConsole {
    /// 硬件状态。
    pub health: DeviceHealth,
    /// 任务。
    pub jobs: Vec<DeviceJob>,
    /// 版本。
    pub releases: Vec<DeviceRelease>,
}
