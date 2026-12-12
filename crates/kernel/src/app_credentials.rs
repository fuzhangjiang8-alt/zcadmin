//! 应用凭据管理接口（F4）：创建（密钥只返回一次）、列表、轮换、停用。
//!
//! 权限：`system:audit:alert`（与 Webhook 配置同一管理域）。
//! 密钥：Bearer 段为 256 位随机串；hash 存摘要，原文以信封加密存 secret_enc 供 HMAC 校验。

use axum::extract::State;
use axum::routing::get;
use axum::Router;
use chrono::{DateTime, Duration, Utc};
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

/// 应用凭据路由（挂在 `/api/system` 下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new().route(
        "/app-credentials",
        get(list_credentials).post(create_credential),
    )
}

/// 应用凭据视图（不含密钥）。
#[derive(Debug, Serialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AppCredentialVo {
    /// id。
    pub id: Uuid,
    /// 应用_id（租户内唯一）。
    pub app_id: String,
    /// 名称。
    pub name: String,
    /// 绑定服务账号。
    pub user_id: Uuid,
    /// 允许的权限子集（空 = 账号全部权限）。
    pub scopes: Vec<String>,
    /// 是否启用。
    pub enabled: bool,
    /// 过期时间。
    pub expires_at: Option<DateTime<Utc>>,
    /// 最近使用。
    pub last_used_at: Option<DateTime<Utc>>,
    /// 创建时间。
    pub created_at: DateTime<Utc>,
}

/// 创建响应（token 只返回这一次）。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreatedCredentialVo {
    /// 凭据视图。
    #[serde(flatten)]
    pub credential: AppCredentialVo,
    /// 完整令牌 `zcapp.{tenant}.{app_id}.{secret}`（只显示一次）。
    pub token: String,
}

/// 创建请求。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateCredentialRequest {
    /// 应用_id（字母数字与 _-，3~32）。
    pub app_id: String,
    /// 名称。
    pub name: String,
    /// 绑定服务账号用户 id。
    pub user_id: Uuid,
    /// 允许权限子集（为空表示账号全部权限）。
    #[serde(default)]
    pub scopes: Vec<String>,
    /// 有效期天数（可选，1~3650）。
    pub expires_in_days: Option<i64>,
}

fn secret_aad(tenant_id: Uuid, user_id: Uuid) -> String {
    crate::secret_field::aad(tenant_id, "sys_app_credential.secret", user_id)
}

fn validate_app_id(app_id: &str) -> Result<String, AppError> {
    let app_id = app_id.trim().to_ascii_lowercase();
    if app_id.len() < 3
        || app_id.len() > 32
        || !app_id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-'))
    {
        return Err(AppError::Validation(
            "appId 须为 3~32 位小写字母/数字/_/-".into(),
        ));
    }
    Ok(app_id)
}

pub(crate) async fn issue_token(
    state: &AppState,
    tenant_id: Uuid,
    credential_id: Uuid,
    user_id: Uuid,
    app_id: &str,
) -> Result<String, AppError> {
    let secret = crate::crypto::random_token(32);
    let token = format!("zcapp.{tenant_id}.{app_id}.{secret}");
    let sealed =
        crate::secret_field::seal_value(&state.crypto, &secret, &secret_aad(tenant_id, user_id))
            .map_err(|e| AppError::Internal(e.into()))?;
    let mut tx = TenantTx::begin_tenant(&state.db, tenant_id).await?;
    sqlx::query("UPDATE sys.sys_app_credential SET secret_hash = $1, secret_enc = $2 WHERE tenant_id = $3 AND id = $4")
        .bind(crate::auth_pat::hash_api_token(&token))
        .bind(sealed)
        .bind(tenant_id)
        .bind(credential_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(token)
}

/// 列表。
#[utoipa::path(
    get,
    path = "/api/system/app-credentials",
    tag = "system",
    responses((status = 200, description = "应用凭据列表", body = ApiResponse<Vec<AppCredentialVo>>))
)]
async fn list_credentials(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
) -> Result<ApiResponse<Vec<AppCredentialVo>>, AppError> {
    require_perm(&user, perms::AUDIT_ALERT)?;
    let rows: Vec<AppCredentialVo> = sqlx::query_as(
        "SELECT id, app_id, name, user_id, scopes, enabled, expires_at, last_used_at, created_at \
         FROM sys.sys_app_credential WHERE tenant_id = $1 AND deleted_at IS NULL ORDER BY created_at DESC",
    )
    .bind(user.tenant_id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(ApiResponse::new(rows))
}

/// 创建凭据（返回完整令牌一次）。
#[utoipa::path(
    post,
    path = "/api/system/app-credentials",
    tag = "system",
    request_body = CreateCredentialRequest,
    responses(
        (status = 200, description = "已创建", body = ApiResponse<CreatedCredentialVo>),
        (status = 404, description = "绑定用户不存在"),
        (status = 409, description = "appId 已存在"),
        (status = 422, description = "参数无效")
    )
)]
async fn create_credential(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    axum::Json(req): axum::Json<CreateCredentialRequest>,
) -> Result<ApiResponse<CreatedCredentialVo>, AppError> {
    require_perm(&user, perms::AUDIT_ALERT)?;
    let app_id = validate_app_id(&req.app_id)?;
    if req.name.trim().is_empty() || req.name.chars().count() > 128 {
        return Err(AppError::Validation("名称长度需为 1~128".into()));
    }
    if req
        .scopes
        .iter()
        .any(|s| s.trim().is_empty() || s.chars().count() > 128)
    {
        return Err(AppError::Validation("scopes 含非法项".into()));
    }
    let expires = match req.expires_in_days {
        Some(days) if !(1..=3650).contains(&days) => {
            return Err(AppError::Validation("expiresInDays 需为 1~3650".into()));
        }
        Some(days) => Some(Utc::now() + Duration::days(days)),
        None => None,
    };
    let user_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sys.sys_user WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL)",
    )
    .bind(req.user_id)
    .bind(user.tenant_id)
    .fetch_one(&mut *tx)
    .await?;
    if !user_exists {
        return Err(AppError::NotFound);
    }
    let id = Uuid::now_v7();
    let inserted = sqlx::query(
        "INSERT INTO sys.sys_app_credential \
         (id, tenant_id, app_id, name, user_id, secret_hash, secret_enc, scopes, expires_at, created_by) \
         VALUES ($1, $2, $3, $4, $5, '', '', $6, $7, $8)",
    )
    .bind(id)
    .bind(user.tenant_id)
    .bind(&app_id)
    .bind(req.name.trim())
    .bind(req.user_id)
    .bind(&req.scopes)
    .bind(expires)
    .bind(user.user_id)
    .execute(&mut *tx)
    .await;
    match inserted {
        Ok(_) => {}
        Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("23505") => {
            return Err(AppError::Conflict("appId 已存在".into()));
        }
        Err(e) => return Err(AppError::Database(e)),
    }
    tx.commit().await?;
    let token = issue_token(&state, user.tenant_id, id, req.user_id, &app_id).await?;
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
        "system.app_credential.create",
        "app_credential",
        Some(&id.to_string()),
        Some(serde_json::json!({ "appId": app_id })),
    )
    .await;
    Ok(ApiResponse::new(CreatedCredentialVo { credential, token }))
}

/// OpenAPI 片段：应用凭据。
#[derive(utoipa::OpenApi)]
#[openapi(
    paths(list_credentials, create_credential),
    components(schemas(AppCredentialVo, CreatedCredentialVo, CreateCredentialRequest)),
    tags((name = "system", description = "系统管理"))
)]
pub struct AppCredentialApi;
