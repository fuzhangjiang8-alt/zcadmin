//! 租户导出流式序列化（从 `tenant_export` 拆出，P2-3）：
//! 按表分批查询（500 行/批）、逐行脱敏后增量写出 JSON，文件内容逐个内嵌，
//! 内存恒定（与单文件大小相关而非租户总量）；响应头先行下发，
//! 中途失败以流错误截断（调用方以 JSON 完整性校验为准）。

use axum::body::Bytes;
use base64::Engine;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::tenant::TenantTx;
use crate::tenant_export_redact::redact_row;

const BATCH_ROWS: i64 = 500;
const MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;

#[derive(Clone, Copy)]
enum Phase {
    Header,
    Tables {
        idx: usize,
        offset: i64,
        wrote_any: bool,
        table_open: bool,
    },
    Files {
        idx: usize,
    },
    Done,
}

struct ExportStream {
    pool: PgPool,
    crypto: crate::crypto::Crypto,
    storage: std::sync::Arc<dyn crate::storage::StorageBackend>,
    tenant_id: Uuid,
    header_chunk: Bytes,
    tables: Vec<String>,
    phase: Phase,
    file_refs: Vec<Value>,
}

fn io_err<E: std::fmt::Display>(e: E) -> std::io::Error {
    std::io::Error::other(e.to_string())
}

impl ExportStream {
    async fn next_chunk(&mut self) -> Option<Result<Bytes, std::io::Error>> {
        match self.phase {
            Phase::Header => {
                self.phase = Phase::Tables {
                    idx: 0,
                    offset: 0,
                    wrote_any: false,
                    table_open: false,
                };
                Some(Ok(std::mem::take(&mut self.header_chunk)))
            }
            Phase::Done => None,
            Phase::Tables {
                idx,
                offset,
                wrote_any,
                table_open,
            } => {
                if idx >= self.tables.len() {
                    // 每个表数组已在空批分支用 `]` 关闭；此处只需关闭 tables 对象并衔接 files 数组
                    // （空表与非空表一致，旧实现的 `],` 会多出一个 `]` 且缺少 `}`）。
                    self.phase = Phase::Files { idx: 0 };
                    return Some(Ok(Bytes::from_static(b"},\"files\":[")));
                }
                if !table_open {
                    self.phase = Phase::Tables {
                        idx,
                        offset,
                        wrote_any,
                        table_open: true,
                    };
                    let comma = if idx == 0 { "" } else { "," };
                    let name = self.tables[idx].clone();
                    return Some(Ok(Bytes::from(format!("{comma}\"{name}\":["))));
                }
                let table = self.tables[idx].clone();
                let sql = format!(
                    "SELECT to_jsonb(t) AS j FROM {table} t WHERE t.tenant_id = $1 \\\n                     ORDER BY t.ctid LIMIT $2 OFFSET $3"
                );
                let rows = match self.query_batch(&sql, offset).await {
                    Ok(r) => r,
                    Err(e) => {
                        self.phase = Phase::Done;
                        return Some(Err(io_err(e)));
                    }
                };
                if rows.is_empty() {
                    self.phase = Phase::Tables {
                        idx: idx + 1,
                        offset: 0,
                        wrote_any: false,
                        table_open: false,
                    };
                    return Some(Ok(Bytes::from("]")));
                }
                let new_offset = offset + rows.len() as i64;
                let mut out = String::new();
                let mut wrote = wrote_any;
                for mut row_value in rows {
                    if let Value::Object(ref mut map) = row_value {
                        if table == "sys.sys_file" {
                            self.file_refs.push(json!({
                                "id": map.get("id").cloned().unwrap_or(Value::Null),
                                "name": map.get("name").cloned().unwrap_or(Value::Null),
                                "storageKey": map.get("storage_key").cloned().unwrap_or(Value::Null),
                                "sizeBytes": map.get("size_bytes").cloned().unwrap_or(Value::Null),
                            }));
                        }
                        redact_row(&table, map, self.tenant_id, &self.crypto);
                    }
                    if wrote {
                        out.push(',');
                    }
                    wrote = true;
                    out.push_str(&row_value.to_string());
                }
                self.phase = Phase::Tables {
                    idx,
                    offset: new_offset,
                    wrote_any: wrote,
                    table_open: true,
                };
                Some(Ok(Bytes::from(out)))
            }
            Phase::Files { idx } => {
                if idx >= self.file_refs.len() {
                    self.phase = Phase::Done;
                    return Some(Ok(Bytes::from("]}")));
                }
                let f = self.file_refs[idx].clone();
                let entry = self.file_entry(&f).await;
                self.phase = Phase::Files { idx: idx + 1 };
                let comma = if idx == 0 { "" } else { "," };
                Some(Ok(Bytes::from(format!("{comma}{entry}"))))
            }
        }
    }

    async fn query_batch(
        &self,
        sql: &str,
        offset: i64,
    ) -> Result<Vec<Value>, crate::error::AppError> {
        let mut tx = TenantTx::begin_tenant(&self.pool, self.tenant_id).await?;
        let rows: Vec<Value> = sqlx::query_scalar(sql)
            .bind(self.tenant_id)
            .bind(BATCH_ROWS)
            .bind(offset)
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(rows)
    }

    async fn file_entry(&self, f: &Value) -> String {
        let key = f["storageKey"].as_str().unwrap_or_default().to_string();
        let size = f["sizeBytes"].as_i64().unwrap_or(0) as u64;
        let mut entry = f.clone();
        if let Value::Object(map) = &mut entry {
            if size > MAX_FILE_BYTES {
                map.insert("contentOmitted".into(), Value::Bool(true));
            } else {
                match self.storage.load(&key).await {
                    Ok(bytes) => {
                        map.insert(
                            "contentBase64".into(),
                            Value::String(base64::engine::general_purpose::STANDARD.encode(bytes)),
                        );
                    }
                    Err(error) => {
                        tracing::warn!(%key, %error, "租户导出：文件读取失败");
                        map.insert("contentOmitted".into(), Value::Bool(true));
                    }
                }
            }
        }
        entry.to_string()
    }
}

/// 构造导出响应流（JSON 形状与旧实现完全一致）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_stream(
    pool: PgPool,
    crypto: crate::crypto::Crypto,
    storage: std::sync::Arc<dyn crate::storage::StorageBackend>,
    tenant_id: Uuid,
    tenant_json: Value,
    counts: &std::collections::BTreeMap<String, i64>,
    tables: Vec<String>,
    exported_at: String,
) -> impl futures_util::Stream<Item = Result<Bytes, std::io::Error>> + Send {
    let counts_json = serde_json::to_value(counts).unwrap_or(Value::Null);
    let header_chunk = Bytes::from(format!(
        "{{\"format\":\"zcadmin-tenant-export-v1\",\"exportedAt\":{exported_at},\"tenant\":{tenant_json},\"tableCounts\":{counts_json},\"tables\":{{"
    ));
    let state = ExportStream {
        pool,
        crypto,
        storage,
        tenant_id,
        header_chunk,
        tables,
        phase: Phase::Header,
        file_refs: Vec::new(),
    };
    futures_util::stream::unfold(state, |mut st| async move {
        let item = st.next_chunk().await;
        item.map(|r| (r, st))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt;

    /// 无表无文件时也应输出完整合法 JSON（验证 tables/files 衔接与括号闭合）。
    #[tokio::test]
    async fn empty_export_stream_is_valid_json() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://user:pass@127.0.0.1:1/none")
            .expect("lazy pool");
        let storage: std::sync::Arc<dyn crate::storage::StorageBackend> = std::sync::Arc::new(
            crate::storage::LocalStorage::new(std::env::temp_dir().join("zcadmin-export-test")),
        );
        let crypto = crate::crypto::Crypto::from_config(None).expect("crypto");
        let counts = std::collections::BTreeMap::new();
        let mut stream = Box::pin(build_stream(
            pool,
            crypto,
            storage,
            Uuid::now_v7(),
            serde_json::json!({"id":"t"}),
            &counts,
            Vec::new(),
            "\"2026-12-16T00:00:00Z\"".to_string(),
        ));
        let mut out = Vec::new();
        while let Some(chunk) = stream.next().await {
            out.extend_from_slice(&chunk.expect("chunk"));
        }
        let parsed: Value = serde_json::from_slice(&out).expect("导出流必须是合法 JSON");
        assert_eq!(parsed["format"], "zcadmin-tenant-export-v1");
        assert!(parsed["tables"].as_object().expect("tables").is_empty());
        assert!(parsed["files"].as_array().expect("files").is_empty());
    }
}
