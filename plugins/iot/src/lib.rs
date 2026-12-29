//! 设备监测插件装配，仅注册本域路由、迁移与授权声明。
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod api;
mod console;
mod control;
mod control_db;
mod control_types;
mod model;
mod perm;
mod realtime;
mod repository;
mod service;
mod socket;
pub use realtime::attach;

use kernel::plugin::MenuDef;
use kernel::prelude::*;
use utoipa::OpenApi;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// 设备监测插件入口。
pub struct IotPlugin;

impl Plugin for IotPlugin {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "iot",
            name: "设备监测",
            version: env!("CARGO_PKG_VERSION"),
            depends_on: &[],
            order: 40,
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
            title: "设备监测",
            path: "/iot/devices",
            icon: "iot",
            perm: Some(perm::DEVICE_LIST),
            parent: None,
            sort: 40,
        }]
    }
}

inventory::submit! { PluginRegistration { create: || Box::new(IotPlugin) } }
