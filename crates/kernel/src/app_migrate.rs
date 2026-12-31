//! 仅迁移模式（ADR-0012 `--migrate-only`）：DDL 连接执行全部迁移与种子后退出。

use crate::config::Config;
use crate::{db, plugin, system};
use sqlx::migrate::Migrator;

pub(crate) static KERNEL_MIGRATOR: Migrator = sqlx::migrate!("./migrations");

/// 仅迁移模式（`--migrate-only`，ADR-0012）：以 DDL 连接执行全部 schema 迁移、
/// 权限/菜单同步与种子后退出，供发布流水线或 K8s initContainer 使用。
/// 连接串优先取 `MIGRATION_DATABASE_URL`，缺失时回退 `config.database.url`。
pub async fn migrate_only(config: Config) -> anyhow::Result<()> {
    crate::metrics::install();
    let plugins = plugin::load_enabled_plugins(&config.plugins.disabled)?;
    plugin::validate(&plugins)?;
    let mut cfg = config.database.clone();
    if let Ok(url) = std::env::var("MIGRATION_DATABASE_URL") {
        if !url.trim().is_empty() {
            cfg.url = url;
        }
    }
    let pool = db::connect(&cfg).await?;
    db::ensure_schema(&pool, "sys").await?;
    db::run_migrations(&pool, "sys", &KERNEL_MIGRATOR).await?;
    for p in &plugins {
        let meta = p.meta();
        db::ensure_schema(&pool, meta.id).await?;
        if let Some(migrator) = p.migrations() {
            db::run_migrations(&pool, meta.id, migrator).await?;
        }
        system::sync_plugin_permissions(&pool, meta.id, &p.permissions()).await?;
        system::sync_plugin_menus(&pool, &p.menus()).await?;
    }
    system::ensure_seed(&pool, &config.auth).await?;
    system::ensure_default_dicts(&pool).await?;
    crate::config_catalog::sync_catalog(&pool).await?;
    system::ensure_default_menus(&pool).await?;
    system::ensure_default_alert_rules(&pool).await?;
    pool.close().await;
    tracing::info!("--migrate-only 完成，进程退出");
    Ok(())
}
