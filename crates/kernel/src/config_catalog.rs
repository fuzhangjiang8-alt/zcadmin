//! 参数配置目录：内置参数清单、模块划分、启动时同步与读取助手。
//!
//! # 边界
//!
//! - 目录只声明“有哪些参数、默认值、值类型与展示信息”，**值**仍存在 `sys.sys_config`，
//!   由有权限的管理员按租户修改；
//! - 启动时同步（[`sync_catalog`]）只补缺与刷新元数据，**不覆盖已保存的值与 `is_public`**；
//! - 读取助手在已有租户上下文的连接上执行（FORCE RLS 生效），缺省回退到目录默认值；
//! - 读取失败不阻断业务：非法/越界值按 clamp 或默认值处理，与“配置写错就把业务打死”相反。
//!
//! # 新增参数
//!
//! 1. 在 [`CATALOG`] 增加一条（键、模块、默认值、类型、备注、排序）；
//! 2. 在对应业务路径用 [`get_i64`] / [`get_bool`] / [`get_string`] 读取；
//! 3. 执行一次启动或 `--migrate-only`，缺的键会自动补到各租户。

use crate::error::AppError;

mod store;

pub use store::{get_bool, get_i64, get_string, sync_catalog, sync_tenant};

/// 参数值类型，决定保存前校验与前端表单控件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigValueType {
    /// 任意文本。
    String,
    /// 整数。
    Number,
    /// 布尔（`true` / `false`）。
    Boolean,
    /// JSON 文本。
    Json,
}

impl ConfigValueType {
    /// 数据库枚举值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Number => "number",
            Self::Boolean => "boolean",
            Self::Json => "json",
        }
    }

    /// 解析数据库枚举值；未知取值按字符串处理。
    pub fn parse(raw: &str) -> Self {
        match raw {
            "number" => Self::Number,
            "boolean" => Self::Boolean,
            "json" => Self::Json,
            _ => Self::String,
        }
    }
}

/// 模块定义（前端分组与筛选使用）。
#[derive(Debug, Clone, Copy)]
pub struct ModuleDef {
    /// 模块编码。
    pub code: &'static str,
    /// 模块中文名。
    pub name: &'static str,
}

/// 参数模块清单，顺序即页面展示顺序。
pub const MODULES: &[ModuleDef] = &[
    ModuleDef {
        code: "site",
        name: "站点与品牌",
    },
    ModuleDef {
        code: "crm",
        name: "客户管理",
    },
    ModuleDef {
        code: "workflow",
        name: "审批流程",
    },
    ModuleDef {
        code: "iot",
        name: "物联网",
    },
    ModuleDef {
        code: "im",
        name: "即时通讯",
    },
    ModuleDef {
        code: "file",
        name: "文件与存储",
    },
    ModuleDef {
        code: "notify",
        name: "通知与消息",
    },
    ModuleDef {
        code: "export",
        name: "导入导出",
    },
    ModuleDef {
        code: "system",
        name: "系统与运维",
    },
];

/// 模块中文名；未知模块返回编码本身。
pub fn module_name(code: &str) -> &str {
    MODULES
        .iter()
        .find(|m| m.code == code)
        .map(|m| m.name)
        .unwrap_or(code)
}

/// 内置参数定义。
#[derive(Debug, Clone, Copy)]
pub struct ConfigDef {
    /// 配置键（租户内唯一）。
    pub key: &'static str,
    /// 所属模块编码。
    pub module: &'static str,
    /// 展示名称。
    pub name: &'static str,
    /// 默认值（首次同步写入）。
    pub default_value: &'static str,
    /// 值类型。
    pub value_type: ConfigValueType,
    /// 是否允许前端读取（`/api/system/configs/public`）。
    pub is_public: bool,
    /// 模块内排序号。
    pub sort: i32,
    /// 说明：这项参数实际影响什么。
    pub remark: &'static str,
}

/// 常量构造内置参数定义（让清单保持一行一条，便于按模块查阅）。
#[allow(clippy::too_many_arguments)]
const fn def(
    key: &'static str,
    module: &'static str,
    name: &'static str,
    default_value: &'static str,
    value_type: ConfigValueType,
    is_public: bool,
    sort: i32,
    remark: &'static str,
) -> ConfigDef {
    ConfigDef {
        key,
        module,
        name,
        default_value,
        value_type,
        is_public,
        sort,
        remark,
    }
}

/// 内置参数清单。
///
/// 只登记**有真实消费方**的键：每条都能在源码里找到读取点，不登记“先占坑”的空参数。
/// 备注括号里的数字是读取时的合法区间，越界按 clamp 收敛。
#[rustfmt::skip]
pub const CATALOG: &[ConfigDef] = &[
    // ---- 站点与品牌（is_public，登录页与布局直接展示） ----
    def("site.title", "site", "站点标题", "zcadmin", ConfigValueType::String, true, 10, "浏览器标题、登录页与侧边栏展示的系统名称"),
    def("site.subtitle", "site", "站点副标题", "企业级一体化管理平台", ConfigValueType::String, true, 20, "登录页品牌副标题与欢迎语"),
    def("site.copyright", "site", "版权信息", "© 2026 卓才智能科技有限公司 版权所有", ConfigValueType::String, true, 30, "登录页与页面底部展示的版权文案"),
    def("site.icp", "site", "ICP 备案号", "", ConfigValueType::String, true, 40, "页面底部备案号，留空时不展示"),
    def("support.hotline", "site", "客服热线", "400-800-1234", ConfigValueType::String, true, 50, "登录页与帮助入口展示的服务电话"),
    def("support.email", "site", "客服邮箱", "support@zhuocai.cn", ConfigValueType::String, true, 60, "登录页与帮助入口展示的服务邮箱"),
    // ---- 客户管理 ----
    def("crm.opportunity.stuck_days", "crm", "商机卡单阈值（天）", "14", ConfigValueType::Number, false, 10, "商机停留同一阶段超过该天数视为卡单，卡单接口未显式传 days 时使用（1~365）"),
    def("crm.activity.reminder_advance_minutes", "crm", "跟进提前提醒（分钟）", "0", ConfigValueType::Number, false, 20, "下一次联系到期前多少分钟开始提醒，0 表示到期后才提醒（0~10080）"),
    def("crm.export.max_rows", "crm", "客户导出上限（行）", "5000", ConfigValueType::Number, false, 30, "单次客户 Excel 导出的最大行数，超出时要求按筛选条件分批（1~50000）"),
    def("crm.import.max_rows", "crm", "实体导入上限（行）", "2000", ConfigValueType::Number, false, 40, "联系人/商机/合同/回款单次 Excel 导入的最大行数（1~20000）"),
    // ---- 审批流程 ----
    def("workflow.default_step_timeout_hours", "workflow", "默认步骤时限（小时）", "0", ConfigValueType::Number, false, 10, "流程步骤未单独设置时限时使用的默认时限，0 表示不设时限（0~8760）"),
    // ---- 物联网 ----
    def("iot.device.offline_seconds", "iot", "设备离线判定（秒）", "180", ConfigValueType::Number, false, 10, "超过该时长未收到设备心跳即判定离线（30~3600）"),
    // ---- 即时通讯 ----
    def("im.message.page_size", "im", "消息每页条数", "30", ConfigValueType::Number, false, 10, "单聊历史消息每页加载条数（1~100）"),
    def("im.peer.page_size", "im", "会话每页条数", "20", ConfigValueType::Number, false, 20, "会话与联系人列表每页加载条数（1~100）"),
    // ---- 文件与存储 ----
    def("file.upload.max_mb", "file", "单文件上传上限（MB）", "0", ConfigValueType::Number, false, 10, "0 表示跟随部署配置；大于 0 时取它与部署配置的较小值（0~1024）"),
    // ---- 通知与消息 ----
    def("notify.retry.max_attempts", "notify", "通知投递最大尝试次数", "5", ConfigValueType::Number, false, 10, "外部渠道通知投递失败后的最大尝试次数，超过后标记为死信（1~20）"),
    // ---- 导入导出 ----
    def("export.task.retention_days", "export", "导出任务保留天数", "30", ConfigValueType::Number, false, 10, "已完成/失败的导出任务与产物保留天数，到期后清理（1~365）"),
    def("export.task.stale_minutes", "export", "中断任务收尾阈值（分钟）", "15", ConfigValueType::Number, false, 20, "服务启动时把超过该时长仍未完成的导出任务置为失败（1~1440）"),
    def("export.max_inflight_tasks", "export", "并发导出任务上限", "5", ConfigValueType::Number, false, 30, "同一用户同时进行中的导出任务上限（1~50）"),
];

/// 按类型校验参数值（保存前调用）。
pub fn validate_value(value_type: &str, value: &str) -> Result<(), AppError> {
    match ConfigValueType::parse(value_type) {
        ConfigValueType::String => Ok(()),
        ConfigValueType::Number => value
            .trim()
            .parse::<i64>()
            .map(|_| ())
            .map_err(|_| AppError::Validation("该参数必须是整数".into())),
        ConfigValueType::Boolean => match value.trim() {
            "true" | "false" => Ok(()),
            _ => Err(AppError::Validation("该参数只能是 true 或 false".into())),
        },
        ConfigValueType::Json => serde_json::from_str::<serde_json::Value>(value)
            .map(|_| ())
            .map_err(|_| AppError::Validation("该参数必须是合法 JSON".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_keys_are_unique_and_modules_known() {
        let mut keys: Vec<&str> = CATALOG.iter().map(|d| d.key).collect();
        keys.sort_unstable();
        let before = keys.len();
        keys.dedup();
        assert_eq!(before, keys.len(), "配置目录存在重复键");
        for def in CATALOG {
            assert!(
                MODULES.iter().any(|m| m.code == def.module),
                "未登记的模块: {}",
                def.module
            );
            validate_value(def.value_type.as_str(), def.default_value)
                .unwrap_or_else(|e| panic!("{} 默认值不合法: {e}", def.key));
        }
    }

    #[test]
    fn value_type_validation_rejects_bad_values() {
        assert!(validate_value("number", " 42 ").is_ok());
        assert!(validate_value("number", "abc").is_err());
        assert!(validate_value("boolean", "true").is_ok());
        assert!(validate_value("boolean", "1").is_err());
        assert!(validate_value("json", "{\"a\":1}").is_ok());
        assert!(validate_value("json", "{").is_err());
        assert!(validate_value("string", "任意文本").is_ok());
    }
}
