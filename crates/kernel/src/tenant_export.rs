//! 租户数据导出（F5）：平台管理员导出指定租户的完整数据包（JSON 下载）。
//!
//! 边界：
//! - 仅平台超级管理员且需 15 分钟内 fresh auth（敏感操作）；
//! - 敏感摘要列脱除（password_hash / token_hash / secret_enc 等）；
//! - CRM 手机号/邮箱解密后以明文 `phone`/`email` 导出（密文列剔除）；
//! - 文件内容以 base64 内嵌（单文件 > 50 MiB 跳过内容并标记）；
//! - 总行数上限 20 万，超限拒绝（应走 DBA 逻辑备份）。
//!   这是数据可携带/审计导出，不承诺可直接回灌恢复（顺序与密钥环境相关）。

use axum::extract::{Path, State};
use axum::http::HeaderValue;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::Router;
use base64::Engine;
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::state::AppState;
use crate::system::{require_perm, require_platform};
use crate::tenant::TenantTx;

const TENANT_SCHEMAS: &[&str] = &["sys", "crm", "demo", "workflow"];
const MAX_TOTAL_ROWS: i64 = 200_000;
const MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;

/// 导出路由（挂在 `/api/system` 下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new().route("/tenants/{id}/export-data", post(export_tenant_data))
}

/// 需要脱除的敏感列名（不区分表）。
const REDACT_COLUMNS: &[&str] = &[
    "password_hash",
    "token_hash",
    "secret_hash",
    "secret_enc",
    "config_enc",
    "mfa_secret_enc",
];

fn redact_row(
    table: &str,
    row: &mut Map<String, Value>,
    tenant_id: Uuid,
    crypto: &crate::crypto::Crypto,
) {
    for col in REDACT_COLUMNS {
        if let Some(v) = row.get_mut(*col) {
            *v = Value::String("***".to_string());
        }
    }
    // CRM 手机号/邮箱：密文解密为明文导出，剔除 enc/blind 列。
    if table == "crm.customer" || table == "crm.contact" {
        let id = row["id"].as_str().and_then(|s| Uuid::parse_str(s).ok());
        let entity = if table == "crm.customer" {
            "customer"
        } else {
            "contact"
        };
        let _ = id;
        let plain_phone = row.get("phone").cloned().unwrap_or(Value::Null);
        let plain_email = row.get("email").cloned().unwrap_or(Value::Null);
        let dec_phone = decrypt_field(crypto, tenant_id, entity, id, "phone_enc", row);
        let dec_email = decrypt_field(crypto, tenant_id, entity, id, "email_enc", row);
        row.insert("phone".to_string(), dec_or_plain(dec_phone, plain_phone));
        row.insert(
            "email".to_string(),
            dec_email_or_plain(dec_email, plain_email),
        );
        for col in ["phone_enc", "email_enc", "phone_blind", "email_blind"] {
            row.remove(col);
        }
    }
}

fn dec_or_plain(dec: Option<String>, plain: Value) -> Value {
    match dec {
        Some(v) if !v.is_empty() => Value::String(v),
        _ => plain,
    }
}
fn dec_email_or_plain(dec: Option<String>, plain: Value) -> Value {
    dec_or_plain(dec, plain)
}

fn decrypt_field(
    crypto: &crate::crypto::Crypto,
    tenant_id: Uuid,
    entity: &str,
    id: Option<Uuid>,
    column: &str,
    row: &Map<String, Value>,
) -> Option<String> {
    let id = id?;
    let enc = row[column].as_str().filter(|s| !s.is_empty())?;
    crate::secret_field::open_value(
        crypto,
        enc,
        &crate::secret_field::aad(tenant_id, &format!("crm.{entity}.{column}"), id),
    )
    .ok()
    .filter(|s| !s.is_empty())
}

/// 发现带 tenant_id 的受管表（与 tenant_purge 同口径，分区父表含审计日志）。
async fn tenant_tables(pool: &sqlx::PgPool) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        r#"
        SELECT format('%I.%I', n.nspname, c.relname)
        FROM pg_class c
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname::text = ANY($1)
          AND c.relkind IN ('r', 'p')
          AND NOT c.relispartition
          AND NOT (n.nspname = 'sys' AND c.relname = 'sys_tenant')
          AND EXISTS (
              SELECT 1 FROM information_schema.columns col
              WHERE col.table_schema = n.nspname
                AND col.table_name = c.relname
                AND col.column_name = 'tenant_id'
          )
        ORDER BY n.nspname, c.relname
        "#,
    )
    .bind(TENANT_SCHEMAS)
    .fetch_all(pool)
    .await
}

/// 导出指定租户的全部数据（JSON 附件下载）。
#[utoipa::path(
    post,
    path = "/api/system/tenants/{id}/export-data",
    tag = "system",
    params(("id" = Uuid, Path, description = "租户 ID")),
    responses((status = 200, description = "JSON 数据包下载"))
)]
async fn export_tenant_data(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    require_platform(&user)?;
    require_perm(&user, crate::perms::TENANT_LIST)?;
    user.require_fresh_auth(900)?;

    let tenant_row: Option<Value> =
        sqlx::query_scalar("SELECT to_jsonb(t) FROM sys.sys_tenant t WHERE t.id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(tenant_json) = tenant_row else {
        return Err(AppError::NotFound);
    };
    let tenant_code = tenant_json["code"].as_str().unwrap_or("tenant").to_string();
    tx.commit().await?;

    let tables = tenant_tables(&state.db).await?;
    // 行数上限预检（避免一次性吃内存）。
    let mut total: i64 = 0;
    let mut counts: std::collections::BTreeMap<String, i64> = Default::default();
    {
        let mut tx = TenantTx::begin_tenant(&state.db, id).await?;
        for table in &tables {
            let sql = format!("SELECT count(*) FROM {table} WHERE tenant_id = $1");
            let n: i64 = sqlx::query_scalar(&sql)
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
            total += n;
            counts.insert(table.clone(), n);
        }
        tx.commit().await?;
    }
    if total > MAX_TOTAL_ROWS {
        return Err(AppError::Validation(format!(
            "租户数据共 {total} 行，超过单次导出上限 {MAX_TOTAL_ROWS}，请改用 DBA 逻辑备份"
        )));
    }

    let mut out_tables = Map::new();
    let mut file_refs: Vec<Value> = Vec::new();
    {
        let mut tx = TenantTx::begin_tenant(&state.db, id).await?;
        for table in &tables {
            let sql = format!("SELECT to_jsonb(t) AS j FROM {table} t WHERE t.tenant_id = $1");
            let rows: Vec<Value> = sqlx::query_scalar(&sql)
                .bind(id)
                .fetch_all(&mut *tx)
                .await?;
            let mut cleaned: Vec<Value> = Vec::with_capacity(rows.len());
            for mut row_value in rows {
                if let Value::Object(ref mut map) = row_value {
                    if table == "sys.sys_file" {
                        file_refs.push(json!({
                            "id": map.get("id").cloned().unwrap_or(Value::Null),
                            "name": map.get("name").cloned().unwrap_or(Value::Null),
                            "storageKey": map.get("storage_key").cloned().unwrap_or(Value::Null),
                            "sizeBytes": map.get("size_bytes").cloned().unwrap_or(Value::Null),
                        }));
                    }
                    redact_row(table, map, id, &state.crypto);
                }
                cleaned.push(row_value);
            }
            out_tables.insert(table.clone(), Value::Array(cleaned));
        }
        tx.commit().await?;
    }

    // 文件内容内嵌（base64）。
    let mut files_out: Vec<Value> = Vec::new();
    for f in &file_refs {
        let key = f["storageKey"].as_str().unwrap_or_default().to_string();
        let size = f["sizeBytes"].as_i64().unwrap_or(0) as u64;
        let mut entry = f.clone();
        if let Value::Object(map) = &mut entry {
            if size > MAX_FILE_BYTES {
                map.insert("contentOmitted".into(), Value::Bool(true));
            } else {
                match state.storage.load(&key).await {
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
        files_out.push(entry);
    }

    let bundle = json!({
        "format": "zcadmin-tenant-export-v1",
        "exportedAt": chrono::Utc::now().to_rfc3339(),
        "tenant": tenant_json,
        "tableCounts": counts,
        "tables": out_tables,
        "files": files_out,
    });
    let bytes = serde_json::to_vec(&bundle).map_err(|e| AppError::Internal(e.into()))?;

    crate::audit::record_user(
        &state.db,
        &user,
        "system.tenant.export_data",
        "sys_tenant",
        Some(&id.to_string()),
        Some(json!({ "code": tenant_code, "totalRows": total })),
    )
    .await;

    let mut resp = axum::body::Body::from(bytes).into_response();
    resp.headers_mut().insert(
        axum::http::header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    resp.headers_mut().insert(
        axum::http::header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!(
            "attachment; filename=\"tenant-{tenant_code}-export.json\""
        ))
        .unwrap_or_else(|_| HeaderValue::from_static("attachment")),
    );
    Ok(resp)
}
