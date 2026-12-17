//! 应用凭据管理接口（F4 / P0-1）：创建（密钥只返回一次）与列表。
//!
//! # 安全边界
//! - 独立权限：`system:app_credential:manage`；
//! - 创建/轮换要求浏览器会话（拒绝 PAT/AppCredential 套娃签发）与 15 分钟内 fresh-auth；
//! - 强制非空 `scopes`，禁止绑定 `is_super` 账号，且调用者必须自身持有全部被授予的 `scopes`；
//! - 单事务原子落库，消除空密钥中间态。

use axum::extract::State;
use axum::routing::get;
use axum::Router;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::app_credentials_scope::ensure_target_scope_allowed;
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
    /// 凭据主键。
    pub id: Uuid,
    /// 应用标识（租户内唯一）。
    pub app_id: String,
    /// 显示名称。
    pub name: String,
    /// 绑定服务账号用户 ID。
    pub user_id: Uuid,
    /// 允许的权限子集（非空）。
    pub scopes: Vec<String>,
    /// 是否启用。
    pub enabled: bool,
    /// 过期时间。
    pub expires_at: Option<DateTime<Utc>>,
    /// 最近使用时间（60 秒节流更新）。
    pub last_used_at: Option<DateTime<Utc>>,
    /// 创建时间。
    pub created_at: DateTime<Utc>,
}

/// 创建或轮换响应（完整令牌只返回这一次）。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreatedCredentialVo {
    /// 凭据元数据视图。
    #[serde(flatten)]
    pub credential: AppCredentialVo,
    /// 完整令牌 `zcapp.{tenant}.{app_id}.{secret}`（只显示一次）。
    pub token: String,
}

/// 创建应用凭据请求。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateCredentialRequest {
    /// 应用标识（小写字母/数字/_/-，3~32 位）。
    pub app_id: String,
    /// 名称（1~128 字符）。
    pub name: String,
    /// 绑定服务账号用户 ID（不得为超级管理员）。
    pub user_id: Uuid,
    /// 允许权限子集（必填非空，且调用者自身须持有对应权限）。
    pub scopes: Vec<String>,
    /// 有效期天数（可选，1~3650）。
    pub expires_in_days: Option<i64>,
}

pub(crate) fn secret_aad(tenant_id: Uuid, user_id: Uuid) -> String {
    crate::secret_field::aad(tenant_id, "sys_app_credential.secret", user_id)
}

/// 生成应用令牌明文、SHA-256 摘要与信封密文（纯内存计算，供调用方在同一事务内落库）。
pub(crate) fn prepare_token_material(
    state: &AppState,
    tenant_id: Uuid,
    user_id: Uuid,
    app_id: &str,
) -> Result<(String, String, String), AppError> {
    let secret = crate::crypto::random_token(32);
    let token = format!("zcapp.{tenant_id}.{app_id}.{secret}");
    let hash = crate::auth_pat::hash_api_token(&token);
    let sealed =
        crate::secret_field::seal_value(&state.crypto, &secret, &secret_aad(tenant_id, user_id))
            .map_err(|e| AppError::Internal(e.into()))?;
    Ok((token, hash, sealed))
}

/// 校验签发/轮换调用方会话、新鲜度与目标权限子集，防止横向或纵向提权。
pub(crate) fn ensure_grant_allowed(user: &CurrentUser, scopes: &[String]) -> Result<(), AppError> {
    // 禁止通过 PAT 或已有 AppCredential 套娃签发/轮换新凭据。
    if user.session_id.is_none() {
        return Err(AppError::Forbidden);
    }
    user.require_fresh_auth(900)?;
    if scopes.is_empty() {
        return Err(AppError::Validation(
            "scopes 不能为空，必须显式声明最小权限子集".into(),
        ));
    }
    for scope in scopes {
        let trimmed = scope.trim();
        if trimmed.is_empty() || trimmed.chars().count() > 128 || trimmed == "*" {
            return Err(AppError::Validation(
                "scopes 含非法项（禁止空串或通配 *）".into(),
            ));
        }
        if !user.has_permission(trimmed) {
            return Err(AppError::Forbidden);
        }
    }
    Ok(())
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

/// 应用凭据列表。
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
    require_perm(&user, perms::APP_CREDENTIAL_MANAGE)?;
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

/// 创建应用凭据（单事务原子落库，返回完整令牌一次）。
#[utoipa::path(
    post,
    path = "/api/system/app-credentials",
    tag = "system",
    request_body = CreateCredentialRequest,
    responses(
        (status = 200, description = "已创建", body = ApiResponse<CreatedCredentialVo>),
        (status = 403, description = "无权限、需二次验证或越权授予"),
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
    require_perm(&user, perms::APP_CREDENTIAL_MANAGE)?;
    let scopes: Vec<String> = req
        .scopes
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    ensure_grant_allowed(&user, &scopes)?;

    let app_id = validate_app_id(&req.app_id)?;
    if req.name.trim().is_empty() || req.name.chars().count() > 128 {
        return Err(AppError::Validation("名称长度需为 1~128".into()));
    }
    let expires = match req.expires_in_days {
        Some(days) if !(1..=3650).contains(&days) => {
            return Err(AppError::Validation("expiresInDays 需为 1~3650".into()));
        }
        Some(days) => Some(Utc::now() + Duration::days(days)),
        None => None,
    };

    let target_super: Option<bool> = sqlx::query_scalar(
        "SELECT is_super FROM sys.sys_user WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL",
    )
    .bind(req.user_id)
    .bind(user.tenant_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(is_super_target) = target_super else {
        return Err(AppError::NotFound);
    };
    if is_super_target {
        return Err(AppError::Validation(
            "应用凭据禁止绑定超级管理员账号，请绑定最小权限专用服务账号".into(),
        ));
    }
    ensure_target_scope_allowed(&mut tx, &user, req.user_id).await?;

    let id = Uuid::now_v7();
    let (token, secret_hash, secret_enc) =
        prepare_token_material(&state, user.tenant_id, req.user_id, &app_id)?;
    let inserted: Result<AppCredentialVo, sqlx::Error> = sqlx::query_as(
        "INSERT INTO sys.sys_app_credential \
         (id, tenant_id, app_id, name, user_id, secret_hash, secret_enc, scopes, expires_at, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
         RETURNING id, app_id, name, user_id, scopes, enabled, expires_at, last_used_at, created_at",
    )
    .bind(id)
    .bind(user.tenant_id)
    .bind(&app_id)
    .bind(req.name.trim())
    .bind(req.user_id)
    .bind(&secret_hash)
    .bind(&secret_enc)
    .bind(&scopes)
    .bind(expires)
    .bind(user.user_id)
    .fetch_one(&mut *tx)
    .await;

    let credential = match inserted {
        Ok(vo) => vo,
        Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("23505") => {
            return Err(AppError::Conflict("appId 已存在".into()));
        }
        Err(e) => return Err(AppError::Database(e)),
    };
    tx.commit().await?;

    crate::audit::record_user(
        &state.db,
        &user,
        "system.app_credential.create",
        "app_credential",
        Some(&id.to_string()),
        Some(serde_json::json!({ "appId": app_id, "scopes": scopes })),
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
