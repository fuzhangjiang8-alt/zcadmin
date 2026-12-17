//! 应用凭据轮换与停用（从 `app_credentials` 拆出，控制单文件 ≤ 300 行）。
//!
//! 关键约束：
//! - 统一校验 `system:app_credential:manage`；
//! - 轮换密钥属于敏感操作，需浏览器会话、15 分钟内 fresh-auth，且不能越权轮换超出自身权限的凭据；
//! - 单事务原子更新密钥哈希与密文并递增版本。

use axum::extract::{Path, State};
use axum::routing::{delete, post};
use axum::Router;
use uuid::Uuid;

use crate::app_credentials::{
    ensure_grant_allowed, prepare_token_material, AppCredentialVo, CreatedCredentialVo,
};
use crate::app_credentials_scope::ensure_target_scope_allowed;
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

/// 轮换密钥（单事务原子替换，旧令牌立即失效）。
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
    require_perm(&user, perms::APP_CREDENTIAL_MANAGE)?;
    let row: Option<(String, Uuid, Vec<String>, bool)> = sqlx::query_as(
        "SELECT c.app_id, c.user_id, c.scopes, u.is_super \
         FROM sys.sys_app_credential c \
         JOIN sys.sys_user u ON u.id = c.user_id \
         WHERE c.tenant_id = $1 AND c.id = $2 AND c.deleted_at IS NULL AND u.deleted_at IS NULL \
         FOR UPDATE OF c",
    )
    .bind(user.tenant_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((app_id, credential_user, scopes, is_super_target)) = row else {
        return Err(AppError::NotFound);
    };
    if is_super_target {
        return Err(AppError::Forbidden);
    }
    ensure_grant_allowed(&user, &scopes)?;
    ensure_target_scope_allowed(&mut tx, &user, credential_user).await?;

    let (token, secret_hash, secret_enc) =
        prepare_token_material(&state, user.tenant_id, credential_user, &app_id)?;
    let credential: AppCredentialVo = sqlx::query_as(
        "UPDATE sys.sys_app_credential \
         SET secret_hash = $3, secret_enc = $4, updated_at = now(), version = version + 1 \
         WHERE tenant_id = $1 AND id = $2 \
         RETURNING id, app_id, name, user_id, scopes, enabled, expires_at, last_used_at, created_at",
    )
    .bind(user.tenant_id)
    .bind(id)
    .bind(&secret_hash)
    .bind(&secret_enc)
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

/// 停用凭据（软停用：enabled=false，令牌立即失效）。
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
    require_perm(&user, perms::APP_CREDENTIAL_MANAGE)?;
    if user.session_id.is_none() {
        return Err(AppError::Forbidden);
    }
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
