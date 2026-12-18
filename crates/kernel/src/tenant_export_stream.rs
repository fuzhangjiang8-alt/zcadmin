//! 租户导出流式序列化（从 `tenant_export` 拆出，P2-3）：
//! 按表分批查询（500 行/批）、逐行脱敏后增量写出 JSON，文件内容逐个内嵌，
//! 内存恒定（与单文件大小相关而非租户总量）；响应头先行下发，
//! 中途失败以流错误截断（调用方以 JSON 完整性校验为准）。

use axum::body::Bytes;
use base64::Engine;
use serde_json::{json, Value};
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
    snapshot: Option<TenantTx>,
    crypto: crate::crypto::Crypto,
    storage: std::sync::Arc<dyn crate::storage::StorageBackend>,
    tenant_id: Uuid,
    header_chunk: Bytes,
    tables: Vec<String>,
    counts: std::collections::BTreeMap<String, i64>,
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
                    // 文件 I/O 不占用数据库连接；流取消时未提交的快照由 Drop 回滚。
                    if let Some(tx) = self.snapshot.take() {
                        if let Err(e) = tx.commit().await {
                            return self.fail(e);
                        }
                    }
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
                    return Some(Ok(Bytes::from(format!("{comma}{}:[", Value::String(name)))));
                }
                let table = self.tables[idx].clone();
                let rows = match self.query_batch(&table, offset == 0).await {
                    Ok(r) => r,
                    Err(e) => return self.fail(e),
                };
                if rows.is_empty() {
                    if self.counts.get(&table) != Some(&offset) {
                        return self.fail("快照与表记录数不一致");
                    }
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

    // 客户端仅看到流中断，数据库上下文只记入内部日志。
    fn fail(&mut self, e: impl std::fmt::Display) -> Option<Result<Bytes, std::io::Error>> {
        tracing::error!(tenant = %self.tenant_id, error = %e, "租户导出失败");
        self.phase = Phase::Done;
        Some(Err(io_err("租户导出失败")))
    }

    // 表名来自 PostgreSQL format('%I.%I')；游标只在当前租户快照内有效，不使用易漂移的 OFFSET。
    async fn query_batch(&mut self, table: &str, first: bool) -> Result<Vec<Value>, sqlx::Error> {
        let tx = self
            .snapshot
            .as_mut()
            .ok_or(sqlx::Error::Protocol("缺少导出快照".into()))?;
        if first {
            // 使用本事务已设置的租户值，避免依赖 DECLARE 对外部占位符的处理。
            let sql = format!("DECLARE export_rows NO SCROLL CURSOR FOR SELECT to_jsonb(t) FROM {table} t WHERE t.tenant_id = current_setting('app.tenant_id')::uuid");
            sqlx::query(&sql).execute(&mut **tx).await?;
        }
        let rows = sqlx::query_scalar(&format!("FETCH FORWARD {BATCH_ROWS} FROM export_rows"))
            .fetch_all(&mut **tx)
            .await?;
        if rows.is_empty() {
            sqlx::query("CLOSE export_rows").execute(&mut **tx).await?;
        }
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
    snapshot: Option<TenantTx>,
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
        snapshot,
        counts: counts.clone(),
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
#[path = "tenant_export_tests.rs"]
mod tests;
