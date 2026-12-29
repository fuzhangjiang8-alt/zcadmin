//! 租户计费配置、账单预估与账单导出（CSV/JSON）。
//!
//! 边界：账单生成/列表/状态在 `tenant_admin`；Excel 导出在 `tenant_bill_export`。
//! 关键约束：计费配置按租户保存；账单预估按当月用量计算。

use axum::extract::{Path, Query, State};
use axum::routing::{get, put};
use axum::{Json, Router};
use chrono::{Datelike, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::response::ApiResponse;
use crate::state::AppState;
use crate::system::{require_perm, require_platform};
use crate::tenant::TenantTx;
use crate::tenant_bills::TenantBillQuery;

/// 计费/账单路由（挂在 `/api/system` 下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/tenants/{id}/billing", put(update_tenant_billing))
        .route("/tenants/{id}/bill", get(tenant_bill))
        .route("/tenants/bills/export", get(export_tenant_bills))
}

/// 租户计费配置请求。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TenantBillingRequest {
    /// 每用户每月单价（分）。
    pub price_per_user_month_cents: i32,
    /// 每 GB 每月单价（分）。
    pub price_per_gb_month_cents: i32,
    /// 币种。
    pub currency: String,
}

/// 租户账单预估。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TenantBillVo {
    /// 月份 YYYY-MM。
    pub month: String,
    /// 币种。
    pub currency: String,
    /// 实时估算 live 或月内快照 snapshot；价格为当前租户报价。
    pub usage_source: String,
    /// 平均用户数。
    pub avg_users: f64,
    /// 平均存储字节。
    pub avg_storage_bytes: f64,
    /// 用户费用（分）。
    pub user_amount_cents: i64,
    /// 存储费用（分）。
    pub storage_amount_cents: i64,
    /// 合计（分）。
    pub total_cents: i64,
}

/// 更新租户计费单价。
#[utoipa::path(
    put,
    path = "/api/system/tenants/{id}/billing",
    tag = "system",
    params(("id" = Uuid, Path, description = "租户 id")),
    request_body = TenantBillingRequest,
    responses((status = 200, description = "已更新"))
)]
async fn update_tenant_billing(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
    Json(req): Json<TenantBillingRequest>,
) -> Result<ApiResponse<()>, AppError> {
    require_platform(&user)?;
    require_perm(&user, crate::perms::TENANT_EDIT)?;
    if req.price_per_user_month_cents < 0 || req.price_per_gb_month_cents < 0 {
        return Err(AppError::Validation("计费单价不能为负".into()));
    }
    if req.currency.len() != 3 || !req.currency.bytes().all(|c| c.is_ascii_alphabetic()) {
        return Err(AppError::Validation("币种必须为 3 位代码".into()));
    }
    let affected = sqlx::query(
        "UPDATE sys.sys_tenant
         SET price_per_user_month_cents = $1,
             price_per_gb_month_cents = $2,
             currency = $3,
             updated_at = now()
         WHERE id = $4 AND deleted_at IS NULL",
    )
    .bind(req.price_per_user_month_cents)
    .bind(req.price_per_gb_month_cents)
    .bind(req.currency.to_uppercase())
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if affected == 0 {
        return Err(AppError::NotFound);
    }
    tx.commit().await?;
    crate::audit::record_user(
        &state.db,
        &user,
        "system.tenant.billing",
        "sys_tenant",
        Some(&id.to_string()),
        Some(serde_json::json!({
            "pricePerUserMonthCents": req.price_per_user_month_cents,
            "pricePerGbMonthCents": req.price_per_gb_month_cents,
            "currency": req.currency
        })),
    )
    .await;
    Ok(ApiResponse::new(()))
}

/// 查询租户月度账单预估。
#[utoipa::path(
    get,
    path = "/api/system/tenants/{id}/bill",
    tag = "system",
    params(
        ("id" = Uuid, Path, description = "租户 id"),
        ("month" = Option<String>, Query, description = "YYYY-MM，默认当月")
    ),
    responses((status = 200, description = "账单预估", body = ApiResponse<TenantBillVo>))
)]
async fn tenant_bill(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Query(q): Query<TenantBillQuery>,
) -> Result<ApiResponse<TenantBillVo>, AppError> {
    require_platform(&user)?;
    require_perm(&user, crate::perms::TENANT_LIST)?;
    let date =
        crate::tenant_bill_report::month(q.month)?.unwrap_or_else(|| Utc::now().date_naive());
    let date = date
        .with_day(1)
        .ok_or_else(|| AppError::Validation("月份无效".into()))?;
    let month = date.format("%Y-%m").to_string();
    let (currency, price_user, price_gb): (String, i32, i32) = sqlx::query_as(
        "SELECT currency, price_per_user_month_cents, price_per_gb_month_cents
         FROM sys.sys_tenant WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    let q = crate::tenant_bill_usage::preview(&state.db, id, date, price_user, price_gb).await?;
    Ok(ApiResponse::new(TenantBillVo {
        month,
        currency,
        usage_source: q.source,
        avg_users: q.users,
        avg_storage_bytes: q.storage,
        user_amount_cents: q.user_amount,
        storage_amount_cents: q.storage_amount,
        total_cents: q.total,
    }))
}

/// 按当前报价导出租户月度用量预估（CSV，非正式应收对账）。
#[utoipa::path(
    get,
    path = "/api/system/tenants/bills/export",
    tag = "system",
    params(("month" = Option<String>, Query, description = "YYYY-MM，默认当月")),
    responses((status = 200, description = "预估 CSV（含用量依据，非正式对账）"))
)]
async fn export_tenant_bills(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<TenantBillQuery>,
) -> Result<axum::response::Response, AppError> {
    use axum::response::IntoResponse;
    require_platform(&user)?;
    require_perm(&user, crate::perms::TENANT_LIST)?;
    let date =
        crate::tenant_bill_report::month(q.month)?.unwrap_or_else(|| Utc::now().date_naive());
    let date = date
        .with_day(1)
        .ok_or_else(|| AppError::Validation("月份无效".into()))?;
    let month = date.format("%Y-%m").to_string();
    let tenants = crate::tenant_bill_usage::estimates(&state.db, &user, date).await?;
    let mut csv = String::from(
        "tenant_code,tenant_name,month,currency,avg_users,avg_storage_gb,user_amount_cents,storage_amount_cents,total_cents,usage_source\n",
    );
    for row in tenants {
        let q = row.quote;
        csv.push_str(&format!(
            "{},{},{},{},{:.2},{:.4},{},{},{},{}\n",
            escape_csv(&row.code),
            escape_csv(&row.name),
            month,
            escape_csv(&row.currency),
            q.users,
            q.storage / 1073741824.0,
            q.user_amount,
            q.storage_amount,
            q.total,
            q.source
        ));
    }
    let filename = format!("tenant-estimate-{month}.csv");
    Ok((
        [
            (
                axum::http::header::CONTENT_TYPE,
                "text/csv; charset=utf-8".to_string(),
            ),
            (
                axum::http::header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
        ],
        csv,
    )
        .into_response())
}

/// 租户填写的文本始终作为文本导出；转义分隔符和换行，不将内容解释为工作表公式。
fn escape_csv(value: &str) -> String {
    if value.trim_start().starts_with(['=', '+', '-', '@']) {
        return format!("\"'{}\"", value.replace('"', "\"\""));
    }
    if value.contains(',') || value.contains('"') || value.contains(['\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    /// 逗号、双引号、回车及公式前缀不应破坏单元格边界。
    #[test]
    fn estimate_csv_preserves_text() {
        assert_eq!(super::escape_csv("normal"), "normal");
        assert_eq!(super::escape_csv("=1+1"), "\"'=1+1\"");
        assert_eq!(super::escape_csv("a,b\"c\r"), "\"a,b\"\"c\r\"");
    }
}
