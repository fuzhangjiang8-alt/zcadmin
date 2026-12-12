//! 审计日志哈希链（S5）：按租户串行成链，检测改写/删除/插入。
//!
//! # 链规则
//!
//! `entry_hash = SHA256(domain ‖ prev_hash ‖ 规范化字段)`，字段顺序与分隔符固定，
//! `detail` 递归按 key 排序后序列化，避免 JSON 对象顺序差异导致校验漂移。
//! 写入在租户级 advisory lock 内串行取上一条哈希，保证多实例并发下链不断裂。
//!
//! # 旧行兼容
//!
//! 迁移 0075 之前的行三列为空：新写入若发现尾部仍有未补链行，会先在同一事务内
//! 补齐整条链再追加（[`prepare_insert`]），因此不需要停机回填窗口。
//! 过期分区删除后首行仍按其存储的 `prev_hash` 校验内容，链从该行锚定。
//!
//! # 边界
//!
//! 哈希只检测篡改，不加密 detail；触发器（0074/0075）阻止普通 UPDATE，
//! 维护更新只允许改链三列。

use chrono::Utc;
use serde_json::Value;

pub use crate::audit_chain_entry::{
    canonical_detail, compute_entry_hash, truncate_to_micros, AuditChainEntry, BackfillStats,
    ChainVerification, PreparedInsert, GENESIS_HASH,
};
pub use crate::audit_chain_verify::{backfill_all, verify_rows, verify_tenant};
use uuid::Uuid;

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

const COLUMNS: &str = "id, tenant_id, user_id, action, resource_type, resource_id, result, \
    host(ip) AS ip, user_agent, trace_id, detail, created_at, prev_hash, entry_hash, chain_seq";

pub(crate) async fn fetch_chain(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
) -> Result<Vec<AuditChainEntry>, sqlx::Error> {
    let sql = format!(
        "SELECT {COLUMNS} FROM sys.sys_audit_log WHERE tenant_id = $1 ORDER BY created_at ASC, id ASC"
    );
    sqlx::query_as::<_, AuditChainEntry>(&sql)
        .bind(tenant_id)
        .fetch_all(conn)
        .await
}

/// 在当前事务内补齐/修复整条链，返回统计与尾哈希/尾序号。
/// 调用方须已设置租户上下文；本函数负责加锁并打开维护开关（事务级）。
pub async fn backfill_in_tx(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
) -> Result<(BackfillStats, String, i64), sqlx::Error> {
    lock_tenant_chain(conn, tenant_id).await?;
    sqlx::query("SELECT set_config('app.audit_maintenance', 'on', true)")
        .execute(&mut *conn)
        .await?;
    let rows = fetch_chain(conn, tenant_id).await?;
    let mut stats = BackfillStats::default();
    let mut prev_hash: Option<String> = None;
    let mut prev_seq: Option<i64> = None;
    for row in &rows {
        let prev = match (&prev_hash, &row.prev_hash) {
            (Some(p), _) => p.clone(),
            (None, Some(p)) => p.clone(),
            (None, None) => GENESIS_HASH.to_string(),
        };
        let computed = compute_entry_hash(&prev, row);
        let seq = prev_seq.map_or_else(|| row.chain_seq.unwrap_or(1), |s| s + 1);
        let needs = row.prev_hash.as_deref() != Some(prev.as_str())
            || row.entry_hash.as_deref() != Some(computed.as_str())
            || row.chain_seq != Some(seq);
        if needs {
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
    Ok((
        stats,
        prev_hash.unwrap_or_else(|| GENESIS_HASH.to_string()),
        prev_seq.unwrap_or(0),
    ))
}

/// 为新记录准备链信息（在调用方事务内执行）。
///
/// 若尾部仍有未补链行，先在同事务补齐整条链再追加，保证新行必定链接到真实尾哈希。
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
    let latest: Option<AuditChainEntry> = sqlx::query_as::<_, AuditChainEntry>(&format!(
        "SELECT {COLUMNS} FROM sys.sys_audit_log WHERE tenant_id = $1 ORDER BY created_at DESC, id DESC LIMIT 1"
    ))
    .bind(tenant_id)
    .fetch_optional(&mut *conn)
    .await?;

    let (prev_hash, prev_seq) = match latest {
        Some(row) if row.entry_hash.is_some() && row.chain_seq.is_some() => (
            row.entry_hash.unwrap_or_default(),
            row.chain_seq.unwrap_or(0),
        ),
        _ => {
            let (_, last_hash, last_seq) = backfill_in_tx(conn, tenant_id).await?;
            (last_hash, last_seq)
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
        detail: detail.clone(),
        created_at,
        prev_hash: Some(prev_hash.clone()),
        entry_hash: None,
        chain_seq: None,
    };
    let entry_hash = compute_entry_hash(&prev_hash, &draft);
    Ok(PreparedInsert {
        created_at,
        prev_hash,
        entry_hash,
        chain_seq: prev_seq + 1,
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
    fn valid_chain_verifies() {
        let rows = chained(3);
        let v = verify_rows(rows[0].tenant_id, &rows);
        assert!(v.valid && v.checked == 3, "{v:?}");
    }

    #[test]
    fn tampered_content_breaks_at_that_row() {
        let mut rows = chained(3);
        rows[1].action = "system.user.delete".into();
        let v = verify_rows(rows[0].tenant_id, &rows);
        assert!(!v.valid);
        assert_eq!(v.broken_at, Some(rows[1].id));
        assert_eq!(v.reason.as_deref(), Some("hash_mismatch"));
    }

    #[test]
    fn deleted_middle_row_breaks_prev_linkage() {
        let mut rows = chained(3);
        rows.remove(1);
        let v = verify_rows(rows[0].tenant_id, &rows);
        assert!(!v.valid);
        assert_eq!(v.reason.as_deref(), Some("prev_mismatch"));
    }

    #[test]
    fn missing_hash_is_reported_not_silently_valid() {
        let mut rows = chained(2);
        rows[0].entry_hash = None;
        let v = verify_rows(rows[0].tenant_id, &rows);
        assert!(!v.valid && v.reason.as_deref() == Some("missing_hash"));
    }
}
