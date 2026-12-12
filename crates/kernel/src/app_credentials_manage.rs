//! 应用凭据轮换与停用（从 `app_credentials` 拆出，控制单文件 ≤ 300 行）。

use axum::extract::{Path, State};
use axum::routing::{delete, post};
use axum::Router;
use uuid::Uuid;

use crate::app_credentials::{issue_token, AppCredentialVo, CreatedCredentialVo};
use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::perms;
use crate::response::ApiResponse;
use crate::state::AppState;
use crate::system::require_perm;
use crate::tenant::TenantTx;

/// 轮换/停用路由（挂在 `/api/system` 下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/app-credentials/{id}", delete(disable_credential))
        .route("/app-credentials/{id}/rotate", post(rotate_credential))
}

/// 轮换密钥（旧令牌立即失效）。
#[utoipa::path(
    post,
    path = "/api/system/app-credentials/{id}/rotate",
    tag = "system",
    params(("id" = Uuid, Path, description = "凭据 id")),
    responses((status = 200, description = "新令牌（仅一次）", body = ApiResponse<CreatedCredentialVo>))
)]
async fn rotate_credential(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> Result<ApiResponse<CreatedCredentialVo>, AppError> {
    require_perm(&user, perms::AUDIT_ALERT)?;
    let row: Option<(String, Uuid)> = sqlx::query_as(
        "SELECT app_id, user_id FROM sys.sys_app_credential \
         WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL",
    )
    .bind(user.tenant_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((app_id, credential_user)) = row else {
        return Err(AppError::NotFound);
    };
    tx.commit().await?;
    let token = issue_token(&state, user.tenant_id, id, credential_user, &app_id).await?;
    let mut tx = TenantTx::begin_tenant(&state.db, user.tenant_id).await?;
    let credential: AppCredentialVo = sqlx::query_as(
        "SELECT id, app_id, name, user_id, scopes, enabled, expires_at, last_used_at, created_at \
         FROM sys.sys_app_credential WHERE tenant_id = $1 AND id = $2",
    )
    .bind(user.tenant_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    crate::audit::record_user(
        &state.db,
        &user,
        "system.app_credential.rotate",
        "app_credential",
        Some(&id.to_string()),
        Some(serde_json::json!({ "appId": app_id })),
    )
    .await;
    Ok(ApiResponse::new(CreatedCredentialVo { credential, token }))
}

/// 停用凭据（软：enabled=false，令牌立即失效）。
#[utoipa::path(
    delete,
    path = "/api/system/app-credentials/{id}",
    tag = "system",
    params(("id" = Uuid, Path, description = "凭据 id")),
    responses((status = 200, description = "已停用"))
)]
async fn disable_credential(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> Result<ApiResponse<()>, AppError> {
    require_perm(&user, perms::AUDIT_ALERT)?;
    let affected = sqlx::query(
        "UPDATE sys.sys_app_credential SET enabled = false, updated_at = now(), version = version + 1 \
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
    tx.commit().await?;
    crate::audit::record_user(
        &state.db,
        &user,
        "system.app_credential.disable",
        "app_credential",
        Some(&id.to_string()),
        None,
    )
    .await;
    Ok(ApiResponse::new(()))
}

/// OpenAPI 片段：应用凭据轮换/停用。
#[derive(utoipa::OpenApi)]
#[openapi(
    paths(rotate_credential, disable_credential),
    components(schemas(AppCredentialVo, CreatedCredentialVo)),
    tags((name = "system", description = "系统管理"))
)]
pub struct AppCredentialManageApi;
