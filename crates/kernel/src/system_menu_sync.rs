//! 插件菜单同步：把插件 `MenuDef` 幂等写入每个租户的菜单表。
//!
//! 边界：只处理菜单同步；菜单 CRUD 在 `system_menus_admin`。
//! 关键约束：按「租户 × 路径」判重，父菜单通过路径解析。

use uuid::Uuid;

/// 同步插件声明的菜单（幂等）。
///
/// 按「租户 × 路径」判断是否已存在；父菜单通过路径解析。
/// 这样插件升级新增菜单时，老租户下次启动会自动补上。
pub async fn sync_plugin_menus(
    pool: &sqlx::PgPool,
    menus: &[crate::plugin::MenuDef],
) -> anyhow::Result<()> {
    let tenants: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM sys.sys_tenant WHERE deleted_at IS NULL")
            .fetch_all(pool)
            .await?;

    for tenant_id in tenants {
        let mut tx = crate::tenant::TenantTx::begin_tenant(pool, tenant_id).await?;
        insert_plugin_menus(&mut tx, tenant_id, menus).await?;
        tx.commit().await?;
    }
    Ok(())
}

/// 向目标租户插入尚不存在的菜单，调用方需提供该租户的事务上下文。
///
/// 已存在的菜单不覆盖标题/图标/排序（保留租户自定义）；唯一例外是「归组」：
/// 若存量菜单仍挂在插件默认一级分组、而插件现在声明了更具体的父分组，则把它挂过去，
/// 保证插件升级引入二级分组后老租户菜单结构一致。已被管理员挂到其他父菜单的不动。
pub(crate) async fn insert_plugin_menus(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    menus: &[crate::plugin::MenuDef],
) -> Result<(), sqlx::Error> {
    for m in menus {
        sqlx::query(
            r#"
                INSERT INTO sys.sys_menu (id, tenant_id, parent_id, title, path, icon, perm, sort)
                VALUES ($8, $1,
                       (SELECT p.id FROM sys.sys_menu p WHERE p.tenant_id = $1 AND p.path = $6),
                       $2, $3, $4, $5, $7)
                ON CONFLICT (tenant_id, path) DO UPDATE
                    SET parent_id = EXCLUDED.parent_id
                    WHERE EXCLUDED.parent_id IS NOT NULL
                      AND EXCLUDED.parent_id <> sys.sys_menu.id
                      AND (
                            sys.sys_menu.parent_id IS NULL
                         OR sys.sys_menu.parent_id = (
                                SELECT default_group.id
                                FROM sys.sys_menu default_group
                                WHERE default_group.tenant_id = $1
                                  AND default_group.path = '/' || split_part(EXCLUDED.path, '/', 2)
                            )
                      )
                "#,
        )
        .bind(tenant_id)
        .bind(m.title)
        .bind(m.path)
        .bind(m.icon)
        .bind(m.perm)
        .bind(m.parent)
        .bind(m.sort)
        .bind(Uuid::now_v7())
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}
