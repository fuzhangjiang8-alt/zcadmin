//! 设备监测权限定义，常量由统一生成器维护。
use kernel::prelude::*;

/// 校验当前身份的指定功能权限，缺失返回 403。
pub(super) fn require(user: &CurrentUser, code: &str) -> AppResult<()> {
    if user.has_permission(code) {
        Ok(())
    } else {
        Err(AppError::Forbidden)
    }
}

/// 返回启动时同步的插件权限定义，无数据库副作用。
pub(super) fn definitions() -> Vec<PermissionDef> {
    vec![
        PermissionDef {
            code: "iot:device:sync",
            name: "设备心跳与指令回执",
        },
        PermissionDef {
            code: "iot:device:control",
            name: "远程控制及语音审批",
        },
        PermissionDef {
            code: "iot:device:customize",
            name: "设备个性化",
        },
        PermissionDef {
            code: "iot:firmware:manage",
            name: "管理固件和升级任务",
        },
        PermissionDef {
            code: "iot:device:list",
            name: "查看设备及读数",
        },
        PermissionDef {
            code: "iot:device:add",
            name: "登记设备",
        },
        PermissionDef {
            code: "iot:reading:add",
            name: "录入监测值",
        },
        PermissionDef {
            code: "iot:alarm:ack",
            name: "确认告警",
        },
    ]
}

// 权限码常量（由 scripts/gen-perm-codes.mjs 生成，请勿手改）
/// `iot:alarm:ack`
pub const ALARM_ACK: &str = "iot:alarm:ack";

/// `iot:device:add`
pub const DEVICE_ADD: &str = "iot:device:add";

/// `iot:device:control`
pub const DEVICE_CONTROL: &str = "iot:device:control";

/// `iot:device:customize`
pub const DEVICE_CUSTOMIZE: &str = "iot:device:customize";

/// `iot:device:list`
pub const DEVICE_LIST: &str = "iot:device:list";

/// `iot:device:sync`
pub const DEVICE_SYNC: &str = "iot:device:sync";

/// `iot:firmware:manage`
pub const FIRMWARE_MANAGE: &str = "iot:firmware:manage";

/// `iot:reading:add`
pub const READING_ADD: &str = "iot:reading:add";
