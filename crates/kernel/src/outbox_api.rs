//! Outbox 事件管理接口（F1）：列表、人工发布、死信重试。
//!
//! 业务代码应通过 `outbox::record` 在同事务写入；本接口供运维与集成调用，
//! 人工发布的事件同样走后台投递（至少一次）。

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

/// Outbox 路由（挂在 `/api/system` 下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/outbox/events", get(list_events).post(publish_event))
        .route("/outbox/events/{id}/retry", post(retry_event))
}

/// 事件视图。
#[derive(Debug, Serialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OutboxEventVo {
    /// 事件 id。
    pub id: Uuid,
    /// 主题。
    pub topic: String,
    /// 聚合类型。
    pub aggregate_type: Option<String>,
    /// 聚合 id。
    pub aggregate_id: Option<String>,
    /// 载荷。
    pub payload: serde_json::Value,
    /// 状态：pending / published / dead。
    pub status: String,
    /// 已尝试次数。
    pub attempts: i32,
    /// 下次投递时间。
    pub next_attempt_at: Option<DateTime<Utc>>,
    /// 最近错误。
    pub last_error: Option<String>,
    /// 发布时间。
    pub published_at: Option<DateTime<Utc>>,
    /// 创建时间。
    pub created_at: DateTime<Utc>,
}

/// 列表查询参数。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OutboxListQuery {
    /// 状态筛选。
    pub status: Option<String>,
    /// 主题筛选（精确）。
    pub topic: Option<String>,
}

/// 人工发布请求。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublishEventRequest {
    /// 主题（字母数字与 ._-，如 `order.paid`）。
    pub topic: String,
    /// 聚合类型。
    pub aggregate_type: Option<String>,
    /// 聚合 id。
    pub aggregate_id: Option<String>,
    /// 载荷（任意 JSON）。
    pub payload: serde_json::Value,
}

/// 事件列表（最新 50 条）。
#[utoipa::path(
    get,
    path = "/api/system/outbox/events",
    tag = "system",
    params(
        ("status" = Option<String>, Query, description = "状态筛选"),
        ("topic" = Option<String>, Query, description = "主题筛选（精确）")
    ),
    responses((status = 200, description = "事件列表", body = ApiResponse<Vec<OutboxEventVo>>))
)]
async fn list_events(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Query(q): Query<OutboxListQuery>,
) -> Result<ApiResponse<Vec<OutboxEventVo>>, AppError> {
    require_perm(&user, perms::AUDIT_LIST)?;
    let status = q
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| matches!(*s, "pending" | "published" | "dead"));
    let topic = q.topic.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let rows: Vec<OutboxEventVo> = sqlx::query_as(
        r#"
        SELECT id, topic, aggregate_type, aggregate_id, payload, status, attempts,
               next_attempt_at, last_error, published_at, created_at
        FROM sys.sys_outbox_event
        WHERE tenant_id = $1 AND deleted_at IS NULL
          AND ($2::text IS NULL OR status = $2)
          AND ($3::text IS NULL OR topic = $3)
        ORDER BY created_at DESC LIMIT 50
        "#,
    )
    .bind(user.tenant_id)
    .bind(status)
    .bind(topic)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(ApiResponse::new(rows))
}

/// 人工发布事件（进入统一投递队列）。
#[utoipa::path(
    post,
    path = "/api/system/outbox/events",
    tag = "system",
    request_body = PublishEventRequest,
    responses((status = 200, description = "事件已入队", body = ApiResponse<OutboxEventVo>))
)]
async fn publish_event(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    axum::Json(req): axum::Json<PublishEventRequest>,
) -> Result<ApiResponse<OutboxEventVo>, AppError> {
    require_perm(&user, perms::AUDIT_ALERT)?;
    let topic = req.topic.trim();
    if topic.is_empty()
        || topic.len() > 128
        || !topic
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(AppError::Validation(
            "主题非法（只允许字母数字与 ._-，长度 1~128）".into(),
        ));
    }
    let id = crate::outbox::record(
        &mut tx,
        user.tenant_id,
        user.user_id,
        topic,
        req.aggregate_type.as_deref(),
        req.aggregate_id.as_deref(),
        req.payload.clone(),
    )
    .await?;
    let created: OutboxEventVo = sqlx::query_as(
        "SELECT id, topic, aggregate_type, aggregate_id, payload, status, attempts, \
                next_attempt_at, last_error, published_at, created_at \
         FROM sys.sys_outbox_event WHERE tenant_id = $1 AND id = $2",
    )
    .bind(user.tenant_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    crate::audit::record_user(
        &state.db,
        &user,
        "system.outbox.publish",
        "outbox_event",
        Some(&id.to_string()),
        Some(serde_json::json!({ "topic": topic })),
    )
    .await;
    Ok(ApiResponse::new(created))
}

/// 死信重试：重置为 pending 并清零尝试。
#[utoipa::path(
    post,
    path = "/api/system/outbox/events/{id}/retry",
    tag = "system",
    params(("id" = Uuid, Path, description = "事件 id")),
    responses((status = 200, description = "已重置", body = ApiResponse<OutboxEventVo>))
)]
async fn retry_event(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> Result<ApiResponse<OutboxEventVo>, AppError> {
    require_perm(&user, perms::AUDIT_ALERT)?;
    let affected = sqlx::query(
        "UPDATE sys.sys_outbox_event SET status = 'pending', attempts = 0, \
         next_attempt_at = NULL, last_error = NULL, updated_at = now(), version = version + 1 \
         WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL",
    )
    .bind(user.tenant_id)
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if affected == 0 {
        return Err(AppError::NotFound);
    }
    let row: OutboxEventVo = sqlx::query_as(
        "SELECT id, topic, aggregate_type, aggregate_id, payload, status, attempts, \
                next_attempt_at, last_error, published_at, created_at \
         FROM sys.sys_outbox_event WHERE tenant_id = $1 AND id = $2",
    )
    .bind(user.tenant_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    crate::audit::record_user(
        &state.db,
        &user,
        "system.outbox.retry",
        "outbox_event",
        Some(&id.to_string()),
        None,
    )
    .await;
    Ok(ApiResponse::new(row))
}

/// OpenAPI 片段：Outbox 接口。
#[derive(utoipa::OpenApi)]
#[openapi(
    paths(list_events, publish_event, retry_event),
    components(schemas(OutboxEventVo, OutboxListQuery, PublishEventRequest)),
    tags((name = "system", description = "系统管理"))
)]
pub struct OutboxApi;
