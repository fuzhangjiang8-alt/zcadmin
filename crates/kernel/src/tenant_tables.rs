//! 租户数据表发现：为租户导出与物理清理提供同一口径的「受管 schema / 租户表」清单。
//!
//! 边界：只读系统目录，不读写业务数据；不按运行期启用集合推导。
//! 关键约束：受管 schema = 含 `_sqlx_migrations` 版本表的 schema。内核与每个插件都经
//! [`crate::db::run_migrations`] 在自身 schema 内落版本表，因此新插件接入后自动纳入；
//! 已禁用或已编译裁剪、但 schema 仍在库里的插件同样纳入，保证退租清理不遗留数据。

use sqlx::PgPool;

/// 查询全部受管 schema（按名称排序）。
///
/// 返回含 `_sqlx_migrations` 表的 schema 名，排除 `public` 与系统 schema。
/// 失败：数据库查询错误原样返回；无副作用。
pub async fn managed_schemas(pool: &PgPool) -> Result<Vec<String>, sqlx::Error> {
    // 只认迁移器落的版本表；public 下的同名表多来自工具默认行为，不视为受管业务 schema。
    sqlx::query_scalar(
        r#"
        SELECT n.nspname::text
        FROM pg_class c
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE c.relname = '_sqlx_migrations'
          AND c.relkind IN ('r', 'p')
          AND n.nspname <> 'public'
          AND n.nspname <> 'information_schema'
          AND n.nspname NOT LIKE 'pg\_%'
        ORDER BY 1
        "#,
    )
    .fetch_all(pool)
    .await
}

/// 查询受管 schema 中带 `tenant_id` 列的表（`schema.table`，标识符已由 PostgreSQL 安全引用）。
///
/// 排除 `sys.sys_tenant` 自身与分区子表（分区父表已覆盖）。
/// 返回值同时附带本次使用的受管 schema 列表，供外键分析等同口径查询复用。
/// 失败：数据库查询错误原样返回；无副作用。
pub async fn tenant_tables(pool: &PgPool) -> Result<(Vec<String>, Vec<String>), sqlx::Error> {
    let schemas = managed_schemas(pool).await?;
    let tables = sqlx::query_scalar(
        r#"
        SELECT format('%I.%I', n.nspname, c.relname)
        FROM pg_class c
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname::text = ANY($1)
          AND c.relkind IN ('r', 'p')
          AND NOT c.relispartition
          AND NOT (n.nspname = 'sys' AND c.relname = 'sys_tenant')
          AND EXISTS (
              SELECT 1 FROM information_schema.columns col
              WHERE col.table_schema = n.nspname
                AND col.table_name = c.relname
                AND col.column_name = 'tenant_id'
          )
        ORDER BY n.nspname, c.relname
        "#,
    )
    .bind(&schemas)
    .fetch_all(pool)
    .await?;
    Ok((schemas, tables))
}
