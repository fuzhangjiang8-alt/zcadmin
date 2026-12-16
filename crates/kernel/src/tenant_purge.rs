//! 已删除租户的物理清理。
//!
//! 只清理 `deleted_at` 超过保留期的租户；按外键依赖从叶子表向父表删除，
//! 最后删除 `sys_tenant`。所有操作在租户上下文事务中执行，兼容 RLS FORCE。

use sqlx::{PgConnection, PgPool};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

// 已安装或曾安装的业务 schema，覆盖运行期禁用及编译裁剪后仍保留的表。
const TENANT_SCHEMAS: &[&str] = &["sys", "crm", "demo", "workflow"];

/// 单个租户的清理明细。
#[derive(Debug, Clone)]
pub struct PurgeTenant {
    /// 租户编码。
    pub code: String,
    /// 租户 ID，供调用方确认预览后的目标集合。
    pub tenant_id: Uuid,
    /// 删除的用户数。
    pub users: i64,
    /// 删除的文件数。
    pub files: i64,
    /// 预览阶段按表统计的租户记录数。
    pub table_rows: BTreeMap<String, i64>,
}

/// 清理结果。
#[derive(Debug, Clone)]
pub struct PurgeOutcome {
    /// 命中的租户编码。
    pub tenants: Vec<String>,
    /// 实际删除的租户数。
    pub purged: u64,
    /// 每个租户的清理明细。
    pub details: Vec<PurgeTenant>,
}

/// 清理超过保留期的已删除租户。
pub async fn purge_deleted_tenants(
    pool: &PgPool,
    retention_days: i64,
    dry_run: bool,
) -> anyhow::Result<PurgeOutcome> {
    purge_selected_tenants(pool, retention_days, dry_run, None).await
}

/// 清理指定租户集合，省略集合时按保留期扫描所有候选租户。
pub(crate) async fn purge_selected_tenants(
    pool: &PgPool,
    retention_days: i64,
    dry_run: bool,
    tenant_ids: Option<&[Uuid]>,
) -> anyhow::Result<PurgeOutcome> {
    let retention_days = i32::try_from(retention_days)?;
    anyhow::ensure!(retention_days >= 0, "租户清理保留天数不能为负数");
    let candidates: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, code FROM sys.sys_tenant
         WHERE deleted_at IS NOT NULL
           AND deleted_at < now() - make_interval(days => $1::int)
           AND ($2::uuid[] IS NULL OR id = ANY($2))
         ORDER BY deleted_at, id",
    )
    .bind(retention_days)
    .bind(tenant_ids)
    .fetch_all(pool)
    .await?;

    if candidates.is_empty() {
        return Ok(PurgeOutcome {
            tenants: Vec::new(),
            purged: 0,
            details: Vec::new(),
        });
    }
    let tables = tenant_tables(pool).await?;
    let edges = fk_edges(pool, &tables).await?;
    let order = delete_order(&tables, &edges)?;

    let mut purged = 0;
    let mut details = Vec::new();
    for (tenant_id, code) in &candidates {
        let mut tx = crate::tenant::TenantTx::begin_tenant(pool, *tenant_id).await?;
        // 锁住租户行后重新检查保留期，恢复操作和另一轮清理必须等待当前事务结束。
        let eligible: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM sys.sys_tenant WHERE id = $1
             AND deleted_at < now() - make_interval(days => $2::int) FOR UPDATE",
        )
        .bind(tenant_id)
        .bind(retention_days)
        .fetch_optional(&mut *tx)
        .await?;
        if eligible.is_none() {
            tx.rollback().await?;
            continue;
        }
        let detail = inspect_tenant(&mut tx, *tenant_id, code, &order, dry_run).await?;
        if !dry_run {
            // 审计表有只追加触发器（迁移 0074）；租户物理清理是合法的删除路径，
            // 用事务级开关放行，提交/回滚后自动失效，不会泄漏到连接池。
            sqlx::query("SELECT set_config('app.audit_maintenance', 'on', true)")
                .execute(&mut *tx)
                .await?;
            // 同事务登记整租户目录擦除：提交后由存储 GC 幂等删除物理文件与空目录。
            crate::storage_gc::enqueue(&mut tx, &tenant_id.to_string(), true, "tenant_purge")
                .await?;
            for table in &order {
                let sql = format!("DELETE FROM {table} WHERE tenant_id = $1");
                sqlx::query(&sql).bind(tenant_id).execute(&mut *tx).await?;
            }
            sqlx::query("DELETE FROM sys.sys_tenant WHERE id = $1")
                .bind(tenant_id)
                .execute(&mut *tx)
                .await?;
            purged += 1;
        }
        tx.commit().await?;
        details.push(detail);
    }

    Ok(PurgeOutcome {
        tenants: details.iter().map(|detail| detail.code.clone()).collect(),
        purged,
        details,
    })
}

/// 预览统计全部候选表，执行阶段仅统计接口已有的用户及文件数量。
async fn inspect_tenant(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    code: &str,
    tables: &[String],
    dry_run: bool,
) -> anyhow::Result<PurgeTenant> {
    let mut table_rows = BTreeMap::new();
    let mut users = 0;
    let mut files = 0;
    for table in tables {
        let is_user = table == "sys.sys_user";
        let is_file = table == "sys.sys_file";
        if dry_run || is_user || is_file {
            let sql = format!("SELECT count(*) FROM {table} WHERE tenant_id = $1");
            let count = sqlx::query_scalar(&sql)
                .bind(tenant_id)
                .fetch_one(&mut *conn)
                .await?;
            if is_user {
                users = count;
            }
            if is_file {
                files = count;
            }
            if dry_run {
                table_rows.insert(table.clone(), count);
            }
        }
    }
    Ok(PurgeTenant {
        code: code.to_owned(),
        tenant_id,
        users,
        files,
        table_rows,
    })
}

/// 从受管 schema 中查找带租户字段的表，标识符由 PostgreSQL 安全引用。
async fn tenant_tables(pool: &PgPool) -> anyhow::Result<Vec<String>> {
    let rows = sqlx::query_scalar(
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
    .bind(TENANT_SCHEMAS)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// 查询清理范围内的外键依赖，供叶子表优先排序。
async fn fk_edges(
    pool: &PgPool,
    tables: &[String],
) -> anyhow::Result<HashMap<String, HashSet<String>>> {
    let known: HashSet<&str> = tables.iter().map(String::as_str).collect();
    let rows: Vec<(String, String)> = sqlx::query_as(
        r#"
        SELECT format('%I.%I', child_ns.nspname, child.relname),
               format('%I.%I', parent_ns.nspname, parent.relname)
        FROM pg_constraint con
        JOIN pg_class child ON child.oid = con.conrelid
        JOIN pg_namespace child_ns ON child_ns.oid = child.relnamespace
        JOIN pg_class parent ON parent.oid = con.confrelid
        JOIN pg_namespace parent_ns ON parent_ns.oid = parent.relnamespace
        WHERE con.contype = 'f'
          AND child_ns.nspname::text = ANY($1)
          AND parent_ns.nspname::text = ANY($1)
        "#,
    )
    .bind(TENANT_SCHEMAS)
    .fetch_all(pool)
    .await?;
    let mut edges: HashMap<String, HashSet<String>> = HashMap::new();
    for (child, parent) in rows {
        if child != parent && known.contains(child.as_str()) && known.contains(parent.as_str()) {
            edges.entry(parent).or_default().insert(child);
        }
    }
    Ok(edges)
}

/// 叶子表优先：没有其他表引用它的节点先删。
fn delete_order(
    tables: &[String],
    dependents: &HashMap<String, HashSet<String>>,
) -> anyhow::Result<Vec<String>> {
    let mut remaining: std::collections::BTreeSet<String> = tables.iter().cloned().collect();
    let mut order = Vec::with_capacity(tables.len());
    while !remaining.is_empty() {
        let next = remaining
            .iter()
            .find(|t| {
                dependents
                    .get(*t)
                    .map(|set| set.iter().all(|child| !remaining.contains(child)))
                    .unwrap_or(true)
            })
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("租户清理表之间存在循环外键，无法确定删除顺序"))?;
        remaining.remove(&next);
        order.push(next);
    }
    Ok(order)
}
