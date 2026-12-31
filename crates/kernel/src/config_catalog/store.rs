//! 参数配置目录的同步与读取助手（`config_catalog` 的存储层）。
//!
//! 边界：只读写 `sys.sys_config`；清单与类型定义在父模块 `config_catalog`。
//! 所有函数都要求调用方已具备租户上下文（FORCE RLS）：同步走租户事务，读取在已有连接上执行。

use super::{ConfigDef, CATALOG};
use crate::error::AppError;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

/// 同步单个租户的配置目录（可在租户事务内调用，幂等）。
///
/// 只补缺与刷新元数据（名称/模块/类型/备注/排序/内置标记），不覆盖已保存的值与公开标记。
pub async fn sync_tenant(conn: &mut PgConnection, tenant_id: Uuid) -> Result<(), AppError> {
    for def in CATALOG {
        insert_missing(conn, tenant_id, def).await?;
        refresh_meta(conn, tenant_id, def).await?;
    }
    Ok(())
}

async fn insert_missing(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    def: &ConfigDef,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO sys.sys_config
            (id, tenant_id, key, value, name, remark, is_public, module, value_type, is_system, sort)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, true, $10)
         ON CONFLICT (tenant_id, key) WHERE deleted_at IS NULL DO NOTHING",
    )
    .bind(Uuid::now_v7())
    .bind(tenant_id)
    .bind(def.key)
    .bind(def.default_value)
    .bind(def.name)
    .bind(def.remark)
    .bind(def.is_public)
    .bind(def.module)
    .bind(def.value_type.as_str())
    .bind(def.sort)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

async fn refresh_meta(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    def: &ConfigDef,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE sys.sys_config
            SET name = $3, remark = $4, module = $5, value_type = $6, is_system = true, sort = $7
          WHERE tenant_id = $1 AND key = $2 AND deleted_at IS NULL",
    )
    .bind(tenant_id)
    .bind(def.key)
    .bind(def.name)
    .bind(def.remark)
    .bind(def.module)
    .bind(def.value_type.as_str())
    .bind(def.sort)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 为所有活跃租户同步配置目录（启动与 `--migrate-only` 调用，幂等）。
pub async fn sync_catalog(pool: &PgPool) -> anyhow::Result<()> {
    let tenants: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM sys.sys_tenant WHERE deleted_at IS NULL ORDER BY id")
            .fetch_all(pool)
            .await?;
    for tenant_id in tenants {
        let mut tx = crate::tenant::TenantTx::begin_tenant(pool, tenant_id).await?;
        sync_tenant(&mut tx, tenant_id).await?;
        tx.commit().await?;
    }
    Ok(())
}

async fn raw_value(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    key: &str,
) -> Result<Option<String>, AppError> {
    let value: Option<String> = sqlx::query_scalar(
        "SELECT value FROM sys.sys_config WHERE tenant_id = $1 AND key = $2 AND deleted_at IS NULL",
    )
    .bind(tenant_id)
    .bind(key)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(value)
}

/// 读取字符串参数；未配置时返回默认值。
pub async fn get_string(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    key: &str,
    default: &str,
) -> Result<String, AppError> {
    Ok(raw_value(conn, tenant_id, key)
        .await?
        .unwrap_or_else(|| default.to_string()))
}

/// 读取整数参数；未配置、解析失败时返回默认值，越界时收敛到 `[min, max]`。
pub async fn get_i64(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    key: &str,
    default: i64,
    min: i64,
    max: i64,
) -> Result<i64, AppError> {
    Ok(raw_value(conn, tenant_id, key)
        .await?
        .and_then(|raw| raw.trim().parse::<i64>().ok())
        .unwrap_or(default)
        .clamp(min, max))
}

/// 读取布尔参数；未配置或无法识别时返回默认值。
pub async fn get_bool(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    key: &str,
    default: bool,
) -> Result<bool, AppError> {
    Ok(
        match raw_value(conn, tenant_id, key)
            .await?
            .as_deref()
            .map(str::trim)
        {
            Some("true") => true,
            Some("false") => false,
            _ => default,
        },
    )
}
