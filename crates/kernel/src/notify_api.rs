//! 统一通知中心接口（F2）：我的通知、人工发布、已读、渠道配置。
//!
//! 权限：我的通知与已读为登录本人；发布与渠道配置需 `system:audit:alert`。

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::Router;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::perms;
use crate::response::ApiResponse;
use crate::state::AppState;
use crate::system::require_perm;
use crate::tenant::TenantTx;

/// 通知中心路由（挂在 `/api/system` 下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/notifications", get(list_mine).post(publish))
        .route("/notifications/{id}/read", post(mark_read))
}

/// 通知视图。
#[derive(Debug, Serialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NotificationVo {
    /// id。
    pub id: Uuid,
    /// 类型。
    pub kind: String,
    /// 标题。
    pub title: String,
    /// 正文。
    pub content: String,
    /// 载荷。
    pub payload: serde_json::Value,
    /// 状态。
    pub status: String,
    /// 是否已读。
    pub read: bool,
    /// 创建时间。
    pub created_at: DateTime<Utc>,
}

/// 我的通知查询参数。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MyNotificationsQuery {
    /// 只看未读。
    pub unread_only: Option<bool>,
}

/// 我的通知列表（最新 50 条）。
#[utoipa::path(
    get,
    path = "/api/system/notifications",
    tag = "system",
    params(("unreadOnly" = Option<bool>, Query, description = "只看未读")),
    responses((status = 200, description = "我的通知", body = ApiResponse<Vec<NotificationVo>>))
)]
async fn list_mine(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Query(q): Query<MyNotificationsQuery>,
) -> Result<ApiResponse<Vec<NotificationVo>>, AppError> {
    let unread_only = q.unread_only.unwrap_or(false);
    let rows: Vec<NotificationVo> = sqlx::query_as(
        r#"
        SELECT id, kind, title, content, payload, status,
               (read_at IS NOT NULL) AS read, created_at
        FROM sys.sys_notification
        WHERE tenant_id = $1 AND user_id = $2 AND deleted_at IS NULL
          AND ($3 = false OR read_at IS NULL)
        ORDER BY created_at DESC LIMIT 50
        "#,
    )
    .bind(user.tenant_id)
    .bind(user.user_id)
    .bind(unread_only)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(ApiResponse::new(rows))
}

/// 人工发布请求。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublishNotificationRequest {
    /// 收件用户 id。
    pub user_id: Uuid,
    /// 类型（如 security.alert）。
    pub kind: String,
    /// 标题。
    pub title: String,
    /// 正文。
    #[serde(default)]
    pub content: String,
    /// 载荷。
    #[serde(default)]
    pub payload: serde_json::Value,
}

/// 定向发布通知（进入统一投递队列）。
#[utoipa::path(
    post,
    path = "/api/system/notifications",
    tag = "system",
    request_body = PublishNotificationRequest,
    responses((status = 200, description = "已入队", body = ApiResponse<NotificationVo>))
)]
async fn publish(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    axum::Json(req): axum::Json<PublishNotificationRequest>,
) -> Result<ApiResponse<NotificationVo>, AppError> {
    require_perm(&user, perms::AUDIT_ALERT)?;
    if req.kind.trim().is_empty() || req.title.trim().is_empty() {
        return Err(AppError::Validation("kind 与 title 不能为空".into()));
    }
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sys.sys_user WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL)",
    )
    .bind(req.user_id)
    .bind(user.tenant_id)
    .fetch_one(&mut *tx)
    .await?;
    if !exists {
        return Err(AppError::NotFound);
    }
    let id = crate::notify::enqueue(
        &state.db,
        user.tenant_id,
        req.user_id,
        req.kind.trim(),
        req.title.trim(),
        &req.content,
        req.payload.clone(),
        user.user_id,
    )
    .await?;
    let row: NotificationVo = sqlx::query_as(
        "SELECT id, kind, title, content, payload, status, (read_at IS NOT NULL) AS read, created_at \
         FROM sys.sys_notification WHERE tenant_id = $1 AND id = $2",
    )
    .bind(user.tenant_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(ApiResponse::new(row))
}

/// 标记我的通知已读（幂等）。
#[utoipa::path(
    post,
    path = "/api/system/notifications/{id}/read",
    tag = "system",
    params(("id" = Uuid, Path, description = "通知 id")),
    responses((status = 200, description = "已读"))
)]
async fn mark_read(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> Result<ApiResponse<()>, AppError> {
    let affected = sqlx::query(
        "UPDATE sys.sys_notification SET read_at = COALESCE(read_at, now()), updated_at = now(), \
         version = version + 1 \
         WHERE tenant_id = $1 AND user_id = $2 AND id = $3 AND deleted_at IS NULL",
    )
    .bind(user.tenant_id)
    .bind(user.user_id)
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if affected == 0 {
        return Err(AppError::NotFound);
    }
    tx.commit().await?;
    Ok(ApiResponse::new(()))
}

/// OpenAPI 片段：通知中心。
#[derive(utoipa::OpenApi)]
#[openapi(
    paths(list_mine, publish, mark_read),
    components(schemas(
        NotificationVo, MyNotificationsQuery, PublishNotificationRequest
    )),
    tags((name = "system", description = "系统管理"))
)]
pub struct NotifyApi;
