//! 文件详情、下载与删除。
//!
//! 边界：上传/列表在 `files`；本模块处理单文件读取与删除。
//! 关键约束：下载校验租户；删除必须先提交元数据软删，再删物理文件。

use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::Response;
use axum::Router;
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::files::FileVo;
use crate::response::ApiResponse;
use crate::state::AppState;
use crate::tenant::TenantTx;

/// 文件读取路由（挂在根路径下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/files/{id}",
            axum::routing::get(get_meta).delete(delete_file),
        )
        .route("/files/{id}/content", axum::routing::get(download))
}

/// 文件元数据。
#[utoipa::path(
    get,
    path = "/api/system/files/{id}",
    tag = "system",
    params(("id" = Uuid, Path, description = "文件 id")),
    responses((status = 200, description = "文件元数据", body = ApiResponse<FileVo>))
)]
async fn get_meta(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> Result<ApiResponse<FileVo>, AppError> {
    let vo = sqlx::query_as::<_, FileVo>(
        r#"
        SELECT id, name, mime, size_bytes, created_at
        FROM sys.sys_file
        WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL
          AND (uploader_id = $3 OR $4::bool)
        "#,
    )
    .bind(id)
    .bind(user.tenant_id)
    .bind(user.user_id)
    .bind(user.has_permission(crate::perms::FILE_LIST))
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;

    tx.commit().await?;
    Ok(ApiResponse::new(vo))
}

/// 下载文件内容。
#[utoipa::path(
    get,
    path = "/api/system/files/{id}/content",
    tag = "system",
    params(("id" = Uuid, Path, description = "文件 id")),
    responses((status = 200, description = "文件字节流"))
)]
async fn download(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
    method: Method,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let (name, mime, key) = sqlx::query_as::<_, (String, String, String)>(
        "SELECT name, mime, storage_key FROM sys.sys_file
         WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL
           AND (uploader_id = $3 OR $4::bool)",
    )
    .bind(id)
    .bind(user.tenant_id)
    .bind(user.user_id)
    .bind(user.has_permission(crate::perms::FILE_LIST))
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;

    // 权限与元数据读取完成后先释放事务，磁盘读取不应长期占用数据库连接。
    tx.commit().await?;
    let mut resp = state
        .storage
        .stream(&key, method, &headers)
        .await
        .map_err(AppError::Internal)?;
    if resp.status() == StatusCode::NOT_FOUND {
        return Err(AppError::NotFound);
    }
    if !resp.status().is_success() {
        return Ok(resp);
    }
    if let Ok(v) = HeaderValue::from_str(&mime) {
        resp.headers_mut().insert(header::CONTENT_TYPE, v);
    }
    if let Ok(v) = HeaderValue::from_str(&content_disposition(&name)) {
        resp.headers_mut().insert(header::CONTENT_DISPOSITION, v);
    }
    Ok(resp)
}

/// 删除文件：先提交元数据软删，再删除物理文件；提交失败时保留原文件。
#[utoipa::path(
    delete,
    path = "/api/system/files/{id}",
    tag = "system",
    params(("id" = Uuid, Path, description = "文件 id")),
    responses((status = 200, description = "删除成功"))
)]
async fn delete_file(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> Result<ApiResponse<()>, AppError> {
    require_perm(&user, crate::perms::FILE_DELETE)?;

    let key: Option<String> = sqlx::query_scalar(
        "UPDATE sys.sys_file SET deleted_at = now() WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL RETURNING storage_key",
    )
    .bind(id)
    .bind(user.tenant_id)
    .fetch_optional(&mut *tx)
    .await?;

    let key = key.ok_or(AppError::NotFound)?;

    // 数据库提交失败必须保留文件；反过来的顺序会让仍可见的元数据指向丢失内容。
    tx.commit().await?;
    // 物理删除失败入持久化回收队列自动重试，不恢复对外可见性。
    if let Err(e) = state.storage.remove(&key).await {
        tracing::warn!(error = %e, key = %key, "删除物理文件失败，已登记回收队列");
        if let Err(enqueue_err) =
            crate::storage_gc::enqueue_pool(&state.db, &key, false, "file_delete_failed").await
        {
            tracing::error!(error = %enqueue_err, key = %key, "登记存储回收队列失败");
        }
    }

    crate::audit::record_user(
        &state.db,
        &user,
        "system.file.delete",
        "sys_file",
        Some(&id.to_string()),
        None,
    )
    .await;

    Ok(ApiResponse::new(()))
}

/// 权限校验（与 system 模块保持同一语义）。
pub(crate) fn require_perm(user: &CurrentUser, code: &str) -> Result<(), AppError> {
    if user.has_permission(code) {
        Ok(())
    } else {
        Err(AppError::Forbidden)
    }
}

/// 文件名编码为 RFC 5987 的 `filename*`，兼容中文与空格。
pub(crate) fn content_disposition(name: &str) -> String {
    let encoded: String = name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_') {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    format!("attachment; filename*=UTF-8''{encoded}")
}

/// 审计：上传动作单独记录（文件名可能敏感，只记 id 与大小）。
pub(crate) async fn kernel_audit(state: &AppState, user: &CurrentUser, vo: &FileVo) {
    crate::audit::record_user(
        &state.db,
        user,
        "system.file.upload",
        "sys_file",
        Some(&vo.id.to_string()),
        Some(serde_json::json!({ "sizeBytes": vo.size_bytes, "mime": vo.mime })),
    )
    .await;
}

/// 上传路由允许的在途请求数。
///
/// 上传是「25MB 请求体全量读进内存」的操作（`field.bytes()`），
/// 全局并发上限按 CPU×8 算（32 核就是 256）时，峰值内存可达数 GB。
/// 这里单独收口到 4：超额直接 503，让客户端重试，而不是把进程撑爆。
const MAX_CONCURRENT_UPLOADS: usize = 4;

/// 上传并发许可（进程内）。
static UPLOAD_PERMITS: std::sync::OnceLock<tokio::sync::Semaphore> = std::sync::OnceLock::new();

/// 取上传并发许可池（首次调用时按 [`MAX_CONCURRENT_UPLOADS`] 初始化）。
pub(crate) fn upload_permits() -> &'static tokio::sync::Semaphore {
    UPLOAD_PERMITS.get_or_init(|| tokio::sync::Semaphore::new(MAX_CONCURRENT_UPLOADS))
}

/// 租户可用的上传大小上限：部署配置上限与参数 `file.upload.max_mb` 的较小值。
///
/// `file.upload.max_mb = 0` 表示跟随部署配置（不额外收紧）。
pub(crate) async fn upload_limit_bytes(
    state: &AppState,
    tenant_id: uuid::Uuid,
) -> Result<u64, crate::error::AppError> {
    let mut tx = crate::tenant::TenantTx::begin_tenant(&state.db, tenant_id).await?;
    let mb = crate::config_catalog::get_i64(&mut tx, tenant_id, "file.upload.max_mb", 0, 0, 1024)
        .await?;
    tx.commit().await?;
    let tenant_max = if mb > 0 {
        mb as u64 * 1024 * 1024
    } else {
        u64::MAX
    };
    Ok(state.config.storage.max_file_bytes.min(tenant_max))
}
