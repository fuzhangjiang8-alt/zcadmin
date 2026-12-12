//! 租户物理清理接口（超过保留期的已删除租户）。
//!
//! 边界：租户软删除/恢复在 `tenant_admin`；清理执行在 `tenant_purge` 领域模块。
//! 关键约束：默认 30 天保留期；dry-run 只统计不删除。

use axum::extract::{Query, State};
use axum::routing::post;
use axum::Router;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::response::ApiResponse;
use crate::state::AppState;
use crate::system::{require_perm, require_platform};

/// 清理路由（挂在 `/api/system` 下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new().route("/tenants/purge", post(purge_tenants))
}

/// 租户物理清理参数。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TenantPurgeQuery {
    /// 保留天数（默认 30）。
    pub retention_days: Option<i64>,
    /// 仅统计不删除。
    pub dry_run: Option<bool>,
    /// 可选的租户 ID 列表，多个 ID 用逗号分隔。
    pub tenant_ids: Option<String>,
}

/// 单个租户清理明细。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TenantPurgeDetail {
    /// 租户编码。
    pub code: String,
    /// 预览或实际处理的租户唯一标识。
    pub tenant_id: Uuid,
    /// 预览或删除的用户数。
    pub users: i64,
    /// 预览或删除的文件记录数。
    pub files: i64,
    /// 预览时各表的记录数，实际执行时省略。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table_rows: Option<std::collections::BTreeMap<String, i64>>,
}

/// 租户物理清理结果。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TenantPurgeResult {
    /// 命中的租户编码。
    pub tenants: Vec<String>,
    /// 实际删除数。
    pub purged: u64,
    /// 是否 dry-run。
    pub dry_run: bool,
    /// 清理明细。
    pub details: Vec<TenantPurgeDetail>,
}

/// 物理清理超过保留期的已删除租户。
#[utoipa::path(
    post,
    path = "/api/system/tenants/purge",
    tag = "system",
    params(
        ("retentionDays" = Option<i64>, Query, description = "保留天数，默认 30"),
        ("dryRun" = Option<bool>, Query, description = "仅统计"),
        ("tenantIds" = Option<String>, Query, description = "可选的租户 ID 列表，用逗号分隔")
    ),
    responses((status = 200, description = "清理结果", body = ApiResponse<TenantPurgeResult>))
)]
async fn purge_tenants(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<TenantPurgeQuery>,
) -> Result<ApiResponse<TenantPurgeResult>, AppError> {
    require_platform(&user)?;
    require_perm(&user, crate::perms::TENANT_DELETE)?;
    // 物理删除不可恢复：非预览必须具备 15 分钟内的一手认证证据（登录或 step-up）。
    if !q.dry_run.unwrap_or(false) {
        user.require_fresh_auth(900)?;
    }
    let retention_days = q.retention_days.unwrap_or(30).clamp(0, 3650);
    let dry_run = q.dry_run.unwrap_or(false);
    let selected = q.tenant_ids.as_deref().map(parse_tenant_ids).transpose()?;
    let outcome = crate::tenant_purge::purge_selected_tenants(
        &state.db,
        retention_days,
        dry_run,
        selected.as_deref(),
    )
    .await
    .map_err(|e| AppError::Internal(e.context("清理租户失败")))?;
    let details: Vec<TenantPurgeDetail> = outcome
        .details
        .iter()
        .map(|d| TenantPurgeDetail {
            code: d.code.clone(),
            tenant_id: d.tenant_id,
            users: d.users,
            files: d.files,
            table_rows: dry_run.then(|| d.table_rows.clone()),
        })
        .collect();
    crate::audit::record_user(
        &state.db,
        &user,
        if dry_run {
            "system.tenant.purge.preview"
        } else {
            "system.tenant.purge"
        },
        "sys_tenant",
        None,
        Some(serde_json::json!({
            "retentionDays": retention_days,
            "tenants": outcome.tenants,
            "purged": outcome.purged,
            "details": details
        })),
    )
    .await;
    Ok(ApiResponse::new(TenantPurgeResult {
        tenants: outcome.tenants,
        purged: outcome.purged,
        dry_run,
        details,
    }))
}

/// 将已预览的目标解析为租户 ID，非法或空目标不会退回到全量清理。
fn parse_tenant_ids(raw: &str) -> Result<Vec<Uuid>, AppError> {
    raw.split(',')
        .map(|value| {
            Uuid::parse_str(value.trim())
                .map_err(|_| AppError::Validation("租户 ID 格式无效".into()))
        })
        .collect()
}
