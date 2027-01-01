//! CRM 插件。
//!
//! # 业务范围
//!
//! 客户主数据、联系人、商机、合同、回款、公海池和销售统计。
//! 业务写入通过租户事务、数据范围、审计和事务 Outbox 保持一致。
//!
//! # 为什么这个插件是「样板」
//!
//! 它完整演示了一个业务插件应有的三件事：
//! 1. 独立 schema（`crm`）与迁移；
//! 2. 声明权限点，由内核自动落库；
//! 3. 所有查询带数据权限过滤（复用登录用户的范围）。
//!
//! 新插件照抄这个结构即可（见 `plugins/demo` 的最小版）。

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod activity;
mod activity_read;
mod activity_reminder;
mod activity_repository;
mod activity_service;
mod activity_types;
pub mod api;
mod api_customer_delete;
mod api_customer_write;
mod api_customers;
mod api_dashboard;
mod api_metrics;
mod api_relations;
mod api_stage;
mod business_values;
mod contact;
mod contact_read;
mod contact_types;
mod contract;
mod contract_read;
mod contract_types;
mod customer_transfer;
mod excel;
mod excel_export;
mod excel_import;
mod export;
mod export_contacts;
mod import;
mod import_contacts;
mod import_contracts;
mod import_opportunities;
mod import_payments;
pub mod model;
mod opportunity;
mod opportunity_read;
mod opportunity_types;
mod outbox_handlers;
mod payment;
mod payment_read;
mod payment_types;
mod payment_validate;
mod perm;
mod routes;
mod sensitive;
mod sensitive_enc;
mod sensitive_rows;

use kernel::prelude::*;
use utoipa::OpenApi;

/// 本插件的迁移（编译期内嵌）。
static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// 插件实现。
pub struct CrmPlugin;

impl kernel::plugin::Plugin for CrmPlugin {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "crm",
            name: "客户管理",
            version: env!("CARGO_PKG_VERSION"),
            // 依赖内核身份域（用户/部门），不是插件，因此这里为空
            depends_on: &[],
            order: 200,
        }
    }

    fn migrations(&self) -> Option<&'static sqlx::migrate::Migrator> {
        Some(&MIGRATOR)
    }

    fn routes(&self) -> Router<AppState> {
        routes::router()
    }

    /// 权限点：由内核在启动时 upsert 到 `sys_permission`。
    fn permissions(&self) -> Vec<kernel::plugin::PermissionDef> {
        perm::definitions()
    }

    /// 侧边栏菜单：内核会按租户幂等落库。
    ///
    /// 与「系统管理」同级的独立一级分组 `/crm`，业务页面挂在其下（ADR-0017 附注）。
    /// 分组必须排在首位：子菜单按路径解析父节点，父节点须先落库。
    fn menus(&self) -> Vec<kernel::plugin::MenuDef> {
        const GROUP: Option<&str> = Some("/crm");
        const FINANCE: Option<&str> = Some("/crm/finance");
        vec![
            kernel::plugin::MenuDef {
                title: "客户关系",
                path: "/crm",
                icon: "crm",
                perm: None,
                parent: None,
                sort: 20,
            },
            kernel::plugin::MenuDef {
                title: "经营看板",
                path: "/crm/dashboard",
                icon: "dashboard",
                perm: Some("crm:customer:list"),
                parent: GROUP,
                sort: 19,
            },
            kernel::plugin::MenuDef {
                title: "客户管理",
                path: "/crm/customers",
                icon: "team",
                perm: Some("crm:customer:list"),
                parent: GROUP,
                sort: 20,
            },
            kernel::plugin::MenuDef {
                title: "联系人",
                path: "/crm/contacts",
                icon: "contacts",
                perm: Some("crm:contact:list"),
                parent: GROUP,
                sort: 21,
            },
            kernel::plugin::MenuDef {
                title: "商机",
                path: "/crm/opportunities",
                icon: "rise",
                perm: Some("crm:opportunity:list"),
                parent: GROUP,
                sort: 22,
            },
            // 商机看板：与商机列表同排序号，按菜单 id（UUIDv7，后插入者靠后）排在「商机」之后。
            kernel::plugin::MenuDef {
                title: "商机看板",
                path: "/crm/board",
                icon: "pipeline",
                perm: Some("crm:opportunity:list"),
                parent: GROUP,
                sort: 22,
            },
            kernel::plugin::MenuDef {
                title: "商机漏斗",
                path: "/crm/pipeline",
                icon: "chart",
                perm: Some("crm:opportunity:list"),
                parent: GROUP,
                sort: 23,
            },
            kernel::plugin::MenuDef {
                title: "合同",
                path: "/crm/contracts",
                icon: "file",
                perm: Some("crm:contract:list"),
                parent: GROUP,
                sort: 24,
            },
            kernel::plugin::MenuDef {
                title: "财务",
                path: "/crm/finance",
                icon: "finance",
                perm: None,
                parent: GROUP,
                sort: 25,
            },
            kernel::plugin::MenuDef {
                title: "财务流水",
                path: "/crm/payments",
                icon: "money",
                perm: Some("crm:payment:list"),
                parent: FINANCE,
                sort: 1,
            },
            kernel::plugin::MenuDef {
                title: "盈亏情况",
                path: "/crm/finance/profit-loss",
                icon: "chart",
                perm: Some("crm:customer:list"),
                parent: FINANCE,
                sort: 2,
            },
        ]
    }

    /// 本插件的 OpenAPI 片段，由 `cargo xtask openapi` 合并进总契约。
    fn openapi(&self) -> Option<utoipa::openapi::OpenApi> {
        Some(routes::CrmApi::openapi())
    }
}

/// 启动 CRM 自有后台任务。
pub fn spawn_jobs(state: &AppState) {
    if state
        .config
        .plugins
        .disabled
        .iter()
        .any(|id| id.eq_ignore_ascii_case("crm"))
    {
        return;
    }
    activity_reminder::spawn(state);
}

/// 扫描并投递到期的客户跟进提醒。
///
/// 供运维任务与真库回归测试复用；按租户事务设置 RLS 上下文，
/// 返回本轮实际写入通知的条数。
pub async fn scan_activity_reminders(pool: &sqlx::PgPool) -> anyhow::Result<u64> {
    activity_reminder::scan_due(pool).await
}

inventory::submit! {
    kernel::plugin::PluginRegistration { create: || Box::new(CrmPlugin) }
}
