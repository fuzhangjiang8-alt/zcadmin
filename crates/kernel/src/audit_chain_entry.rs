//! 审计链条目与 canonical 哈希（从 `audit_chain` 拆出，控制单文件 ≤ 300 行）。

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// 创世哈希（空链的 prev）。
pub const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

const DOMAIN: &str = "zcadmin-audit-chain-v1";
const SEP: char = '\u{1f}';

/// 一条审计记录的链相关字段（canonical 计算输入）。
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AuditChainEntry {
    /// 记录 id。
    pub id: Uuid,
    /// 租户 id。
    pub tenant_id: Uuid,
    /// 操作人。
    pub user_id: Option<Uuid>,
    /// 动作。
    pub action: String,
    /// 资源类型。
    pub resource_type: String,
    /// 资源 id。
    pub resource_id: Option<String>,
    /// 结果。
    pub result: String,
    /// 来源 IP 文本（库内 inet 的 host 形式）。
    pub ip: Option<String>,
    /// User-Agent。
    pub user_agent: Option<String>,
    /// 链路追踪 id。
    pub trace_id: Option<String>,
    /// 变更摘要。
    pub detail: Option<Value>,
    /// 创建时间（微秒精度）。
    pub created_at: DateTime<Utc>,
    /// 上一条 entry_hash。
    pub prev_hash: Option<String>,
    /// 本条摘要。
    pub entry_hash: Option<String>,
    /// 租户内序号。
    pub chain_seq: Option<i64>,
}

/// 准备写入的链信息。
#[derive(Debug, Clone)]
pub struct PreparedInsert {
    /// 落库时间（微秒截断，与哈希输入一致）。
    pub created_at: DateTime<Utc>,
    /// 上一条摘要。
    pub prev_hash: String,
    /// 本条摘要。
    pub entry_hash: String,
    /// 本条序号。
    pub chain_seq: i64,
}

/// 回填统计。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct BackfillStats {
    /// 被补齐/修复的行数。
    pub rewrapped: u64,
    /// 本身已正确的行数。
    pub skipped: u64,
}

/// 链校验结果。
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChainVerification {
    /// 租户 id。
    pub tenant_id: Uuid,
    /// 校验行数。
    pub checked: u64,
    /// 是否完整。
    pub valid: bool,
    /// 断点行 id（valid=true 时为空）。
    pub broken_at: Option<Uuid>,
    /// 断点原因（missing_hash / hash_mismatch / prev_mismatch / seq_mismatch）。
    pub reason: Option<String>,
}

/// detail 的 canonical 序列化：object key 递归排序。
pub fn canonical_detail(detail: &Value) -> String {
    match detail {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string()),
        Value::Array(items) => {
            let inner: Vec<String> = items.iter().map(canonical_detail).collect();
            format!("[{}]", inner.join(","))
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let inner: Vec<String> = keys
                .iter()
                .map(|k| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(*k).unwrap_or_else(|_| "\"\"".to_string()),
                        canonical_detail(&map[*k])
                    )
                })
                .collect();
            format!("{{{}}}", inner.join(","))
        }
    }
}

/// 计算一条记录的 entry_hash。
pub fn compute_entry_hash(prev_hash: &str, entry: &AuditChainEntry) -> String {
    let detail = entry
        .detail
        .as_ref()
        .map(canonical_detail)
        .unwrap_or_default();
    let fields: Vec<String> = vec![
        DOMAIN.to_string(),
        prev_hash.to_string(),
        entry.id.to_string(),
        entry.tenant_id.to_string(),
        entry.user_id.map(|u| u.to_string()).unwrap_or_default(),
        entry.action.clone(),
        entry.resource_type.clone(),
        entry.resource_id.clone().unwrap_or_default(),
        entry.result.clone(),
        entry.ip.clone().unwrap_or_default(),
        entry.user_agent.clone().unwrap_or_default(),
        entry.trace_id.clone().unwrap_or_default(),
        entry
            .created_at
            .to_rfc3339_opts(SecondsFormat::Micros, true),
        detail,
    ];
    let joined = fields.join(&SEP.to_string());
    let digest = Sha256::digest(joined.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// 截断到微秒，与 PostgreSQL timestamptz 精度对齐。
pub fn truncate_to_micros(ts: DateTime<Utc>) -> DateTime<Utc> {
    DateTime::from_timestamp_micros(ts.timestamp_micros()).unwrap_or(ts)
}
