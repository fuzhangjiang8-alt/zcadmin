//! 站内聊天权限定义，常量由统一生成器维护。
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
            code: "im:message:list",
            name: "查看本人会话",
        },
        PermissionDef {
            code: "im:message:send",
            name: "查找联系人并发送消息",
        },
        PermissionDef {
            code: "im:message:read",
            name: "发送已读回执",
        },
        PermissionDef {
            code: "im:message:recall",
            name: "撤回本人消息",
        },
    ]
}

// 权限码常量（由 scripts/gen-perm-codes.mjs 生成，请勿手改）
/// `im:message:list`
pub const MESSAGE_LIST: &str = "im:message:list";

/// `im:message:read`
pub const MESSAGE_READ: &str = "im:message:read";

/// `im:message:recall`
pub const MESSAGE_RECALL: &str = "im:message:recall";

/// `im:message:send`
pub const MESSAGE_SEND: &str = "im:message:send";
