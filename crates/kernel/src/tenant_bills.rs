//! 租户账单：生成、列表、状态变更与对账。
//!
//! 边界：计费配置/预估在 `tenant_billing`；回填在 `tenant_bill_backfill`；
//! 收款/退款在 `tenant_bill_payments`；Excel 在 `tenant_bill_export`。
//! 关键约束：账单按月生成；状态变更需满足状态机。

use axum::extract::{Path, Query, State};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::response::{ApiResponse, Page, PageQuery};
use crate::state::AppState;
use crate::system::{require_perm, require_platform};
use crate::tenant::TenantTx;
use crate::tenant_bill_report as report;

/// 账单路由（挂在 `/api/system` 下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/tenants/bills/generate", post(generate_tenant_bills))
        .route("/tenants/bills", get(list_tenant_bills))
        .route("/tenants/bills/page", get(page_tenant_bills))
        .route("/tenants/bills/reconciliation", get(bill_reconciliation))
        .route("/tenants/bills/{id}/status", put(update_bill_status))
}

/// 租户用量查询参数。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TenantBillQuery {
    /// 月份 YYYY-MM。
    pub month: Option<String>,
}

/// 租户账单记录。
#[derive(Debug, Serialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TenantBillRow {
    /// 账单 id。
    pub id: Uuid,
    /// 租户 id。
    pub tenant_id: Uuid,
    /// 租户编码。
    pub tenant_code: String,
    /// 租户名称。
    pub tenant_name: String,
    /// 账单月份。
    pub bill_month: chrono::NaiveDate,
    /// 币种。
    pub currency: String,
    /// 本次生成用量依据：snapshot 月内快照、live 实时估算、legacy 历史未标记。
    pub usage_source: String,
    /// 确认时提交的版本。
    pub version: i64,
    /// 生成时有快照的天数，历史账单可能未知。
    pub snapshot_days: Option<i32>,
    /// 账期自然日数。
    pub month_days: i32,
    /// 平均用户数。
    pub avg_users: f64,
    /// 平均存储字节。
    pub avg_storage_bytes: i64,
    /// 用户费用（分）。
    pub user_amount_cents: i64,
    /// 存储费用（分）。
    pub storage_amount_cents: i64,
    /// 合计（分）。
    pub total_cents: i64,
    /// 已收款（分）。
    pub paid_cents: i64,
    /// 状态：draft / issued / paid / void。
    pub status: String,
    /// 创建时间。
    pub created_at: DateTime<Utc>,
}

/// 账单生成结果。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BillGenerateResult {
    /// 月份。
    pub month: String,
    /// 生成/更新的账单数。
    pub generated: u64,
}

/// 生成指定月份租户账单（幂等，重复生成覆盖草稿）。
#[utoipa::path(
    post,
    path = "/api/system/tenants/bills/generate",
    tag = "system",
    params(("month" = Option<String>, Query, description = "YYYY-MM，默认当月")),
    responses((status = 200, description = "生成结果", body = ApiResponse<BillGenerateResult>))
)]
async fn generate_tenant_bills(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<TenantBillQuery>,
) -> Result<ApiResponse<BillGenerateResult>, AppError> {
    require_platform(&user)?;
    require_perm(&user, crate::perms::TENANT_EDIT)?;
    let month = report::month(q.month)?
        .unwrap_or_else(|| Utc::now().date_naive())
        .format("%Y-%m")
        .to_string();
    let generated = crate::tenant_usage::generate_bills(&state.db, &month)
        .await
        .map_err(|e| AppError::Internal(e.context("生成账单失败")))?;

    crate::audit::record_user(
        &state.db,
        &user,
        "system.tenant.bills.generate",
        "sys_tenant_bill",
        None,
        Some(serde_json::json!({ "month": month, "generated": generated })),
    )
    .await;

    Ok(ApiResponse::new(BillGenerateResult { month, generated }))
}

/// 查询租户账单列表。
#[utoipa::path(
    get,
    path = "/api/system/tenants/bills",
    tag = "system",
    params(("month" = Option<String>, Query, description = "YYYY-MM，不传返回全部")),
    responses((status = 200, description = "兼容列表（最多 20000 条，超限请使用分页）", body = ApiResponse<Vec<TenantBillRow>>))
)]
async fn list_tenant_bills(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Query(q): Query<TenantBillQuery>,
) -> Result<ApiResponse<Vec<TenantBillRow>>, AppError> {
    require_platform(&user)?;
    require_perm(&user, crate::perms::TENANT_LIST)?;
    let rows = report::rows(
        &mut tx,
        report::month(q.month)?,
        None,
        report::MAX_ROWS + 1,
        0,
    )
    .await?;
    report::check_limit(rows.len())?;
    tx.commit().await?;
    Ok(ApiResponse::new(rows))
}

/// 账单状态变更请求。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BillStatusRequest {
    /// 页面读取时的版本，兼容期内旧客户端可省略。
    pub expected_version: Option<i64>,
    /// 目标状态：issued / paid / void。
    pub status: String,
}

/// 变更账单状态。
#[utoipa::path(
    put,
    path = "/api/system/tenants/bills/{id}/status",
    tag = "system",
    params(("id" = Uuid, Path, description = "账单 id")),
    request_body = BillStatusRequest,
    responses((status = 200, description = "已更新"), (status = 409, description = "账单版本或净收款冲突"))
)]
async fn update_bill_status(
    State(state): State<AppState>,
    user: CurrentUser,
    tx: TenantTx,
    Path(id): Path<Uuid>,
    Json(req): Json<BillStatusRequest>,
) -> Result<ApiResponse<()>, AppError> {
    require_platform(&user)?;
    require_perm(&user, crate::perms::TENANT_EDIT)?;
    let current =
        crate::tenant_bill_ledger::change(tx, id, &req.status, req.expected_version).await?;
    crate::audit::record_user(
        &state.db,
        &user,
        "system.tenant.bill.status",
        "sys_tenant_bill",
        Some(&id.to_string()),
        Some(serde_json::json!({ "from": current, "to": req.status })),
    )
    .await;
    Ok(ApiResponse::new(()))
}

/// 账单对账行。
#[derive(Debug, Serialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReconciliationRow {
    /// 租户 id。
    pub tenant_id: Uuid,
    /// 租户编码。
    pub tenant_code: String,
    /// 租户名称。
    pub tenant_name: String,
    /// 币种；同租户不同币种分别列示。
    pub currency: String,
    /// 账单数。
    pub bill_count: i64,
    /// 应收（分）。
    pub total_cents: i64,
    /// 收款（分）。
    pub paid_cents: i64,
    /// 退款（分）。
    pub refunded_cents: i64,
    /// 净收款（分）。
    pub net_cents: i64,
    /// 未收（分）。
    pub outstanding_cents: i64,
}

/// 账单对账汇总。
#[utoipa::path(
    get,
    path = "/api/system/tenants/bills/reconciliation",
    tag = "system",
    params(("month" = Option<String>, Query, description = "YYYY-MM，不传返回全部")),
    responses((status = 200, description = "对账汇总", body = ApiResponse<Vec<ReconciliationRow>>))
)]
async fn bill_reconciliation(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Query(q): Query<TenantBillQuery>,
) -> Result<ApiResponse<Vec<ReconciliationRow>>, AppError> {
    require_platform(&user)?;
    require_perm(&user, crate::perms::TENANT_LIST)?;
    let rows = report::reconcile(&mut tx, report::month(q.month)?).await?;
    tx.commit().await?;
    Ok(ApiResponse::new(rows))
}

/// 账单分页条件；日期和状态使用业务白名单，不认识的值不能降级为全量。
#[derive(Deserialize)]
struct BillPageQuery {
    #[serde(flatten)]
    page: PageQuery,
    month: Option<String>,
    status: Option<String>,
}

/// 平台账单服务端分页；保留原列表响应结构给旧客户端。
#[utoipa::path(
    get,
    path = "/api/system/tenants/bills/page",
    tag = "system",
    params(("month" = Option<String>, Query, description = "YYYY-MM"),
        ("status" = Option<String>, Query, description = "draft / issued / paid / void"),
        ("page" = Option<u64>, Query, description = "页码，从1开始"),
        ("size" = Option<u64>, Query, description = "每页1至200条")),
    responses((status = 200, description = "账单分页", body = ApiResponse<Page<TenantBillRow>>),
        (status = 422, description = "月份或状态错误"), (status = 403, description = "无平台账单权限"))
)]
async fn page_tenant_bills(
    user: CurrentUser,
    mut tx: TenantTx,
    Query(q): Query<BillPageQuery>,
) -> Result<ApiResponse<Page<TenantBillRow>>, AppError> {
    require_platform(&user)?;
    require_perm(&user, crate::perms::TENANT_LIST)?;
    let rows = report::page(
        &mut tx,
        report::month(q.month)?,
        q.status.as_deref(),
        q.page,
    )
    .await?;
    tx.commit().await?;
    Ok(ApiResponse::new(rows))
}
