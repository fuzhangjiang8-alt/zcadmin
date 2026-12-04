//! 启动前校验插件标识、权限声明和菜单，防止写入冲突的元数据。

use super::Plugin;
use std::collections::HashSet;

/// 检查已排序插件的标识、权限前缀和菜单路径；发现冲突时返回启动错误。
pub fn validate(plugins: &[Box<dyn Plugin>]) -> anyhow::Result<()> {
    let mut ids = HashSet::new();
    let mut paths = HashSet::new();
    for plugin in plugins {
        let id = plugin.meta().id;
        anyhow::ensure!(
            !id.is_empty()
                && id.len() <= 63
                && id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                && !matches!(id, "sys" | "system" | "auth" | "public" | "openapi"),
            "非法或保留的插件 id: {id}"
        );
        anyhow::ensure!(ids.insert(id), "插件 id 重复: {id}");
        let mut permissions = HashSet::new();
        let prefix = format!("{id}:");
        for permission in plugin.permissions() {
            anyhow::ensure!(
                permission.code.starts_with(&prefix) && permissions.insert(permission.code),
                "插件 {id} 权限前缀不符或重复: {}",
                permission.code
            );
        }
        let prefix = format!("/{id}/");
        for menu in plugin.menus() {
            anyhow::ensure!(
                menu.path.starts_with(&prefix)
                    && menu.path.len() > prefix.len()
                    && paths.insert(menu.path),
                "插件 {id} 菜单路径无效或重复: {}",
                menu.path
            );
            if let Some(permission) = menu.perm {
                anyhow::ensure!(
                    permissions.contains(permission),
                    "插件 {id} 菜单引用未声明的本域权限: {permission}"
                );
            }
        }
    }
    Ok(())
}
