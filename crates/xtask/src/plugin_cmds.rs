//! `cargo xtask new-plugin <id>`：生成最小插件骨架
//! （Cargo.toml、lib.rs、初始迁移、CONTEXT.md），业务代码由人/AI 按 CONTEXT 填写。

use std::fs;

use crate::workspace_root;
// =============================================================================
// new-plugin
// =============================================================================

/// 生成插件骨架。
///
/// 生成内容刻意保持最小，但包含所有"必须有的东西"：
/// Cargo.toml、lib.rs（trait 实现 + 注册）、迁移文件。
///
/// 为什么不生成业务代码：业务必须由人写 Spec、AI 填规则，
/// 自动生成的业务代码是负债（见 docs/07 第 9 节）。
pub fn new_plugin(id: &str) -> Result<(), String> {
    // 与内核 `validate_identifier` 保持一致的命名约束。
    let valid = !id.is_empty()
        && id.len() <= 63
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !valid {
        return Err("插件 id 只能包含小写字母、数字、下划线，且长度 ≤ 63".into());
    }

    let root = workspace_root();
    let dir = root.join("plugins").join(id);
    if dir.exists() {
        return Err(format!("目录已存在: {}", dir.display()));
    }

    fs::create_dir_all(dir.join("src")).map_err(|e| e.to_string())?;
    fs::create_dir_all(dir.join("migrations")).map_err(|e| e.to_string())?;

    let crate_name = format!("plugin-{}", id.replace('_', "-"));

    // ---- Cargo.toml ----
    let cargo_toml = format!(
        r#"[package]
name = "{crate_name}"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
description = "{id} 插件"

[dependencies]
kernel = {{ workspace = true }}
axum = {{ workspace = true }}
sqlx = {{ workspace = true }}
serde = {{ workspace = true }}
uuid = {{ workspace = true }}
chrono = {{ workspace = true }}
inventory = {{ workspace = true }}
tracing = {{ workspace = true }}
anyhow = {{ workspace = true }}
"#
    );
    fs::write(dir.join("Cargo.toml"), cargo_toml).map_err(|e| e.to_string())?;

    // ---- lib.rs ----
    let lib_rs = format!(
        r#"//! {id} 插件。
//!
//! 由 `cargo xtask new-plugin` 生成。请按 `plugins/demo` 的结构补充：
//! `api/`（HTTP）、`service/`（业务规则与事务）、`repo/`（SQL）、`domain/`（实体）。

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use kernel::prelude::*;

/// 插件元信息。
const PLUGIN_ID: &str = "{id}";
const PLUGIN_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 本插件的迁移（编译期内嵌）。
static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// 插件实现。
///
/// 结构体刻意命名为 `PluginImpl` 而不是 `Plugin`：
/// 因为 `use kernel::prelude::*` 已经把 `Plugin` trait 引入作用域，
/// 同名会造成 E0255（名称冲突）。生成器必须一次生成可编译的代码。
pub struct PluginImpl;

impl kernel::plugin::Plugin for PluginImpl {{
    fn meta(&self) -> PluginMeta {{
        PluginMeta {{
            id: PLUGIN_ID,
            name: "{id}",
            version: PLUGIN_VERSION,
            depends_on: &[],
            order: 100,
        }}
    }}

    fn migrations(&self) -> Option<&'static sqlx::migrate::Migrator> {{
        Some(&MIGRATOR)
    }}

    fn routes(&self) -> Router<AppState> {{
        router()
    }}
}}

/// 路由表：挂载到 `/api/{id}`。
pub fn router() -> Router<AppState> {{
    Router::new().route("/ping", get(ping))
}}

/// 连通性探测。
async fn ping(_user: CurrentUser) -> ApiResult<&'static str> {{
    Ok(ApiResponse::new("pong"))
}}

inventory::submit! {{
    kernel::plugin::PluginRegistration {{ create: || Box::new(PluginImpl) }}
}}
"#
    );
    fs::write(dir.join("src").join("lib.rs"), lib_rs).map_err(|e| e.to_string())?;

    // ---- 初始迁移 ----
    let migration = format!(
        r#"-- {id} 插件初始迁移
-- 注意：本文件一旦发布不可修改，只能新增迁移文件。

CREATE TABLE IF NOT EXISTS {id}_example (
    id          uuid        PRIMARY KEY,
    tenant_id   uuid        NOT NULL,
    name        varchar(64) NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    created_by  uuid        NOT NULL,
    deleted_at  timestamptz,
    version     integer     NOT NULL DEFAULT 1
);

ALTER TABLE {id}_example ENABLE ROW LEVEL SECURITY;
ALTER TABLE {id}_example FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON {id}_example;
CREATE POLICY tenant_isolation ON {id}_example
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
"#
    );
    fs::write(dir.join("migrations").join("0001_init.sql"), migration)
        .map_err(|e| e.to_string())?;

    let context =
        format!("# {id} 领域上下文\n\n## 术语与边界\n\n## 数据表与状态\n\n## 权限、接口和事件\n");
    fs::write(dir.join("CONTEXT.md"), context).map_err(|e| e.to_string())?;

    println!("✅ 已生成插件: {}", dir.display());
    println!("\n还需要两步（缺一不可）：");
    println!("  1) 在 apps/server/Cargo.toml 的 [dependencies] 增加：");
    println!("     {crate_name} = {{ path = \"../../plugins/{id}\" }}");
    println!(
        "  2) 在 apps/server/src/main.rs 顶部加一行强制链接：
     use {} as _;   // 链接器会丢弃未被引用的 crate",
        crate_name.replace('-', "_")
    );
    println!("\n然后在插件目录填写 CONTEXT.md（领域术语/表/权限点/事件），再写业务。");
    Ok(())
}
