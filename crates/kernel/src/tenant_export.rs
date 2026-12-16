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
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::state::AppState;
use crate::system::{require_perm, require_platform};
use crate::tenant::TenantTx;

const TENANT_SCHEMAS: &[&str] = &["sys", "crm", "demo", "workflow"];
const MAX_TOTAL_ROWS: i64 = 200_000;

/// 导出路由（挂在 `/api/system` 下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new().route("/tenants/{id}/export-data", post(export_tenant_data))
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

    // 审计先行（流式响应开始后不再回滚），再逐表分批流式写出（P2-3）。
    crate::audit::record_user(
        &state.db,
        &user,
        "system.tenant.export_data",
        "sys_tenant",
        Some(&id.to_string()),
        Some(json!({ "code": tenant_code, "totalRows": total })),
    )
    .await;

    let stream = crate::tenant_export_stream::build_stream(
        state.db.clone(),
        state.crypto.clone(),
        state.storage.clone(),
        id,
        tenant_json.clone(),
        &counts,
        tables,
        serde_json::to_string(&chrono::Utc::now().to_rfc3339()).unwrap_or_else(|_| "\"\"".into()),
    );
    let bytes_body = axum::body::Body::from_stream(stream);

    let mut resp = bytes_body.into_response();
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

#[cfg(test)]
mod tests {
    use crate::tenant_export_redact::should_redact_column;

    #[test]
    fn redacts_all_known_and_pattern_matched_secret_columns() {
        for col in [
            "password_hash",
            "token_hash",
            "secret_hash",
            "secret_enc",
            "config_enc",
            "mfa_secret_enc",
            "client_secret_enc",
            "code_verifier_enc",
            "code_hash",
            "salt",
            "future_api_key_enc",
        ] {
            assert!(should_redact_column(col), "必须脱敏: {col}");
        }
        for safe in ["display_name", "email", "phone"] {
            assert!(!should_redact_column(safe));
        }
    }
}
