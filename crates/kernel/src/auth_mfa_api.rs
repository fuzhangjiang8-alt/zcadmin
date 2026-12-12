//! MFA HTTP 接口（S7）：状态、enrollment、第二段登录、关闭与恢复码重生。
//!
//! 入口分两类：已登录会话走 Cookie/PAT 的 `CurrentUser`；策略强制但未 enrollment 的用户
//! 只有登录挑战令牌，因此另有 `*-setup` 变体，只接受 `kind=setup` 的挑战。
//! 验证码错误统一 401，挑战 5 分钟过期、最多 5 次（见 `auth_mfa`）。

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;

use crate::auth::CurrentUser;
use crate::auth_mfa::{Challenge, MfaState};
use crate::auth_mfa_types::{
    EnrollConfirmRequest, EnrollConfirmResponse, EnrollConfirmSetupRequest, EnrollStartResponse,
    MfaStatusResponse, SetupChallengeRequest,
};
use crate::error::AppError;
use crate::response::ApiResponse;
use crate::state::AppState;
use crate::tenant::TenantTx;

/// MFA 路由（挂在根路径下）。
pub(crate) fn router() -> Router<AppState> {
    let heavy = axum::middleware::from_fn(crate::ratelimit::heavy);
    Router::new()
        .route("/api/auth/mfa/status", get(status))
        .route(
            "/api/auth/mfa/enroll/start",
            post(start_enroll).layer(heavy.clone()),
        )
        .route(
            "/api/auth/mfa/enroll/start-setup",
            post(start_enroll_setup).layer(heavy.clone()),
        )
        .route(
            "/api/auth/mfa/enroll/confirm",
            post(confirm_enroll).layer(heavy.clone()),
        )
        .route(
            "/api/auth/mfa/enroll/confirm-setup",
            post(confirm_enroll_setup).layer(heavy.clone()),
        )
        .route("/api/auth/mfa/disable", post(disable).layer(heavy.clone()))
        .route(
            "/api/auth/mfa/recovery/regenerate",
            post(regenerate_recovery).layer(heavy),
        )
}

async fn load_status(
    state: &AppState,
    tenant_id: uuid::Uuid,
    user_id: uuid::Uuid,
    is_super: bool,
) -> Result<(MfaState, i64), AppError> {
    let mut tx = TenantTx::begin_tenant(&state.db, tenant_id).await?;
    let mfa = crate::auth_mfa::load_state(&mut tx, tenant_id, user_id, is_super).await?;
    let remaining = crate::auth_mfa::remaining_recovery_codes(&mut tx, tenant_id, user_id).await?;
    tx.commit().await?;
    Ok((mfa, remaining))
}

fn status_response(mfa: &MfaState, remaining: i64) -> MfaStatusResponse {
    MfaStatusResponse {
        enabled: mfa.enabled,
        setup_pending: !mfa.enabled && mfa.secret_enc.as_deref().is_some_and(|s| !s.is_empty()),
        enrolled_at: mfa.enabled_at,
        required: mfa.required,
        recovery_codes_remaining: remaining,
    }
}

/// 当前用户 MFA 状态。
#[utoipa::path(get, path = "/api/auth/mfa/status", tag = "auth",
    responses((status = 200, description = "MFA 状态", body = ApiResponse<MfaStatusResponse>)))]
async fn status(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<ApiResponse<MfaStatusResponse>, AppError> {
    let (mfa, remaining) =
        load_status(&state, user.tenant_id, user.user_id, user.is_super_admin()).await?;
    Ok(ApiResponse::new(status_response(&mfa, remaining)))
}

async fn start_for(
    state: &AppState,
    tenant_id: uuid::Uuid,
    user_id: uuid::Uuid,
    username: &str,
) -> Result<EnrollStartResponse, AppError> {
    let started =
        crate::auth_mfa::start_enrollment(&state.db, &state.crypto, tenant_id, user_id, username)
            .await?;
    Ok(EnrollStartResponse {
        secret: started.secret_b32,
        otpauth_url: started.otpauth_url,
    })
}

/// 开始 enrollment（已登录会话）。
#[utoipa::path(post, path = "/api/auth/mfa/enroll/start", tag = "auth",
    responses((status = 200, description = "开始设置", body = ApiResponse<EnrollStartResponse>), (status = 422, description = "已启用")))]
async fn start_enroll(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<ApiResponse<EnrollStartResponse>, AppError> {
    let resp = start_for(&state, user.tenant_id, user.user_id, &user.username).await?;
    crate::audit::record_user(
        &state.db,
        &user,
        "auth.mfa.enroll_start",
        "user",
        Some(&user.user_id.to_string()),
        None,
    )
    .await;
    Ok(ApiResponse::new(resp))
}

async fn lookup_setup_challenge(state: &AppState, token: &str) -> Result<Challenge, AppError> {
    let Some((_, ch)) = crate::auth_mfa::lookup_challenge(&state.db, token).await? else {
        return Err(AppError::Unauthorized);
    };
    if ch.kind != "setup" || ch.expires_at <= Utc::now() {
        return Err(AppError::Unauthorized);
    }
    Ok(ch)
}

async fn username_of(
    state: &AppState,
    tenant_id: uuid::Uuid,
    user_id: uuid::Uuid,
) -> Result<String, AppError> {
    let mut tx = TenantTx::begin_tenant(&state.db, tenant_id).await?;
    let name: Option<String> =
        sqlx::query_scalar("SELECT username FROM sys.sys_user WHERE id = $1 AND tenant_id = $2")
            .bind(user_id)
            .bind(tenant_id)
            .fetch_optional(&mut *tx)
            .await?;
    tx.commit().await?;
    name.ok_or(AppError::Unauthorized)
}

/// 开始 enrollment（策略强制、尚无会话时凭 setup 挑战）。
#[utoipa::path(post, path = "/api/auth/mfa/enroll/start-setup", tag = "auth", request_body = SetupChallengeRequest,
    responses((status = 200, description = "开始设置", body = ApiResponse<EnrollStartResponse>), (status = 401, description = "挑战无效或已过期")))]
async fn start_enroll_setup(
    State(state): State<AppState>,
    Json(req): Json<SetupChallengeRequest>,
) -> Result<ApiResponse<EnrollStartResponse>, AppError> {
    let ch = lookup_setup_challenge(&state, &req.challenge_token).await?;
    let username = username_of(&state, ch.tenant_id, ch.user_id).await?;
    Ok(ApiResponse::new(
        start_for(&state, ch.tenant_id, ch.user_id, &username).await?,
    ))
}

/// 确认 enrollment（已登录会话），成功返回恢复码。
#[utoipa::path(post, path = "/api/auth/mfa/enroll/confirm", tag = "auth", request_body = EnrollConfirmRequest,
    responses((status = 200, description = "已启用", body = ApiResponse<EnrollConfirmResponse>), (status = 422, description = "验证码错误")))]
async fn confirm_enroll(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(req): Json<EnrollConfirmRequest>,
) -> Result<ApiResponse<EnrollConfirmResponse>, AppError> {
    let codes = crate::auth_mfa::confirm_enrollment(
        &state.db,
        &state.crypto,
        user.tenant_id,
        user.user_id,
        &req.code,
    )
    .await?;
    crate::audit::record_user(
        &state.db,
        &user,
        "auth.mfa.enroll_confirm",
        "user",
        Some(&user.user_id.to_string()),
        None,
    )
    .await;
    Ok(ApiResponse::new(EnrollConfirmResponse {
        recovery_codes: codes,
    }))
}

/// 确认 enrollment（setup 挑战），成功后消费挑战；用户随后重新走密码+MFA 登录。
#[utoipa::path(post, path = "/api/auth/mfa/enroll/confirm-setup", tag = "auth", request_body = EnrollConfirmSetupRequest,
    responses((status = 200, description = "已启用", body = ApiResponse<EnrollConfirmResponse>), (status = 401, description = "挑战无效"), (status = 422, description = "验证码错误")))]
async fn confirm_enroll_setup(
    State(state): State<AppState>,
    Json(req): Json<EnrollConfirmSetupRequest>,
) -> Result<ApiResponse<EnrollConfirmResponse>, AppError> {
    let ch = lookup_setup_challenge(&state, &req.challenge_token).await?;
    let codes = crate::auth_mfa::confirm_enrollment(
        &state.db,
        &state.crypto,
        ch.tenant_id,
        ch.user_id,
        &req.code,
    )
    .await?;
    crate::auth_mfa::consume_challenge(&state.db, &req.challenge_token).await?;
    crate::audit::record_with_meta(
        &state.db,
        ch.tenant_id,
        Some(ch.user_id),
        "auth.mfa.enroll_confirm",
        "user",
        Some(&ch.user_id.to_string()),
        None,
        None,
        None,
    )
    .await;
    Ok(ApiResponse::new(EnrollConfirmResponse {
        recovery_codes: codes,
    }))
}

/// 关闭 MFA（须 15 分钟内 fresh auth）。
#[utoipa::path(post, path = "/api/auth/mfa/disable", tag = "auth",
    responses((status = 200, description = "已关闭"), (status = 403, description = "需要二次验证")))]
async fn disable(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<ApiResponse<()>, AppError> {
    if user.session_id.is_none() {
        return Err(AppError::Forbidden);
    }
    user.require_fresh_auth(900)?;
    crate::auth_mfa::disable_mfa(&state.db, user.tenant_id, user.user_id).await?;
    crate::audit::record_user(
        &state.db,
        &user,
        "auth.mfa.disable",
        "user",
        Some(&user.user_id.to_string()),
        None,
    )
    .await;
    Ok(ApiResponse::new(()))
}

/// 重生恢复码（旧码立即失效；须 15 分钟内 fresh auth）。
#[utoipa::path(post, path = "/api/auth/mfa/recovery/regenerate", tag = "auth",
    responses((status = 200, description = "新恢复码", body = ApiResponse<EnrollConfirmResponse>), (status = 403, description = "需要二次验证")))]
async fn regenerate_recovery(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<ApiResponse<EnrollConfirmResponse>, AppError> {
    if user.session_id.is_none() {
        return Err(AppError::Forbidden);
    }
    user.require_fresh_auth(900)?;
    let codes =
        crate::auth_mfa::regenerate_recovery_codes(&state.db, user.tenant_id, user.user_id).await?;
    crate::audit::record_user(
        &state.db,
        &user,
        "auth.mfa.recovery_regenerate",
        "user",
        Some(&user.user_id.to_string()),
        None,
    )
    .await;
    Ok(ApiResponse::new(EnrollConfirmResponse {
        recovery_codes: codes,
    }))
}

/// OpenAPI 片段：MFA 接口。
#[derive(utoipa::OpenApi)]
#[openapi(
    paths(status, start_enroll, start_enroll_setup, confirm_enroll, confirm_enroll_setup, disable, regenerate_recovery),
    components(schemas(
        MfaStatusResponse, EnrollStartResponse, EnrollConfirmRequest, EnrollConfirmResponse,
        SetupChallengeRequest, EnrollConfirmSetupRequest
    )),
    tags((name = "auth", description = "认证与会话"))
)]
pub struct MfaApi;
