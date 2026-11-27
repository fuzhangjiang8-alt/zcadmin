//! 站内通知（租户级广播，已读状态按用户记录在 `sys_notice_read`）。

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::extract::Query;
use crate::notices_admin::{create_notice, delete_notice, update_notice_status};
use crate::response::{ApiResponse, Page, PageMeta, PageQuery};
use crate::state::AppState;
use crate::tenant::TenantTx;
use axum::extract::{Path, State};
use axum::routing::{delete, get, patch, post};
use axum::Router;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

/// 通知视图对象。
#[derive(Debug, Serialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NoticeVo {
    /// 通知 id。
    pub id: Uuid,
    /// 标题。
    pub title: String,
    /// 正文（纯文本，前端按纯文本渲染，禁止 v-html）。
    pub content: String,
    /// 级别：info / success / warning / error。
    pub level: String,
    /// 状态：draft（草稿）/ published（已发布）。
    /// 草稿按权限隔离（需 `system:notice:add`），不是按发布者隔离；未读数固定只统计 published。
    pub status: String,
    /// 发布时间。
    pub published_at: DateTime<Utc>,
    /// 当前用户是否已读。
    pub is_read: bool,
}

/// 未读数。
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct UnreadCount {
    /// 未读通知数量。
    pub count: i64,
}

/// 发布请求。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateNoticeRequest {
    /// 标题，1~200 字符。
    pub title: String,
    /// 正文。
    pub content: String,
    /// 级别，默认 info。
    pub level: Option<String>,
    /// 初始状态：draft / published，默认 published。
    pub status: Option<String>,
}

/// 通知列表查询参数。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct NoticeQuery {
    /// 分页参数。
    #[serde(flatten)]
    pub page: PageQuery,
    /// 关键字：匹配标题或正文（可选）。
    pub keyword: Option<String>,
    /// 状态过滤：缺省只看已发布；`all` 与 `draft` 属管理视角，需要发布权限。
    pub status: Option<String>,
}

/// 通知状态变更请求。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateNoticeStatusRequest {
    /// 目标状态：draft / published。
    pub status: String,
}

/// 通知路由。
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/system/notices", get(list_notices).post(create_notice))
        .route("/api/system/notices/unread-count", get(unread_count))
        .route("/api/system/notices/read-all", post(mark_all_read))
        .route("/api/system/notices/{id}/read", post(mark_read))
        .route(
            "/api/system/notices/{id}/status",
            patch(update_notice_status),
        )
        .route("/api/system/notices/{id}", delete(delete_notice))
}

/// 通知列表（含当前用户已读状态）。
///
/// 默认只返回已发布通知，保证通知铃铛不会漏出草稿；
/// 通知公告管理页传 `status=all` 才能看到草稿，该参数需要 `system:notice:add` 权限。
#[utoipa::path(
    get,
    path = "/api/system/notices",
    tag = "system",
    params(
        ("page" = Option<u64>, Query, description = "页码"),
        ("size" = Option<u64>, Query, description = "每页条数"),
        ("keyword" = Option<String>, Query, description = "标题或正文模糊匹配"),
        ("status" = Option<String>, Query, description = "published（默认）/ draft / all")
    ),
    responses(
        (status = 200, description = "通知分页列表", body = ApiResponse<Page<NoticeVo>>),
        (status = 403, description = "查询草稿需要发布权限")
    )
)]
async fn list_notices(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Query(query): Query<NoticeQuery>,
) -> Result<ApiResponse<Page<NoticeVo>>, AppError> {
    let status = query.status.as_deref().unwrap_or("published");
    if !matches!(status, "published" | "draft" | "all") {
        return Err(AppError::Validation("非法的通知状态过滤".into()));
    }
    if status != "published" && !user.has_permission(crate::perms::NOTICE_ADD) {
        return Err(AppError::Forbidden);
    }
    let keyword = query
        .keyword
        .as_deref()
        .map(|s| format!("%{}%", s.trim()))
        .filter(|s| s != "%%");

    let rows = sqlx::query_as::<_, NoticeVo>(
        "SELECT n.id, n.title, n.content, n.level, n.status, n.published_at,
                (r.read_at IS NOT NULL) AS is_read
         FROM sys.sys_notice n LEFT JOIN sys.sys_notice_read r ON r.notice_id = n.id AND r.user_id = $2
         WHERE n.tenant_id = $1 AND n.deleted_at IS NULL
           AND ($3::text = 'all' OR n.status = $3)
           AND ($4::text IS NULL OR n.title ILIKE $4 OR n.content ILIKE $4)
         ORDER BY n.published_at DESC, n.id LIMIT $5 OFFSET $6",
    )
    .bind(user.tenant_id)
    .bind(user.user_id)
    .bind(status)
    .bind(keyword.as_deref())
    .bind(query.page.limit())
    .bind(query.page.offset())
    .fetch_all(&mut *tx)
    .await?;
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sys.sys_notice n
         WHERE n.tenant_id = $1 AND n.deleted_at IS NULL
           AND ($2::text = 'all' OR n.status = $2)
           AND ($3::text IS NULL OR n.title ILIKE $3 OR n.content ILIKE $3)",
    )
    .bind(user.tenant_id)
    .bind(status)
    .bind(keyword.as_deref())
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(ApiResponse::new(Page {
        data: rows,
        page: PageMeta::new(query.page.page(), query.page.size(), total as u64),
    }))
}

/// 未读数量（前端轮询这个接口）。
#[utoipa::path(
    get,
    path = "/api/system/notices/unread-count",
    tag = "system",
    responses((status = 200, description = "未读数量", body = ApiResponse<UnreadCount>))
)]
async fn unread_count(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
) -> Result<ApiResponse<UnreadCount>, AppError> {
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sys.sys_notice n
         WHERE n.tenant_id = $1 AND n.deleted_at IS NULL AND n.status = 'published'
           AND NOT EXISTS (SELECT 1 FROM sys.sys_notice_read r WHERE r.notice_id = n.id AND r.user_id = $2)",
    )
    .bind(user.tenant_id)
    .bind(user.user_id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(ApiResponse::new(UnreadCount { count }))
}

/// 标记单条已读。
#[utoipa::path(
    post,
    path = "/api/system/notices/{id}/read",
    tag = "system",
    params(("id" = Uuid, Path, description = "通知 id")),
    responses((status = 200, description = "标记成功"))
)]
async fn mark_read(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> Result<ApiResponse<()>, AppError> {
    // 先校验通知属于当前租户，防止跨租户探测
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sys.sys_notice WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL)",
    )
    .bind(id)
    .bind(user.tenant_id)
    .fetch_one(&mut *tx)
    .await?;
    if !exists {
        return Err(AppError::NotFound);
    }

    sqlx::query(
        "INSERT INTO sys.sys_notice_read (notice_id, user_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(user.user_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(ApiResponse::new(()))
}

/// 全部标记已读。
#[utoipa::path(
    post,
    path = "/api/system/notices/read-all",
    tag = "system",
    responses((status = 200, description = "标记成功"))
)]
async fn mark_all_read(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
) -> Result<ApiResponse<()>, AppError> {
    sqlx::query(
        "INSERT INTO sys.sys_notice_read (notice_id, user_id)
         SELECT n.id, $2 FROM sys.sys_notice n
         WHERE n.tenant_id = $1 AND n.deleted_at IS NULL AND n.status = 'published'
         ON CONFLICT DO NOTHING",
    )
    .bind(user.tenant_id)
    .bind(user.user_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(ApiResponse::new(()))
}

/// OpenAPI 片段。
#[derive(utoipa::OpenApi)]
#[openapi(
    paths(
        list_notices,
        unread_count,
        mark_read,
        mark_all_read,
        crate::notices_admin::create_notice,
        crate::notices_admin::update_notice_status,
        crate::notices_admin::delete_notice
    ),
    components(schemas(
        NoticeVo,
        UnreadCount,
        CreateNoticeRequest,
        UpdateNoticeStatusRequest
    )),
    tags((name = "system", description = "系统管理：用户/角色/权限/菜单/字典"))
)]
pub struct NoticeApi;
