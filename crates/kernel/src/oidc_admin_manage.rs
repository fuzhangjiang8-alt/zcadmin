//! OIDC 提供方更新与停用（从 `oidc_admin_api` 拆出，控制单文件 ≤ 300 行）。

use axum::extract::{Path, State};
use axum::routing::put;
use axum::Router;
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::oidc_admin_api::{validate, OidcProviderAdminVo, SaveOidcProviderRequest};
use crate::perms;
use crate::response::ApiResponse;
use crate::state::AppState;
use crate::system::require_perm;
use crate::tenant::TenantTx;

/// 更新/停用路由（挂在 `/api/system` 下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new().route(
        "/oidc-providers/{id}",
        put(update_provider).delete(disable_provider),
    )
}

/// 更新提供方（clientSecret 留空不变）。
#[utoipa::path(
    put,
    path = "/api/system/oidc-providers/{id}",
    tag = "system",
    params(("id" = Uuid, Path, description = "提供方 id")),
    request_body = SaveOidcProviderRequest,
    responses((status = 200, description = "已更新", body = ApiResponse<OidcProviderAdminVo>))
)]
async fn update_provider(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
    axum::Json(req): axum::Json<SaveOidcProviderRequest>,
) -> Result<ApiResponse<OidcProviderAdminVo>, AppError> {
    require_perm(&user, perms::AUDIT_ALERT)?;
    validate(&req, false)?;
    crate::oidc::discover(req.issuer.trim()).await?;
    let sealed = match req.client_secret.as_deref().filter(|s| !s.is_empty()) {
        Some(secret) => Some(crate::oidc::seal_client_secret(
            &state.crypto,
            user.tenant_id,
            id,
            secret,
        )?),
        None => None,
    };
    let affected = sqlx::query(
        "UPDATE sys.sys_oidc_provider SET name = $3, issuer = $4, client_id = $5, \
         client_secret_enc = COALESCE($6, client_secret_enc), enabled = $7, \
         jit_provision = $8, default_role_id = $9, allowed_email_domains = $10, auto_bind_email = $11,          updated_at = now(), version = version + 1 \
         WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL",
    )
    .bind(user.tenant_id)
    .bind(id)
    .bind(req.name.trim())
    .bind(req.issuer.trim().trim_end_matches('/'))
    .bind(req.client_id.trim())
    .bind(sealed)
    .bind(req.enabled)
    .bind(req.jit_provision)
    .bind(req.default_role_id)
    .bind(&req.allowed_email_domains)
    .bind(req.auto_bind_email)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if affected == 0 {
        return Err(AppError::NotFound);
    }
    let row: OidcProviderAdminVo = sqlx::query_as(
        "SELECT id, name, issuer, client_id, (client_secret_enc <> '') AS has_secret, \
                enabled, jit_provision, default_role_id, allowed_email_domains, auto_bind_email, created_at \
         FROM sys.sys_oidc_provider WHERE tenant_id = $1 AND id = $2",
    )
    .bind(user.tenant_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    crate::audit::record_user(
        &state.db,
        &user,
        "system.oidc_provider.update",
        "oidc_provider",
        Some(&id.to_string()),
        Some(serde_json::json!({ "name": row.name, "secretChanged": req.client_secret.is_some() })),
    )
    .await;
    Ok(ApiResponse::new(row))
}

/// 停用（软删除）提供方。
#[utoipa::path(
    delete,
    path = "/api/system/oidc-providers/{id}",
    tag = "system",
    params(("id" = Uuid, Path, description = "提供方 id")),
    responses((status = 200, description = "已停用"))
)]
async fn disable_provider(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> Result<ApiResponse<()>, AppError> {
    require_perm(&user, perms::AUDIT_ALERT)?;
    let affected = sqlx::query(
        "UPDATE sys.sys_oidc_provider SET enabled = false, deleted_at = now(), updated_at = now(), \
         version = version + 1 WHERE tenant_id = $1 AND id = $2 AND deleted_at IS NULL",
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
        "system.oidc_provider.disable",
        "oidc_provider",
        Some(&id.to_string()),
        None,
    )
    .await;
    Ok(ApiResponse::new(()))
}

/// OpenAPI 片段：OIDC 提供方更新/停用。
#[derive(utoipa::OpenApi)]
#[openapi(
    paths(update_provider, disable_provider),
    components(schemas(OidcProviderAdminVo, SaveOidcProviderRequest)),
    tags((name = "system", description = "系统管理"))
)]
pub struct OidcAdminManageApi;
