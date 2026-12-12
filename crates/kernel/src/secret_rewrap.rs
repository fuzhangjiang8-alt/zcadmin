//! 机密字段回填与轮换：把遗留明文、旧版本密钥的密文重加密为当前主密钥的密文。
//!
//! # 边界
//!
//! 只处理 Webhook 签名密钥两张表（`sys_audit_webhook`、`sys_audit_alert_subscription_config`）；
//! 之后新增加密列时在 [`TARGETS`] 里登记即可。逐租户、逐行处理，RLS 上下文由本模块设置。
//!
//! # 关键约束
//!
//! - 幂等：已是当前版本密文的行跳过；
//! - 失败不阻断：单行解密失败只记日志并跳过（可能是篡改或缺历史密钥），不会让整批中止；
//! - 乐观并发：UPDATE 带 `WHERE secret = <读取时的值>`，期间被用户改写的行不会被旧值覆盖。

use crate::crypto::Crypto;
use crate::secret_field::{aad, looks_sealed, open_value, seal_value};
use sqlx::PgPool;
use uuid::Uuid;

/// 一个需要回填的加密列。
struct Target {
    /// 完整表名（含 schema）。
    table: &'static str,
    /// AAD 里使用的「表.列」名，必须与写入路径一致。
    column: &'static str,
    /// 行标识列：租户级配置用 `tenant_id`，用户级用 `user_id`。
    row_key: &'static str,
}

const TARGETS: &[Target] = &[
    Target {
        table: "sys.sys_audit_webhook",
        column: "sys_audit_webhook.secret",
        row_key: "tenant_id",
    },
    Target {
        table: "sys.sys_audit_alert_subscription_config",
        column: "sys_audit_alert_subscription_config.secret",
        row_key: "user_id",
    },
];

/// 回填结果统计。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct RewrapStats {
    /// 重加密成功的行数。
    pub rewrapped: u64,
    /// 无需处理（已是当前版本/为空）的行数。
    pub skipped: u64,
    /// 解密失败而跳过的行数（需人工排查）。
    pub failed: u64,
}

/// 决定某个存储值是否需要重写：遗留明文或旧版本密文。
pub fn needs_rewrap(crypto: &Crypto, stored: &str) -> bool {
    if stored.is_empty() {
        return false;
    }
    !looks_sealed(stored) || crypto.needs_rotation(stored)
}

/// 对所有租户执行一次回填；返回统计。
pub async fn rewrap_all(pool: &PgPool, crypto: &Crypto) -> anyhow::Result<RewrapStats> {
    let tenants: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM sys.sys_tenant")
        .fetch_all(pool)
        .await?;
    let mut stats = RewrapStats::default();
    for tenant in tenants {
        for target in TARGETS {
            rewrap_target(pool, crypto, tenant, target, &mut stats).await?;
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
    // 表名/列名来自上方常量表（非用户输入），可安全拼接。
    let select = format!(
        "SELECT {k}, secret FROM {t} WHERE tenant_id = $1 AND secret IS NOT NULL AND secret <> ''",
        k = target.row_key,
        t = target.table
    );
    let rows: Vec<(Uuid, String)> = sqlx::query_as(&select)
        .bind(tenant)
        .fetch_all(&mut *tx)
        .await?;
    let update = format!(
        "UPDATE {t} SET secret = $3 WHERE tenant_id = $1 AND {k} = $2 AND secret = $4",
        t = target.table,
        k = target.row_key
    );
    for (row_id, stored) in rows {
        let a = aad(tenant, target.column, row_id);
        // 无论是否需要改写，都先尝试解密：已是当前版本的密文也可能因被搬运/篡改而无法解开，
        // 这类坏数据必须计入 failed（可观测），而不是被「无需处理」悄悄放过。
        let plain = match open_value(crypto, &stored, &a) {
            Ok(p) => p,
            Err(error) => {
                tracing::warn!(%tenant, table = target.table, %row_id, %error, "密钥回填：解密失败，已跳过");
                stats.failed += 1;
                continue;
            }
        };
        if !needs_rewrap(crypto, &stored) {
            stats.skipped += 1;
            continue;
        }
        let sealed = seal_value(crypto, &plain, &a)?;
        let done = sqlx::query(&update)
            .bind(tenant)
            .bind(row_id)
            .bind(&sealed)
            .bind(&stored)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if done > 0 {
            stats.rewrapped += 1;
        } else {
            stats.skipped += 1; // 期间被改写，下一轮再处理
        }
    }
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrap_decision_covers_plaintext_current_and_old_version() {
        let old = Crypto::from_config(Some(&format!(
            "1:{}",
            "QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUE="
        )))
        .unwrap();
        let new = Crypto::from_config(Some(&format!(
            "2:{},1:{}",
            "QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI=",
            "QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUE="
        )))
        .unwrap();
        let sealed_old = old.seal_str("s", "a").unwrap();
        let sealed_new = new.seal_str("s", "a").unwrap();
        assert!(!needs_rewrap(&new, ""));
        assert!(needs_rewrap(&new, "legacy-plaintext"));
        assert!(needs_rewrap(&new, &sealed_old));
        assert!(!needs_rewrap(&new, &sealed_new));
    }
}
