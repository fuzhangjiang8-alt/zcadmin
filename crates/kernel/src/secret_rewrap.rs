//! 机密字段回填与轮换（P0-2）：将遗留明文、旧版本主密钥（KEK）密文重包裹为当前主版本密文。
//!
//! # 覆盖范围
//! 1. 内核全部 6 类机密列：`sys_audit_webhook.secret`、`sys_audit_alert_subscription_config.secret`、
//!    `sys_user.mfa_secret_enc`、`sys_app_credential.secret_enc`、`sys_oidc_provider.client_secret_enc`、
//!    `sys_notify_channel.config_enc`；
//! 2. 插件机密列：通过 [`SecretRewrapRegistration`] 编译期 `inventory` 注册（如 CRM 客户/联系人密文列），
//!    保持内核不反向依赖插件；
//! 3. 存储加密文件头：由 [`rewrap_all_with_storage`] 遍历 `sys_file` 对 `ZCE1` 头部 DEK 原地重包裹。
//!
//! # 关键约束
//! - 幂等且验证完整性：无论是否旧版本，均先用 AAD 解密验证，损坏/跨行搬运数据计入 `failed`；
//! - 乐观并发：`UPDATE` 附带 `WHERE col = $old_stored`，并发修改行不会被旧值覆盖。

use crate::crypto::Crypto;
use crate::secret_field::{aad, looks_sealed, open_value, seal_value};
use crate::storage::StorageBackend;
use sqlx::PgPool;
use std::future::Future;
use std::pin::Pin;
use uuid::Uuid;

/// 回填与轮换结果统计。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RewrapStats {
    /// 重加密成功的记录/文件数。
    pub rewrapped: u64,
    /// 已是当前主版本或为空、无需改写的数量。
    pub skipped: u64,
    /// 解密校验失败而跳过的数量（需告警排查，清零前禁止下线旧密钥）。
    pub failed: u64,
}

impl RewrapStats {
    /// 合并另一组统计计数。
    pub fn merge(&mut self, other: RewrapStats) {
        self.rewrapped += other.rewrapped;
        self.skipped += other.skipped;
        self.failed += other.failed;
    }
}

/// 插件重包裹 future 类型。
pub type RewrapFuture<'a> = Pin<Box<dyn Future<Output = anyhow::Result<RewrapStats>> + Send + 'a>>;

/// 插件机密列重包裹注册项（由业务插件通过 `inventory::submit!` 提交）。
pub struct SecretRewrapRegistration {
    /// 注册标识（如 `"crm.sensitive_fields"`）。
    pub name: &'static str,
    /// 按单租户执行重包裹的函数。
    pub run_tenant: for<'a> fn(&'a PgPool, &'a Crypto, Uuid) -> RewrapFuture<'a>,
}

inventory::collect!(SecretRewrapRegistration);

struct Target {
    table: &'static str,
    col: &'static str,
    aad_label: &'static str,
    pk_col: &'static str,
    aad_col: &'static str,
}

const TARGETS: &[Target] = &[
    Target {
        table: "sys.sys_audit_webhook",
        col: "secret",
        aad_label: "sys_audit_webhook.secret",
        pk_col: "tenant_id",
        aad_col: "tenant_id",
    },
    Target {
        table: "sys.sys_audit_alert_subscription_config",
        col: "secret",
        aad_label: "sys_audit_alert_subscription_config.secret",
        pk_col: "user_id",
        aad_col: "user_id",
    },
    Target {
        table: "sys.sys_user",
        col: "mfa_secret_enc",
        aad_label: "sys_user.mfa_secret_enc",
        pk_col: "id",
        aad_col: "id",
    },
    Target {
        table: "sys.sys_app_credential",
        col: "secret_enc",
        aad_label: "sys_app_credential.secret",
        pk_col: "id",
        aad_col: "user_id",
    },
    Target {
        table: "sys.sys_oidc_provider",
        col: "client_secret_enc",
        aad_label: "sys_oidc_provider.client_secret_enc",
        pk_col: "id",
        aad_col: "id",
    },
    Target {
        table: "sys.sys_notify_channel",
        col: "config_enc",
        aad_label: "sys_notify_channel.config_enc",
        pk_col: "id",
        aad_col: "channel",
    },
];

/// 判断某个存储值是否需要重写（遗留明文或旧版本 KEK 密文）。
pub fn needs_rewrap(crypto: &Crypto, stored: &str) -> bool {
    if stored.is_empty() {
        return false;
    }
    !looks_sealed(stored) || crypto.needs_rotation(stored)
}

/// 对全部租户执行数据库机密列（内核 + 已注册插件）重包裹。
pub async fn rewrap_all(pool: &PgPool, crypto: &Crypto) -> anyhow::Result<RewrapStats> {
    rewrap_all_internal(pool, crypto, None).await
}

/// 对全部租户执行数据库机密列与本地存储 `ZCE1` 文件头 DEK 重包裹。
pub async fn rewrap_all_with_storage(
    pool: &PgPool,
    crypto: &Crypto,
    storage: &dyn StorageBackend,
) -> anyhow::Result<RewrapStats> {
    rewrap_all_internal(pool, crypto, Some(storage)).await
}

async fn rewrap_all_internal(
    pool: &PgPool,
    crypto: &Crypto,
    storage: Option<&dyn StorageBackend>,
) -> anyhow::Result<RewrapStats> {
    let tenants: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM sys.sys_tenant")
        .fetch_all(pool)
        .await?;
    let mut stats = RewrapStats::default();
    for tenant in tenants {
        for target in TARGETS {
            rewrap_target(pool, crypto, tenant, target, &mut stats).await?;
        }
        for plugin_reg in inventory::iter::<SecretRewrapRegistration> {
            match (plugin_reg.run_tenant)(pool, crypto, tenant).await {
                Ok(sub) => stats.merge(sub),
                Err(error) => {
                    tracing::warn!(%tenant, plugin = plugin_reg.name, %error, "插件密钥轮换失败");
                    stats.failed += 1;
                }
            }
        }
        if let Some(st) = storage {
            rewrap_tenant_files(pool, st, tenant, &mut stats).await?;
        }
    }
    Ok(stats)
}

async fn rewrap_target(
    pool: &PgPool,
    crypto: &Crypto,
    tenant: Uuid,
    target: &Target,
    stats: &mut RewrapStats,
) -> anyhow::Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.to_string())
        .execute(&mut *tx)
        .await?;
    // 表名与列名均来自上方内部静态常量表，无外部输入拼接。
    let select = format!(
        "SELECT {pk}::text, {ak}::text, {c} FROM {t} WHERE tenant_id = $1 AND {c} IS NOT NULL AND {c} <> ''",
        pk = target.pk_col,
        ak = target.aad_col,
        c = target.col,
        t = target.table
    );
    let rows: Vec<(String, String, String)> = sqlx::query_as(&select)
        .bind(tenant)
        .fetch_all(&mut *tx)
        .await?;
    let update = format!(
        "UPDATE {t} SET {c} = $3 WHERE tenant_id = $1 AND {pk}::text = $2 AND {c} = $4",
        t = target.table,
        c = target.col,
        pk = target.pk_col
    );
    for (pk_val, aad_val, stored) in rows {
        let context_aad = aad(tenant, target.aad_label, &aad_val);
        let plain = match open_value(crypto, &stored, &context_aad) {
            Ok(p) => p,
            Err(error) => {
                tracing::warn!(%tenant, table = target.table, pk = %pk_val, %error, "密钥回填：解密失败");
                stats.failed += 1;
                continue;
            }
        };
        if !needs_rewrap(crypto, &stored) {
            stats.skipped += 1;
            continue;
        }
        let sealed = seal_value(crypto, &plain, &context_aad)?;
        let done = sqlx::query(&update)
            .bind(tenant)
            .bind(&pk_val)
            .bind(&sealed)
            .bind(&stored)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if done > 0 {
            stats.rewrapped += 1;
        } else {
            stats.skipped += 1;
        }
    }
    tx.commit().await?;
    Ok(())
}

async fn rewrap_tenant_files(
    pool: &PgPool,
    storage: &dyn StorageBackend,
    tenant: Uuid,
    stats: &mut RewrapStats,
) -> anyhow::Result<()> {
    let keys: Vec<String> = {
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(tenant.to_string())
            .execute(&mut *tx)
            .await?;
        let rows = sqlx::query_scalar(
            "SELECT storage_key FROM sys.sys_file WHERE tenant_id = $1 AND deleted_at IS NULL",
        )
        .bind(tenant)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        rows
    };
    for key in keys {
        match storage.rewrap_key(&key).await {
            Ok(true) => stats.rewrapped += 1,
            Ok(false) => stats.skipped += 1,
            Err(error) => {
                tracing::warn!(%tenant, %key, %error, "加密文件头 DEK 轮换失败");
                stats.failed += 1;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrap_decision_covers_plaintext_current_and_old_version() {
        let old =
            Crypto::from_config(Some("1:QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUE=")).unwrap();
        let new = Crypto::from_config(Some(
            "2:QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI=,1:QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUE=",
        ))
        .unwrap();
        let sealed_old = old.seal_str("s", "a").unwrap();
        let sealed_new = new.seal_str("s", "a").unwrap();
        assert!(!needs_rewrap(&new, ""));
        assert!(needs_rewrap(&new, "legacy-plaintext"));
        assert!(needs_rewrap(&new, &sealed_old));
        assert!(!needs_rewrap(&new, &sealed_new));
    }
}
