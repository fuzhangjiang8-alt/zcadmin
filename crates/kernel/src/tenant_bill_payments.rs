//! 账单收款与退款接口。
//!
//! 边界：账单主体/状态在 `tenant_admin`；对账与催收在各自模块。
//! 关键约束：收款/退款都写流水表，并在收满时自动把账单置为 paid。

use crate::response::{Page, PageQuery};
use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::response::ApiResponse;
use crate::state::AppState;
use crate::system::{require_perm, require_platform};
use crate::tenant::TenantTx;
use crate::tenant_bill_ledger::{post as post_entry, Entry};

/// 收款/退款路由（挂在 `/api/system` 下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/tenants/bills/{id}/payments",
            get(list_bill_payments).post(create_bill_payment),
        )
        .route("/tenants/bills/{id}/payments/page", get(page_bill_payments))
        .route("/tenants/bills/{id}/refunds", post(create_bill_refund))
}

/// 收款流水。
#[derive(Debug, Serialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BillPaymentVo {
    /// 流水 id。
    pub id: Uuid,
    /// 账单 id。
    pub bill_id: Uuid,
    /// 金额（分）。
    pub amount_cents: i64,
    /// 类型：payment / refund。
    pub kind: String,
    /// 方式。
    pub method: String,
    /// 外部凭证号。
    pub reference: Option<String>,
    /// 备注。
    pub note: Option<String>,
    /// 创建时间。
    pub created_at: DateTime<Utc>,
}

/// 收款请求。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BillPaymentRequest {
    /// 同一账单每次新操作使用新的 UUID；重试原请求复用，旧客户端可省略。
    pub request_id: Option<Uuid>,
    /// 金额（分）。
    pub amount_cents: i64,
    /// 方式：bank / cash / other。
    pub method: String,
    /// 外部凭证号。
    pub reference: Option<String>,
    /// 备注。
    pub note: Option<String>,
}

/// 查询账单收款流水。
#[utoipa::path(
    get,
    path = "/api/system/tenants/bills/{id}/payments",
    tag = "system",
    params(("id" = Uuid, Path, description = "账单 id")),
    responses((status = 200, description = "收款流水", body = ApiResponse<Vec<BillPaymentVo>>))
)]
async fn list_bill_payments(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> Result<ApiResponse<Vec<BillPaymentVo>>, AppError> {
    require_platform(&user)?;
    require_perm(&user, crate::perms::TENANT_LIST)?;
    let rows: Vec<BillPaymentVo> = sqlx::query_as(
        "SELECT id, bill_id, amount_cents, kind, method, reference, note, created_at
         FROM sys.sys_tenant_bill_payment WHERE bill_id = $1 ORDER BY created_at",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    Ok(ApiResponse::new(rows))
}

/// 登记收款；收满后账单自动置为 paid。
#[utoipa::path(
    post,
    path = "/api/system/tenants/bills/{id}/payments",
    tag = "system",
    params(("id" = Uuid, Path, description = "账单 id")),
    request_body = BillPaymentRequest,
    responses((status = 200, description = "已登记", body = ApiResponse<BillPaymentVo>), (status = 409, description = "请求编号冲突或余额异常"))
)]
async fn create_bill_payment(
    State(state): State<AppState>,
    user: CurrentUser,
    tx: TenantTx,
    Path(id): Path<Uuid>,
    Json(req): Json<BillPaymentRequest>,
) -> Result<ApiResponse<BillPaymentVo>, AppError> {
    require_platform(&user)?;
    require_perm(&user, crate::perms::TENANT_EDIT)?;
    if req.amount_cents <= 0 {
        return Err(AppError::Validation("收款金额必须大于 0".into()));
    }
    if req.method.trim().is_empty() {
        return Err(AppError::Validation("收款方式不能为空".into()));
    }
    let (vo, created) = post_entry(
        tx,
        id,
        user.user_id,
        Entry {
            request_id: req.request_id,
            kind: "payment",
            amount: req.amount_cents,
            method: req.method.trim(),
            reference: req.reference.as_deref(),
            note: req.note.as_deref(),
        },
    )
    .await?;
    if !created {
        return Ok(ApiResponse::new(vo));
    }
    crate::audit::record_user(
        &state.db,
        &user,
        "system.tenant.bill.payment",
        "sys_tenant_bill",
        Some(&id.to_string()),
        Some(serde_json::json!({
            "paymentId": vo.id, "requestId": req.request_id, "amountCents": req.amount_cents,
            "method": req.method,
            "reference": req.reference
        })),
    )
    .await;
    Ok(ApiResponse::new(vo))
}

/// 退款请求。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BillRefundRequest {
    /// 同一账单每次新操作使用新的 UUID；重试原请求复用，旧客户端可省略。
    pub request_id: Option<Uuid>,
    /// 退款金额（分）。
    pub amount_cents: i64,
    /// 退款原因。
    pub reason: String,
}

/// 登记退款/冲正。
#[utoipa::path(
    post,
    path = "/api/system/tenants/bills/{id}/refunds",
    tag = "system",
    params(("id" = Uuid, Path, description = "账单 id")),
    request_body = BillRefundRequest,
    responses((status = 200, description = "已退款", body = ApiResponse<BillPaymentVo>), (status = 409, description = "请求编号冲突或余额异常"))
)]
async fn create_bill_refund(
    State(state): State<AppState>,
    user: CurrentUser,
    tx: TenantTx,
    Path(id): Path<Uuid>,
    Json(req): Json<BillRefundRequest>,
) -> Result<ApiResponse<BillPaymentVo>, AppError> {
    require_platform(&user)?;
    require_perm(&user, crate::perms::TENANT_EDIT)?;
    if req.amount_cents <= 0 {
        return Err(AppError::Validation("退款金额必须大于 0".into()));
    }
    if req.reason.trim().is_empty() {
        return Err(AppError::Validation("退款原因不能为空".into()));
    }
    let (vo, created) = post_entry(
        tx,
        id,
        user.user_id,
        Entry {
            request_id: req.request_id,
            kind: "refund",
            amount: req.amount_cents,
            method: "refund",
            reference: None,
            note: Some(req.reason.trim()),
        },
    )
    .await?;
    if !created {
        return Ok(ApiResponse::new(vo));
    }
    crate::audit::record_user(
        &state.db,
        &user,
        "system.tenant.bill.refund",
        "sys_tenant_bill",
        Some(&id.to_string()),
        Some(serde_json::json!({
            "paymentId": vo.id, "requestId": req.request_id, "amountCents": req.amount_cents,
            "reason": req.reason
        })),
    )
    .await;
    Ok(ApiResponse::new(vo))
}

/// 按账单分页查询收退款，旧全量接口保留兼容；按时间和流水 ID 倒序。
#[utoipa::path(get,path="/api/system/tenants/bills/{id}/payments/page",tag="system",
 params(("id"=Uuid,Path,description="账单 id"),("page"=Option<u64>,Query),("size"=Option<u64>,Query)),
 responses((status=200,description="收退款分页",body=ApiResponse<Page<BillPaymentVo>>)))]
async fn page_bill_payments(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Query(page): Query<PageQuery>,
) -> Result<ApiResponse<Page<BillPaymentVo>>, AppError> {
    require_platform(&user)?;
    require_perm(&user, crate::perms::TENANT_LIST)?;
    let mut tx = TenantTx::platform_snapshot(&state.db, &user).await?;
    let result = crate::tenant_bill_repository::payments(&mut tx, id, page).await?;
    tx.commit().await?;
    Ok(ApiResponse::new(result))
}
