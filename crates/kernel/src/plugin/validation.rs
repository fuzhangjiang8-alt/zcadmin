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
        let group = format!("/{id}");
        for menu in plugin.menus() {
            // 允许插件声明自己的一级分组 `/{id}`（如 CRM 与「系统管理」同级的独立菜单），
            // 其余菜单必须位于 `/{id}/` 之下；父菜单只能引用本插件路径。
            let in_domain = menu.path == group
                || (menu.path.starts_with(&prefix) && menu.path.len() > prefix.len());
            anyhow::ensure!(
                in_domain && paths.insert(menu.path),
                "插件 {id} 菜单路径无效或重复: {}",
                menu.path
            );
            if let Some(parent) = menu.parent {
                anyhow::ensure!(
                    parent == group || parent.starts_with(&prefix),
                    "插件 {id} 菜单父节点越界: {parent}"
                );
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::{MenuDef, PermissionDef, PluginMeta};

    struct MenuPlugin(Vec<MenuDef>);

    impl Plugin for MenuPlugin {
        fn meta(&self) -> PluginMeta {
            PluginMeta {
                id: "crm",
                name: "crm",
                version: "0",
                depends_on: &[],
                order: 0,
            }
        }
        fn permissions(&self) -> Vec<PermissionDef> {
            vec![PermissionDef {
                code: "crm:customer:list",
                name: "list",
            }]
        }
        fn menus(&self) -> Vec<MenuDef> {
            self.0.clone()
        }
    }

    fn menu(path: &'static str, parent: Option<&'static str>) -> MenuDef {
        MenuDef {
            title: "t",
            path,
            icon: "i",
            perm: None,
            parent,
            sort: 0,
        }
    }

    fn check(menus: Vec<MenuDef>) -> anyhow::Result<()> {
        validate(&[Box::new(MenuPlugin(menus)) as Box<dyn Plugin>])
    }

    #[test]
    fn plugin_may_declare_own_group_and_children() {
        assert!(check(vec![
            menu("/crm", None),
            menu("/crm/customers", Some("/crm"))
        ])
        .is_ok());
    }

    #[test]
    fn rejects_foreign_paths_and_parents() {
        assert!(check(vec![menu("/crmx", None)]).is_err());
        assert!(check(vec![menu("/system/users", None)]).is_err());
        assert!(check(vec![menu("/crm/a", Some("/system"))]).is_err());
        assert!(check(vec![menu("/crm", None), menu("/crm", None)]).is_err());
    }
}
