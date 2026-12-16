//! 审计哈希链分批流式校验与增量快照（从 `audit_chain` 拆出，控制单文件 ≤ 300 行）。
//!
//! 关键优化（P0-4）：
//! - `verify_tenant` 使用 PostgreSQL `REPEATABLE READ` 事务一致性读快照 + 1000 行游标分批校验，
//!   **不再加租户写咨询锁阻塞在线业务审计**，且百万行下内存占用恒定 < 2MiB；
//! - `verify_tenant_cached` 供安全中心高频大屏调用：最近 10 分钟内已全量验过且链正常时，
//!   仅按 `chain_seq > verified_up_to_seq` 增量校验新增行，毫秒级返回。

use crate::audit_chain::{backfill_in_tx, fetch_chain_batch, BATCH_SIZE, COLUMNS};
use crate::audit_chain_entry::{
    compute_entry_hash, AuditChainEntry, BackfillStats, ChainVerification,
};
use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Default)]
struct StreamVerifier {
    checked: u64,
    prev_hash: Option<String>,
    prev_seq: Option<i64>,
}

impl StreamVerifier {
    fn from_anchor(checked: u64, anchor_seq: i64, anchor_hash: String) -> Self {
        Self {
            checked,
            prev_hash: Some(anchor_hash),
            prev_seq: Some(anchor_seq),
        }
    }

    fn feed(&mut self, tenant_id: Uuid, rows: &[AuditChainEntry]) -> Option<ChainVerification> {
        for row in rows {
            self.checked += 1;
            let broken = |checked: u64, reason: &str| ChainVerification {
                tenant_id,
                checked,
                valid: false,
                broken_at: Some(row.id),
                reason: Some(reason.to_string()),
            };
            let Some(stored_entry) = row.entry_hash.as_deref() else {
                return Some(broken(self.checked, "missing_hash"));
            };
            let Some(stored_prev) = row.prev_hash.as_deref() else {
                return Some(broken(self.checked, "missing_hash"));
            };
            if let Some(expected_prev) = self.prev_hash.as_deref() {
                if expected_prev != stored_prev {
                    return Some(broken(self.checked, "prev_mismatch"));
                }
            }
            if let (Some(seq), Some(prev)) = (row.chain_seq, self.prev_seq) {
                if seq != prev + 1 {
                    return Some(broken(self.checked, "seq_mismatch"));
                }
            } else if (self.prev_seq.is_some() || row.chain_seq.is_none()) && self.checked > 1 {
                return Some(broken(self.checked, "seq_mismatch"));
            }
            if compute_entry_hash(stored_prev, row) != stored_entry {
                return Some(broken(self.checked, "hash_mismatch"));
            }
            self.prev_hash = Some(stored_entry.to_string());
            self.prev_seq = row.chain_seq;
        }
        None
    }
}

/// 校验内存中的链（纯函数，首行作为锚点）。
pub fn verify_rows(tenant_id: Uuid, rows: &[AuditChainEntry]) -> ChainVerification {
    let mut verifier = StreamVerifier::default();
    if let Some(failed) = verifier.feed(tenant_id, rows) {
        return failed;
    }
    ChainVerification {
        tenant_id,
        checked: verifier.checked,
        valid: true,
        broken_at: None,
        reason: None,
    }
}

/// 无写锁分批全量校验指定租户审计链（`REPEATABLE READ` 一致性读快照，每批 1000 行），并持久化巡检结果。
pub async fn verify_tenant(
    pool: &PgPool,
    tenant_id: Uuid,
) -> Result<ChainVerification, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant_id.to_string())
        .execute(&mut *tx)
        .await?;

    let mut verifier = StreamVerifier::default();
    let mut cursor: Option<(DateTime<Utc>, Uuid)> = None;
    let mut failure: Option<ChainVerification> = None;
    loop {
        let rows = fetch_chain_batch(&mut tx, tenant_id, cursor, BATCH_SIZE).await?;
        if rows.is_empty() {
            break;
        }
        if let Some(last) = rows.last() {
            cursor = Some((last.created_at, last.id));
        }
        if let Some(broken) = verifier.feed(tenant_id, &rows) {
            failure = Some(broken);
            break;
        }
    }
    tx.commit().await?;

    let report = failure.unwrap_or(ChainVerification {
        tenant_id,
        checked: verifier.checked,
        valid: true,
        broken_at: None,
        reason: None,
    });
    save_verification_snapshot(
        pool,
        tenant_id,
        &report,
        verifier.prev_seq,
        verifier.prev_hash.as_deref(),
    )
    .await;
    Ok(report)
}

/// 供安全中心高频调用的增量校验：10 分钟内有健康锚点时只校验增量新增行，否则回退到分批全量校验。
pub async fn verify_tenant_cached(
    pool: &PgPool,
    tenant_id: Uuid,
) -> Result<ChainVerification, sqlx::Error> {
    type HeadSnap = (i64, Option<String>, Option<DateTime<Utc>>, bool);
    let snap: Option<HeadSnap> = {
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(tenant_id.to_string())
            .execute(&mut *tx)
            .await?;
        let row = sqlx::query_as(
            "SELECT verified_up_to_seq, verified_anchor_hash, last_verified_at, last_valid \
             FROM sys.sys_audit_chain_head WHERE tenant_id = $1",
        )
        .bind(tenant_id)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        row
    };

    let Some((verified_seq, Some(anchor_hash), Some(verified_at), true)) = snap else {
        return verify_tenant(pool, tenant_id).await;
    };
    if verified_seq <= 0 || Utc::now() - verified_at > Duration::minutes(10) {
        return verify_tenant(pool, tenant_id).await;
    }

    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant_id.to_string())
        .execute(&mut *tx)
        .await?;

    let total_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sys.sys_audit_log WHERE tenant_id = $1")
            .bind(tenant_id)
            .fetch_one(&mut *tx)
            .await?;
    // 若总行数小于已校验序号（如中间行被异常删除或分区归档切换），立即触发完整分批重验。
    if total_rows < verified_seq {
        tx.commit().await?;
        return verify_tenant(pool, tenant_id).await;
    }

    let mut verifier = StreamVerifier::from_anchor(verified_seq as u64, verified_seq, anchor_hash);
    let mut seq_cursor = verified_seq;
    loop {
        let sql = format!(
            "SELECT {COLUMNS} FROM sys.sys_audit_log \
             WHERE tenant_id = $1 AND chain_seq > $2 ORDER BY chain_seq ASC LIMIT $3"
        );
        let rows: Vec<AuditChainEntry> = sqlx::query_as(&sql)
            .bind(tenant_id)
            .bind(seq_cursor)
            .bind(BATCH_SIZE)
            .fetch_all(&mut *tx)
            .await?;
        if rows.is_empty() {
            break;
        }
        seq_cursor = rows.last().and_then(|r| r.chain_seq).unwrap_or(seq_cursor);
        if let Some(broken) = verifier.feed(tenant_id, &rows) {
            tx.commit().await?;
            save_verification_snapshot(pool, tenant_id, &broken, None, None).await;
            return Ok(broken);
        }
    }
    tx.commit().await?;
    let report = ChainVerification {
        tenant_id,
        checked: verifier.checked,
        valid: true,
        broken_at: None,
        reason: None,
    };
    save_verification_snapshot(
        pool,
        tenant_id,
        &report,
        verifier.prev_seq,
        verifier.prev_hash.as_deref(),
    )
    .await;
    Ok(report)
}

async fn save_verification_snapshot(
    pool: &PgPool,
    tenant_id: Uuid,
    report: &ChainVerification,
    up_to_seq: Option<i64>,
    anchor_hash: Option<&str>,
) {
    let Ok(mut tx) = pool.begin().await else {
        return;
    };
    if sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant_id.to_string())
        .execute(&mut *tx)
        .await
        .is_err()
    {
        return;
    }
    let _ = sqlx::query(
        "UPDATE sys.sys_audit_chain_head \
         SET verified_up_to_seq = CASE WHEN $2 THEN COALESCE($3, verified_up_to_seq) ELSE 0 END, \
             verified_anchor_hash = CASE WHEN $2 THEN COALESCE($4, verified_anchor_hash) ELSE NULL END, \
             last_verified_at = now(), last_valid = $2, broken_at = $5, broken_reason = $6, \
             updated_at = now() \
         WHERE tenant_id = $1",
    )
    .bind(tenant_id)
    .bind(report.valid)
    .bind(up_to_seq)
    .bind(anchor_hash)
    .bind(report.broken_at)
    .bind(report.reason.as_deref())
    .execute(&mut *tx)
    .await;
    let _ = tx.commit().await;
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
