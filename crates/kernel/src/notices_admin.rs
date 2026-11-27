//! 通知的写操作（发布 / 状态切换 / 删除）。
//!
//! 从 `notices` 拆出：处理器文件超过单文件 300 行上限（arch-check R3）。
//! 读接口（列表、未读、标记已读）仍在 `notices`，两者共用 `notices` 里的 DTO。

use axum::extract::{Path, State};
use axum::Json;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::notices::{CreateNoticeRequest, NoticeVo, UpdateNoticeStatusRequest};
use crate::response::ApiResponse;
use crate::state::AppState;
use crate::tenant::TenantTx;
use uuid::Uuid;

/// 发布通知。
#[utoipa::path(
    post,
    path = "/api/system/notices",
    tag = "system",
    request_body = CreateNoticeRequest,
    responses((status = 200, description = "发布成功", body = ApiResponse<NoticeVo>))
)]
pub(crate) async fn create_notice(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Json(req): Json<CreateNoticeRequest>,
) -> Result<ApiResponse<NoticeVo>, AppError> {
    if !user.has_permission(crate::perms::NOTICE_ADD) {
        return Err(AppError::Forbidden);
    }

    let title = req.title.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(AppError::Validation("标题长度必须为 1~200 个字符".into()));
    }
    if req.content.trim().is_empty() {
        return Err(AppError::Validation("正文不能为空".into()));
    }
    let level = req.level.as_deref().unwrap_or("info");
    if !matches!(level, "info" | "success" | "warning" | "error") {
        return Err(AppError::Validation("非法的通知级别".into()));
    }
    let status = req.status.as_deref().unwrap_or("published");
    if !matches!(status, "draft" | "published") {
        return Err(AppError::Validation("非法的通知状态".into()));
    }

    let vo = sqlx::query_as::<_, NoticeVo>(
        "INSERT INTO sys.sys_notice (id, tenant_id, title, content, level, status, publisher_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING id, title, content, level, status, published_at, false AS is_read",
    )
    .bind(Uuid::now_v7())
    .bind(user.tenant_id)
    .bind(title)
    .bind(req.content.trim())
    .bind(level)
    .bind(status)
    .bind(user.user_id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    crate::audit::record_user(
        &state.db,
        &user,
        if status == "draft" {
            "system.notice.draft"
        } else {
            "system.notice.publish"
        },
        "sys_notice",
        Some(&vo.id.to_string()),
        Some(serde_json::json!({ "title": vo.title })),
    )
    .await;
    Ok(ApiResponse::new(vo))
}

/// 切换通知状态（草稿 ↔ 已发布），需 `system:notice:add` 权限。
#[utoipa::path(
    patch,
    path = "/api/system/notices/{id}/status",
    tag = "system",
    params(("id" = Uuid, Path, description = "通知 id")),
    request_body = UpdateNoticeStatusRequest,
    responses(
        (status = 200, description = "切换成功", body = ApiResponse<NoticeVo>),
        (status = 404, description = "通知不存在")
    )
)]
pub(crate) async fn update_notice_status(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateNoticeStatusRequest>,
) -> Result<ApiResponse<NoticeVo>, AppError> {
    if !user.has_permission(crate::perms::NOTICE_ADD) {
        return Err(AppError::Forbidden);
    }
    if !matches!(req.status.as_str(), "draft" | "published") {
        return Err(AppError::Validation("非法的通知状态".into()));
    }

    // 重新发布时刷新 published_at，避免「已发布」的通知停留在旧时间戳上
    let vo = sqlx::query_as::<_, NoticeVo>(
        "UPDATE sys.sys_notice
         SET status = $3,
             published_at = CASE WHEN $3 = 'published' THEN now() ELSE published_at END
         WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL
         RETURNING id, title, content, level, status, published_at, false AS is_read",
    )
    .bind(id)
    .bind(user.tenant_id)
    .bind(req.status.as_str())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;
    tx.commit().await?;

    crate::audit::record_user(
        &state.db,
        &user,
        "system.notice.status",
        "sys_notice",
        Some(&id.to_string()),
        Some(serde_json::json!({ "status": req.status })),
    )
    .await;
    Ok(ApiResponse::new(vo))
}

/// 删除/撤回通知（软删，需 `system:notice:add` 权限）。
#[utoipa::path(
    delete,
    path = "/api/system/notices/{id}",
    tag = "system",
    params(("id" = Uuid, Path, description = "通知 id")),
    responses((status = 200, description = "删除成功"))
)]
pub(crate) async fn delete_notice(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> Result<ApiResponse<()>, AppError> {
    if !user.has_permission(crate::perms::NOTICE_ADD) {
        return Err(AppError::Forbidden);
    }
    let affected = sqlx::query(
        "UPDATE sys.sys_notice SET deleted_at = now() WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL",
    )
    .bind(id)
    .bind(user.tenant_id)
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
        "system.notice.delete",
        "sys_notice",
        Some(&id.to_string()),
        None,
    )
    .await;
    Ok(ApiResponse::new(()))
}
