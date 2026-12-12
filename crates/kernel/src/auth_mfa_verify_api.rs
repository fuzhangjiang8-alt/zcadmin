//! MFA 第二段登录接口（从 `auth_mfa_api` 拆出，控制单文件 ≤ 300 行）。

use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use chrono::Utc;

use crate::auth_mfa_types::MfaVerifyRequest;
use crate::client_ip::ClientMeta;
use crate::error::AppError;
use crate::response::ApiResponse;
use crate::state::AppState;

/// 第二段登录路由（挂在根路径下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new().route(
        "/api/auth/mfa/verify",
        post(verify_login).layer(axum::middleware::from_fn(crate::ratelimit::heavy)),
    )
}

/// 第二段登录：校验 TOTP/恢复码后签发正式会话 Cookie。
#[utoipa::path(post, path = "/api/auth/mfa/verify", tag = "auth", request_body = MfaVerifyRequest,
    responses((status = 200, description = "登录成功", body = ApiResponse<crate::auth_login::LoginResponse>), (status = 401, description = "验证码错误或挑战过期")))]
async fn verify_login(
    State(state): State<AppState>,
    client: ClientMeta,
    Json(req): Json<MfaVerifyRequest>,
) -> Result<Response, AppError> {
    let Some((_, ch)) = crate::auth_mfa::lookup_challenge(&state.db, &req.challenge_token).await?
    else {
        return Err(AppError::Unauthorized);
    };
    if ch.kind != "verify"
        || ch.expires_at <= Utc::now()
        || ch.attempts >= crate::auth_mfa::CHALLENGE_MAX_ATTEMPTS
    {
        crate::auth_mfa::consume_challenge(&state.db, &req.challenge_token).await?;
        return Err(AppError::Unauthorized);
    }
    let identity =
        crate::auth_mfa::verify_second_factor(&state.db, &state.crypto, &ch, &req.code).await?;
    let Some(identity) = identity else {
        crate::auth_mfa::bump_attempts(&state.db, &req.challenge_token, ch.attempts).await?;
        return Err(AppError::Unauthorized);
    };
    crate::auth_mfa::consume_challenge(&state.db, &req.challenge_token).await?;
    let (user, token, expires) = crate::auth_mfa::issue_session(
        &state,
        &identity,
        client.ip.clone(),
        client.user_agent.clone(),
    )
    .await?;
    crate::audit::record_with_meta(
        &state.db,
        identity.tenant_id,
        Some(identity.user_id),
        "auth.mfa.verify",
        "sys_user",
        Some(&identity.user_id.to_string()),
        client.ip.as_deref(),
        client.user_agent.as_deref(),
        Some(serde_json::json!({"via": "mfa"})),
    )
    .await;
    crate::audit::record_with_meta(
        &state.db,
        identity.tenant_id,
        Some(identity.user_id),
        "auth.login.success",
        "sys_user",
        Some(&identity.user_id.to_string()),
        client.ip.as_deref(),
        client.user_agent.as_deref(),
        Some(serde_json::json!({"ip": client.ip, "userAgent": client.user_agent, "via": "mfa"})),
    )
    .await;
    let ttl = state.config.auth.session_ttl_secs;
    let cookie = crate::auth_session_api::build_session_cookie(&token, ttl);
    Ok((
        [(header::SET_COOKIE, cookie)],
        Json(ApiResponse::new(crate::auth_login::LoginResponse {
            user,
            expires_at: expires,
            requires_mfa: false,
            mfa_challenge_token: None,
            mfa_setup_required: false,
        })),
    )
        .into_response())
}

/// OpenAPI 片段：MFA 第二段登录。
#[derive(utoipa::OpenApi)]
#[openapi(
    paths(verify_login),
    components(schemas(MfaVerifyRequest, crate::auth_login::LoginResponse)),
    tags((name = "auth", description = "认证与会话"))
)]
pub struct MfaVerifyApi;
