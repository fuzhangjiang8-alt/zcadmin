//! 审计日志哈希链（S5 / P0-4）：按租户串行成链，O(1) 链头追加与分批增量校验。
//!
//! # 链规则
//! - `entry_hash = SHA256(domain ‖ prev_hash ‖ 规范化字段)`，`detail` 递归按 key 排序序列化；
//! - 写路径通过 `sys.sys_audit_chain_head` 单行链头 O(1) 获取尾哈希与尾序号，避免每次写入跨分区倒序扫描；
//! - 若检测到迁移前遗留未补链行（`entry_hash IS NULL`），同事务自动分批回填并同步链头；
//! - 读/校验路径位于 `audit_chain_verify`，采用无写锁的 1000 行游标分批读取，恒定低内存。

use chrono::{DateTime, Utc};
use serde_json::Value;
use uuid::Uuid;

pub use crate::audit_chain_entry::{
    canonical_detail, compute_entry_hash, truncate_to_micros, AuditChainEntry, BackfillStats,
    ChainVerification, PreparedInsert, GENESIS_HASH,
};
pub use crate::audit_chain_verify::{
    backfill_all, verify_rows, verify_tenant, verify_tenant_cached,
};

pub(crate) const BATCH_SIZE: i64 = 1000;

pub(crate) const COLUMNS: &str =
    "id, tenant_id, user_id, action, resource_type, resource_id, result, \
    host(ip) AS ip, user_agent, trace_id, detail, created_at, prev_hash, entry_hash, chain_seq";

pub(crate) async fn lock_tenant_chain(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("audit-chain:{tenant_id}"))
        .execute(conn)
        .await?;
    Ok(())
}

/// 按 `(created_at, id)` 游标分批读取审计链行（每次最多 `BATCH_SIZE` 行，避免百万行全表 `fetch_all` OOM）。
pub(crate) async fn fetch_chain_batch(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    cursor: Option<(DateTime<Utc>, Uuid)>,
    limit: i64,
) -> Result<Vec<AuditChainEntry>, sqlx::Error> {
    match cursor {
        None => {
            let sql = format!(
                "SELECT {COLUMNS} FROM sys.sys_audit_log \
                 WHERE tenant_id = $1 ORDER BY created_at ASC, id ASC LIMIT $2"
            );
            sqlx::query_as::<_, AuditChainEntry>(&sql)
                .bind(tenant_id)
                .bind(limit)
                .fetch_all(conn)
                .await
        }
        Some((last_ts, last_id)) => {
            let sql = format!(
                "SELECT {COLUMNS} FROM sys.sys_audit_log \
                 WHERE tenant_id = $1 AND (created_at > $2 OR (created_at = $2 AND id > $3)) \
                 ORDER BY created_at ASC, id ASC LIMIT $4"
            );
            sqlx::query_as::<_, AuditChainEntry>(&sql)
                .bind(tenant_id)
                .bind(last_ts)
                .bind(last_id)
                .bind(limit)
                .fetch_all(conn)
                .await
        }
    }
}

pub(crate) async fn upsert_chain_head(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    last_seq: i64,
    last_hash: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO sys.sys_audit_chain_head (tenant_id, last_seq, last_entry_hash, created_by) \
         VALUES ($1, $2, $3, $1) \
         ON CONFLICT (tenant_id) DO UPDATE \
         SET last_seq = EXCLUDED.last_seq, last_entry_hash = EXCLUDED.last_entry_hash, \
             updated_at = now(), version = sys.sys_audit_chain_head.version + 1",
    )
    .bind(tenant_id)
    .bind(last_seq)
    .bind(last_hash)
    .execute(conn)
    .await?;
    Ok(())
}

/// 在当前事务内分批补齐/修复整条链并更新链头，返回统计与尾哈希/尾序号。
pub async fn backfill_in_tx(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
) -> Result<(BackfillStats, String, i64), sqlx::Error> {
    lock_tenant_chain(conn, tenant_id).await?;
    sqlx::query("SELECT set_config('app.audit_maintenance', 'on', true)")
        .execute(&mut *conn)
        .await?;
    let mut stats = BackfillStats::default();
    let mut prev_hash: Option<String> = None;
    let mut prev_seq: Option<i64> = None;
    let mut cursor: Option<(DateTime<Utc>, Uuid)> = None;
    loop {
        let rows = fetch_chain_batch(conn, tenant_id, cursor, BATCH_SIZE).await?;
        if rows.is_empty() {
            break;
        }
        if let Some(last) = rows.last() {
            cursor = Some((last.created_at, last.id));
        }
        for row in &rows {
            let prev = match (&prev_hash, &row.prev_hash) {
                (Some(p), _) => p.clone(),
                (None, Some(p)) => p.clone(),
                (None, None) => GENESIS_HASH.to_string(),
            };
            let computed = compute_entry_hash(&prev, row);
            let seq = prev_seq.map_or_else(|| row.chain_seq.unwrap_or(1), |s| s + 1);
            if row.prev_hash.as_deref() != Some(prev.as_str())
                || row.entry_hash.as_deref() != Some(computed.as_str())
                || row.chain_seq != Some(seq)
            {
                let done = sqlx::query(
                    "UPDATE sys.sys_audit_log SET prev_hash = $1, entry_hash = $2, chain_seq = $3 \
                     WHERE tenant_id = $4 AND id = $5 AND created_at = $6",
                )
                .bind(&prev)
                .bind(&computed)
                .bind(seq)
                .bind(tenant_id)
                .bind(row.id)
                .bind(row.created_at)
                .execute(&mut *conn)
                .await?
                .rows_affected();
                if done > 0 {
                    stats.rewrapped += 1;
                } else {
                    stats.skipped += 1;
                }
            } else {
                stats.skipped += 1;
            }
            prev_hash = Some(computed);
            prev_seq = Some(seq);
        }
    }
    let final_hash = prev_hash.unwrap_or_else(|| GENESIS_HASH.to_string());
    let final_seq = prev_seq.unwrap_or(0);
    upsert_chain_head(conn, tenant_id, final_seq, &final_hash).await?;
    Ok((stats, final_hash, final_seq))
}

/// 为新记录准备链信息（在调用方事务内执行，通过 `sys_audit_chain_head` O(1) 取链尾）。
#[allow(clippy::too_many_arguments)]
pub async fn prepare_insert(
    conn: &mut sqlx::PgConnection,
    id: Uuid,
    tenant_id: Uuid,
    user_id: Option<Uuid>,
    action: &str,
    resource_type: &str,
    resource_id: Option<&str>,
    result: &str,
    ip: Option<&str>,
    user_agent: Option<&str>,
    detail: Option<Value>,
) -> Result<PreparedInsert, sqlx::Error> {
    lock_tenant_chain(conn, tenant_id).await?;
    // 链头存在即必然已完成存量回填（回填与链头写入同事务），稳态走 O(1) 链头，
    // 免去每次写审计对全部分区做 EXISTS 扫描；仅首次（无链头）时回填存量行。
    let head: Option<(i64, String)> = sqlx::query_as(
        "SELECT last_seq, last_entry_hash FROM sys.sys_audit_chain_head WHERE tenant_id = $1 FOR UPDATE",
    )
    .bind(tenant_id)
    .fetch_optional(&mut *conn)
    .await?;
    let (prev_hash, prev_seq) = match head {
        Some((seq, hash)) => (hash, seq),
        None => {
            let (_, h, s) = backfill_in_tx(conn, tenant_id).await?;
            (h, s)
        }
    };

    let created_at = truncate_to_micros(Utc::now());
    let draft = AuditChainEntry {
        id,
        tenant_id,
        user_id,
        action: action.to_string(),
        resource_type: resource_type.to_string(),
        resource_id: resource_id.map(str::to_string),
        result: result.to_string(),
        ip: ip.map(str::to_string),
        user_agent: user_agent.map(str::to_string),
        trace_id: None,
        detail,
        created_at,
        prev_hash: Some(prev_hash.clone()),
        entry_hash: None,
        chain_seq: None,
    };
    let entry_hash = compute_entry_hash(&prev_hash, &draft);
    let next_seq = prev_seq + 1;
    upsert_chain_head(conn, tenant_id, next_seq, &entry_hash).await?;
    Ok(PreparedInsert {
        created_at,
        prev_hash,
        entry_hash,
        chain_seq: next_seq,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(seq: i64) -> AuditChainEntry {
        AuditChainEntry {
            id: Uuid::from_u128(seq as u128),
            tenant_id: Uuid::from_u128(9),
            user_id: Some(Uuid::from_u128(3)),
            action: "system.user.create".into(),
            resource_type: "sys_user".into(),
            resource_id: Some("r1".into()),
            result: "success".into(),
            ip: Some("127.0.0.1".into()),
            user_agent: Some("test-agent".into()),
            trace_id: None,
            detail: Some(serde_json::json!({"b": 2, "a": {"d": 4, "c": 3}})),
            created_at: truncate_to_micros(Utc::now()),
            prev_hash: None,
            entry_hash: None,
            chain_seq: Some(seq),
        }
    }

    fn chained(n: i64) -> Vec<AuditChainEntry> {
        let mut prev = GENESIS_HASH.to_string();
        (1..=n)
            .map(|seq| {
                let mut e = entry(seq);
                e.prev_hash = Some(prev.clone());
                e.entry_hash = Some(compute_entry_hash(&prev, &e));
                prev = e.entry_hash.clone().unwrap_or_default();
                e
            })
            .collect()
    }

    #[test]
    fn canonical_detail_sorts_keys_recursively() {
        let v: Value = serde_json::json!({"b":1,"a":{"y":[3,2],"x":true}});
        assert_eq!(
            canonical_detail(&v),
            "{\"a\":{\"x\":true,\"y\":[3,2]},\"b\":1}"
        );
    }

    #[test]
    fn valid_chain_and_tamper_detection_work() {
        let mut rows = chained(3);
        assert!(verify_rows(rows[0].tenant_id, &rows).valid);
        rows[1].action = "system.user.delete".into();
        let v = verify_rows(rows[0].tenant_id, &rows);
        assert!(!v.valid && v.reason.as_deref() == Some("hash_mismatch"));
        let mut rows2 = chained(3);
        rows2.remove(1);
        assert_eq!(
            verify_rows(rows2[0].tenant_id, &rows2).reason.as_deref(),
            Some("prev_mismatch")
        );
    }
}
