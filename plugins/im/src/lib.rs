//! 站内聊天插件装配，仅注册本域路由、迁移与授权声明。
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod api;
mod cipher;
mod model;
mod perm;
mod repository;
mod service;

use kernel::plugin::MenuDef;
use kernel::prelude::*;
use utoipa::OpenApi;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// 站内聊天插件入口。
pub struct ImPlugin;

impl Plugin for ImPlugin {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "im",
            name: "站内聊天",
            version: env!("CARGO_PKG_VERSION"),
            depends_on: &[],
            order: 41,
        }
    }
    fn migrations(&self) -> Option<&'static sqlx::migrate::Migrator> {
        Some(&MIGRATOR)
    }
    fn routes(&self) -> Router<AppState> {
        api::router()
    }
    fn openapi(&self) -> Option<utoipa::openapi::OpenApi> {
        Some(api::Api::openapi())
    }
    fn permissions(&self) -> Vec<PermissionDef> {
        perm::definitions()
    }
    fn menus(&self) -> Vec<MenuDef> {
        vec![MenuDef {
            title: "站内聊天",
            path: "/im/messages",
            icon: "im",
            perm: Some(perm::MESSAGE_LIST),
            parent: None,
            sort: 41,
        }]
    }
}

inventory::submit! { PluginRegistration { create: || Box::new(ImPlugin) } }
