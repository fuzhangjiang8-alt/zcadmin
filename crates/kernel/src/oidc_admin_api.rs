//! OIDC 提供方管理接口（S8）：配置 CRUD（client_secret 加密存储）。

use axum::extract::State;
use axum::routing::get;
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

/// 提供方管理路由（挂在 `/api/system` 下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/oidc-providers", get(list_providers).post(create_provider))
        .merge(crate::oidc_admin_manage::router())
}

/// 提供方视图（不回密钥）。
#[derive(Debug, Serialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OidcProviderAdminVo {
    /// id。
    pub id: Uuid,
    /// 显示名。
    pub name: String,
    /// issuer。
    pub issuer: String,
    /// client_id。
    pub client_id: String,
    /// 是否已配置密钥。
    pub has_secret: bool,
    /// 是否启用。
    pub enabled: bool,
    /// 是否允许 JIT 开通。
    pub jit_provision: bool,
    /// JIT 默认角色。
    pub default_role_id: Option<Uuid>,
    /// 允许的邮箱域名白名单（空 = 不限）。
    pub allowed_email_domains: Vec<String>,
    /// 是否允许已验证邮箱自动绑定普通账号。
    pub auto_bind_email: bool,
    /// 创建时间。
    pub created_at: DateTime<Utc>,
}

/// 创建/更新请求。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SaveOidcProviderRequest {
    /// 显示名。
    pub name: String,
    /// issuer URL。
    pub issuer: String,
    /// client_id。
    pub client_id: String,
    /// client_secret（创建必填；更新留空表示不变）。
    #[serde(default)]
    pub client_secret: Option<String>,
    /// 是否启用。
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 是否允许 JIT。
    #[serde(default)]
    pub jit_provision: bool,
    /// JIT 默认角色（可选）。
    pub default_role_id: Option<Uuid>,
    /// 允许的邮箱域名白名单（空 = 不限；条目如 `corp.example`）。
    #[serde(default)]
    pub allowed_email_domains: Vec<String>,
    /// 是否允许已验证邮箱自动绑定普通账号（默认 false；超管永不生效）。
    #[serde(default)]
    pub auto_bind_email: bool,
}

fn default_true() -> bool {
    true
}

pub(crate) fn validate(
    req: &SaveOidcProviderRequest,
    secret_required: bool,
) -> Result<(), AppError> {
    if req.name.trim().is_empty() || req.name.chars().count() > 128 {
        return Err(AppError::Validation("名称长度需为 1~128".into()));
    }
    let issuer = req.issuer.trim();
    if !(issuer.starts_with("https://") || issuer.starts_with("http://")) || issuer.len() > 512 {
        return Err(AppError::Validation("issuer 须为 http(s) URL".into()));
    }
    if req.client_id.trim().is_empty() || req.client_id.chars().count() > 256 {
        return Err(AppError::Validation("clientId 非法".into()));
    }
    if secret_required && req.client_secret.as_deref().is_none_or(|s| s.is_empty()) {
        return Err(AppError::Validation("创建时 clientSecret 必填".into()));
    }
    Ok(())
}

/// 提供方列表。
#[utoipa::path(
    get,
    path = "/api/system/oidc-providers",
    tag = "system",
    responses((status = 200, description = "提供方列表", body = ApiResponse<Vec<OidcProviderAdminVo>>))
)]
async fn list_providers(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
) -> Result<ApiResponse<Vec<OidcProviderAdminVo>>, AppError> {
    require_perm(&user, perms::AUDIT_ALERT)?;
    let rows: Vec<OidcProviderAdminVo> = sqlx::query_as(
        "SELECT id, name, issuer, client_id, (client_secret_enc <> '') AS has_secret, \
                enabled, jit_provision, default_role_id, allowed_email_domains, auto_bind_email, created_at \
         FROM sys.sys_oidc_provider WHERE tenant_id = $1 AND deleted_at IS NULL ORDER BY created_at DESC",
    )
    .bind(user.tenant_id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(ApiResponse::new(rows))
}

/// 创建提供方（先验发现文档可用）。
#[utoipa::path(
    post,
    path = "/api/system/oidc-providers",
    tag = "system",
    request_body = SaveOidcProviderRequest,
    responses(
        (status = 200, description = "已创建", body = ApiResponse<OidcProviderAdminVo>),
        (status = 409, description = "名称已存在"),
        (status = 422, description = "参数或发现文档无效")
    )
)]
async fn create_provider(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    axum::Json(req): axum::Json<SaveOidcProviderRequest>,
) -> Result<ApiResponse<OidcProviderAdminVo>, AppError> {
    require_perm(&user, perms::AUDIT_ALERT)?;
    validate(&req, true)?;
    crate::oidc::discover(req.issuer.trim()).await?;
    let id = Uuid::now_v7();
    let sealed = crate::oidc::seal_client_secret(
        &state.crypto,
        user.tenant_id,
        id,
        req.client_secret.as_deref().unwrap_or_default(),
    )?;
    let inserted = sqlx::query(
        "INSERT INTO sys.sys_oidc_provider \
         (id, tenant_id, name, issuer, client_id, client_secret_enc, enabled, jit_provision, default_role_id, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(id)
    .bind(user.tenant_id)
    .bind(req.name.trim())
    .bind(req.issuer.trim().trim_end_matches('/'))
    .bind(req.client_id.trim())
    .bind(sealed)
    .bind(req.enabled)
    .bind(req.jit_provision)
    .bind(req.default_role_id)
    .bind(&req.allowed_email_domains)
    .bind(req.auto_bind_email)
    .bind(user.user_id)
    .execute(&mut *tx)
    .await;
    match inserted {
        Ok(_) => {}
        Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("23505") => {
            return Err(AppError::Conflict("提供方名称已存在".into()));
        }
        Err(e) => return Err(AppError::Database(e)),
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
        "system.oidc_provider.create",
        "oidc_provider",
        Some(&id.to_string()),
        Some(serde_json::json!({ "name": row.name })),
    )
    .await;
    Ok(ApiResponse::new(row))
}

/// OpenAPI 片段：OIDC 提供方管理。
#[derive(utoipa::OpenApi)]
#[openapi(
    paths(list_providers, create_provider),
    components(schemas(OidcProviderAdminVo, SaveOidcProviderRequest)),
    tags((name = "system", description = "系统管理"))
)]
pub struct OidcAdminApi;
