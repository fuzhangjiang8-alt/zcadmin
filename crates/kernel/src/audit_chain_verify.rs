//! 审计哈希链校验（从 `audit_chain` 拆出，控制单文件 ≤ 300 行）。

use crate::audit_chain::{backfill_in_tx, fetch_chain, lock_tenant_chain};
use crate::audit_chain_entry::{
    compute_entry_hash, AuditChainEntry, BackfillStats, ChainVerification,
};
use sqlx::PgPool;
use uuid::Uuid;

/// 校验内存中的链（纯函数）。首行作为锚点：不要求 prev 为创世（过期分区被删除后锚仍可验内容）。
pub fn verify_rows(tenant_id: Uuid, rows: &[AuditChainEntry]) -> ChainVerification {
    let mut prev_hash: Option<String> = None;
    let mut prev_seq: Option<i64> = None;
    for (idx, row) in rows.iter().enumerate() {
        let broken = |reason: &str| ChainVerification {
            tenant_id,
            checked: (idx + 1) as u64,
            valid: false,
            broken_at: Some(row.id),
            reason: Some(reason.to_string()),
        };
        let Some(stored_entry) = row.entry_hash.as_deref() else {
            return broken("missing_hash");
        };
        let Some(stored_prev) = row.prev_hash.as_deref() else {
            return broken("missing_hash");
        };
        if idx > 0 && prev_hash.as_deref() != Some(stored_prev) {
            return broken("prev_mismatch");
        }
        if let (Some(seq), Some(prev)) = (row.chain_seq, prev_seq) {
            if seq != prev + 1 {
                return broken("seq_mismatch");
            }
        } else if idx > 0 {
            return broken("seq_mismatch");
        }
        if compute_entry_hash(stored_prev, row) != stored_entry {
            return broken("hash_mismatch");
        }
        prev_hash = Some(stored_entry.to_string());
        prev_seq = row.chain_seq;
    }
    ChainVerification {
        tenant_id,
        checked: rows.len() as u64,
        valid: true,
        broken_at: None,
        reason: None,
    }
}

/// 校验指定租户的整条链（加锁读快照，避免与并发写入交错误报）。
pub async fn verify_tenant(
    pool: &PgPool,
    tenant_id: Uuid,
) -> Result<ChainVerification, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant_id.to_string())
        .execute(&mut *tx)
        .await?;
    lock_tenant_chain(&mut tx, tenant_id).await?;
    let rows = fetch_chain(&mut tx, tenant_id).await?;
    tx.commit().await?;
    Ok(verify_rows(tenant_id, &rows))
}

/// 为全部租户补齐哈希链（每日维护任务调用，幂等）。
pub async fn backfill_all(pool: &PgPool) -> anyhow::Result<BackfillStats> {
    let tenants: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM sys.sys_tenant")
        .fetch_all(pool)
        .await?;
    let mut total = BackfillStats::default();
    for tenant in tenants {
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(tenant.to_string())
            .execute(&mut *tx)
            .await?;
        let (s, _, _) = backfill_in_tx(&mut tx, tenant).await?;
        tx.commit().await?;
        total.rewrapped += s.rewrapped;
        total.skipped += s.skipped;
    }
    Ok(total)
}
