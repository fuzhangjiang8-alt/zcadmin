//! 账单回填：按历史用量补齐账单。
//!
//! 边界：账单生成/列表在 `tenant_bills`；本模块只做回填。
//! 关键约束：仅更新允许重算的草稿，正式账单保持原值。

use crate::tenant_bill_queue::{self as queue, Backfill};
use axum::extract::Path;
use axum::extract::{Query, State};
use axum::routing::{get, post};
use axum::Router;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::response::ApiResponse;
use crate::state::AppState;
use crate::system::{require_perm, require_platform};

/// 回填路由（挂在 `/api/system` 下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/tenants/bills/backfill", post(backfill_tenant_bills))
        .route("/tenants/bills/backfills", get(history).post(submit))
        .route("/tenants/bills/backfills/{id}/cancel", post(cancel))
        .route("/tenants/bills/backfills/{id}/retry", post(retry))
}

/// 账单补生成参数。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BillBackfillQuery {
    /// 起始月份 YYYY-MM。
    pub from: String,
    /// 结束月份 YYYY-MM。
    pub to: String,
}

/// 补生成结果。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BillBackfillResult {
    /// 处理月份数。
    pub months: u64,
    /// 生成/更新账单数。
    pub bills: u64,
}

/// 补生成指定月份区间的账单。
#[utoipa::path(
    post,
    path = "/api/system/tenants/bills/backfill",
    tag = "system",
    params(
        ("from" = String, Query, description = "起始月份 YYYY-MM"),
        ("to" = String, Query, description = "结束月份 YYYY-MM")
    ),
    responses((status = 200, description = "补生成结果", body = ApiResponse<BillBackfillResult>))
)]
async fn backfill_tenant_bills(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<BillBackfillQuery>,
) -> Result<ApiResponse<BillBackfillResult>, AppError> {
    require_platform(&user)?;
    require_perm(&user, crate::perms::TENANT_EDIT)?;
    // 保留同步入口的五年跨度，含起止月共 61 个月。
    let (mut current, end) = range(q, 61)?;
    let mut months = 0;
    let mut bills = 0;
    while current <= end {
        let month = current.format("%Y-%m").to_string();
        bills += crate::tenant_usage::generate_bills(&state.db, &month)
            .await
            .map_err(|e| AppError::Internal(e.context("补生成账单失败")))?;
        months += 1;
        current = current
            .checked_add_months(chrono::Months::new(1))
            .ok_or_else(|| AppError::Internal(anyhow::anyhow!("月份溢出")))?;
    }
    Ok(ApiResponse::new(BillBackfillResult { months, bills }))
}

/// 按自然月计算闭区间，兼容同步接口，异步入口最多 60 个月。
fn range(
    q: BillBackfillQuery,
    max_months: u32,
) -> Result<(chrono::NaiveDate, chrono::NaiveDate), AppError> {
    let parse = |s| {
        crate::tenant_bill_report::month(Some(s))?
            .ok_or_else(|| AppError::Validation("请提供月份".into()))
    };
    let (start, end) = (parse(q.from)?, parse(q.to)?);
    if end < start
        || start
            .checked_add_months(chrono::Months::new(max_months))
            .is_none_or(|limit| end >= limit)
    {
        return Err(AppError::Validation(format!(
            "请按先后顺序选择不超过 {max_months} 个月的账期"
        )));
    }
    Ok((start, end))
}

/// 查询平台最近二十个任务，不返回原始数据库错误。
#[utoipa::path(get,path="/api/system/tenants/bills/backfills",tag="system",
 responses((status=200,description="近期回填记录",body=ApiResponse<Vec<Backfill>>)))]
async fn history(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<ApiResponse<Vec<Backfill>>, AppError> {
    require_platform(&user)?;
    require_perm(&user, crate::perms::TENANT_LIST)?;
    Ok(ApiResponse::new(queue::history(&state.db).await?))
}

/// 登记全平台回填任务；同一时间最多一个活动任务。
#[utoipa::path(post,path="/api/system/tenants/bills/backfills",tag="system",
 params(("from"=String,Query,description="起始 YYYY-MM"),("to"=String,Query,description="结束 YYYY-MM")),
 responses((status=200,description="回填任务",body=ApiResponse<Backfill>),(status=409,description="已有任务")))]
async fn submit(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<BillBackfillQuery>,
) -> Result<ApiResponse<Backfill>, AppError> {
    require_platform(&user)?;
    require_perm(&user, crate::perms::TENANT_EDIT)?;
    let (start, end) = range(q, 60)?;
    let job = queue::submit(&state.db, user.user_id, start, end).await?;
    audit(&state, &user, &job, "system.tenant.bills.backfill").await;
    Ok(ApiResponse::new(job))
}

/// 取消后不再启动下一账期，已提交的租户不会回滚。
#[utoipa::path(post,path="/api/system/tenants/bills/backfills/{id}/cancel",tag="system",
 params(("id"=Uuid,Path,description="任务编号")),
 responses((status=200,description="已取消",body=ApiResponse<Backfill>),(status=409,description="状态变化")))]
async fn cancel(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<ApiResponse<Backfill>, AppError> {
    require_platform(&user)?;
    require_perm(&user, crate::perms::TENANT_EDIT)?;
    let job = queue::control(&state.db, id, false).await?;
    audit(&state, &user, &job, "system.tenant.bills.cancel").await;
    Ok(ApiResponse::new(job))
}

/// 从失败或已取消任务的未完成月份继续。
#[utoipa::path(post,path="/api/system/tenants/bills/backfills/{id}/retry",tag="system",
 params(("id"=Uuid,Path,description="任务编号")),
 responses((status=200,description="已恢复排队",body=ApiResponse<Backfill>),(status=409,description="状态冲突")))]
async fn retry(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<ApiResponse<Backfill>, AppError> {
    require_platform(&user)?;
    require_perm(&user, crate::perms::TENANT_EDIT)?;
    let job = queue::control(&state.db, id, true).await?;
    audit(&state, &user, &job, "system.tenant.bills.retry").await;
    Ok(ApiResponse::new(job))
}

/// 仅记录操作与账期，保留任务编号供后续核对。
async fn audit(state: &AppState, user: &CurrentUser, job: &Backfill, action: &str) {
    crate::audit::record_user(
        &state.db,
        user,
        action,
        "sys_bill_backfill",
        Some(&job.id.to_string()),
        Some(serde_json::json!({"from":job.start_month,"to":job.end_month})),
    )
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 新旧入口对包含端点的五年区间保持各自的约束。
    #[test]
    fn inclusive_months() {
        let span = |to: &str| BillBackfillQuery {
            from: "2020-01".into(),
            to: to.into(),
        };
        assert!(range(span("2025-01"), 61).is_ok());
        assert!(range(span("2025-01"), 60).is_err());
        assert!(range(span("2024-12"), 60).is_ok());
        assert!(range(span("2019-12"), 60).is_err());
    }
}
