//! OIDC 公开流程接口（S8）：提供方列表、登录 URL、回调。
//!
//! 回调成功后 302 到站内路径并签发会话 Cookie；失败统一跳回登录页错误标记，
//! 不向浏览器泄漏 IdP 细节。

use axum::extract::{Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use serde::{Deserialize, Serialize};

use crate::auth_mfa::VerifiedIdentity;
use crate::client_ip::ClientMeta;
use crate::error::AppError;
use crate::response::ApiResponse;
use crate::state::AppState;

/// OIDC 公开路由（挂在根路径下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/auth/oidc/providers", get(list_providers))
        .route("/api/auth/oidc/login-url", get(login_url))
        .route("/api/auth/oidc/callback", get(callback))
}

/// 提供方概要（登录页按钮）。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OidcProviderVo {
    /// 提供方 id。
    pub id: uuid::Uuid,
    /// 显示名。
    pub name: String,
}

/// 提供方列表查询。
#[derive(Debug, Deserialize)]
pub struct TenantQuery {
    /// 租户编码。
    pub tenant: Option<String>,
}

/// 登录 URL 查询。
#[derive(Debug, Deserialize)]
pub struct LoginUrlQuery {
    /// 租户编码。
    pub tenant: Option<String>,
    /// 提供方 id（可选，缺省用第一个启用）。
    pub provider: Option<uuid::Uuid>,
    /// 登录后站内路径（可选）。
    pub redirect_after: Option<String>,
}

/// 登录 URL 响应。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoginUrlResponse {
    /// 授权 URL（前端整页跳转）。
    pub authorization_url: String,
}

/// 回调查询。
#[derive(Debug, Deserialize)]
pub struct CallbackQuery {
    /// 授权码。
    pub code: Option<String>,
    /// state。
    pub state: Option<String>,
    /// IdP 错误。
    pub error: Option<String>,
}

fn redirect_uri(state: &AppState, req: &axum::extract::Request) -> String {
    // 协议：可信代理时取 x-forwarded-proto，否则用请求 URI 的 scheme（本地 http）。
    let proto = if state.trusted_proxies.is_empty() {
        None
    } else {
        req.headers()
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    let scheme = proto.unwrap_or_else(|| req.uri().scheme_str().unwrap_or("http").to_string());
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("localhost:8080");
    format!("{scheme}://{host}/api/auth/oidc/callback")
}

fn safe_redirect_after(raw: Option<&str>) -> Option<String> {
    raw.filter(|p| p.starts_with('/') && !p.starts_with("//"))
        .map(str::to_string)
}

/// 已启用提供方列表（按租户编码）。
#[utoipa::path(
    get,
    path = "/api/auth/oidc/providers",
    tag = "auth",
    params(("tenant" = Option<String>, Query, description = "租户编码")),
    responses((status = 200, description = "提供方列表", body = ApiResponse<Vec<OidcProviderVo>>))
)]
async fn list_providers(
    State(state): State<AppState>,
    Query(q): Query<TenantQuery>,
) -> Result<ApiResponse<Vec<OidcProviderVo>>, AppError> {
    let tenant_id = crate::auth_identity::resolve_tenant(&state, q.tenant.as_deref()).await?;
    let rows = crate::oidc::list_enabled_providers(&state.db, tenant_id).await?;
    Ok(ApiResponse::new(
        rows.into_iter()
            .map(|(id, name)| OidcProviderVo { id, name })
            .collect(),
    ))
}

/// 生成授权登录 URL。
#[utoipa::path(
    get,
    path = "/api/auth/oidc/login-url",
    tag = "auth",
    params(
        ("tenant" = Option<String>, Query, description = "租户编码"),
        ("provider" = Option<uuid::Uuid>, Query, description = "提供方 id"),
        ("redirectAfter" = Option<String>, Query, description = "登录后站内路径")
    ),
    responses((status = 200, description = "授权 URL", body = ApiResponse<LoginUrlResponse>))
)]
async fn login_url(
    State(state): State<AppState>,
    Query(q): Query<LoginUrlQuery>,
    req: axum::extract::Request,
) -> Result<ApiResponse<LoginUrlResponse>, AppError> {
    let tenant_id = crate::auth_identity::resolve_tenant(&state, q.tenant.as_deref()).await?;
    let url = crate::oidc::begin_login(
        &state,
        tenant_id,
        q.provider,
        &redirect_uri(&state, &req),
        safe_redirect_after(q.redirect_after.as_deref()).as_deref(),
    )
    .await?;
    Ok(ApiResponse::new(LoginUrlResponse {
        authorization_url: url,
    }))
}

fn login_error_redirect() -> Response {
    let mut resp = StatusCode::SEE_OTHER.into_response();
    resp.headers_mut().insert(
        header::LOCATION,
        HeaderValue::from_static("/login?oidcError=1"),
    );
    resp
}

/// OIDC 回调：换令牌 → 验签 → 绑定/JIT → 发会话 → 302 站内。
#[utoipa::path(
    get,
    path = "/api/auth/oidc/callback",
    tag = "auth",
    params(
        ("code" = Option<String>, Query, description = "授权码"),
        ("state" = Option<String>, Query, description = "state"),
        ("error" = Option<String>, Query, description = "IdP 错误")
    ),
    responses((status = 302, description = "跳转站内（成功签发 Cookie / 失败回登录页）"))
)]
async fn callback(
    State(state): State<AppState>,
    client: ClientMeta,
    Query(q): Query<CallbackQuery>,
) -> Response {
    let fail = || login_error_redirect();
    let (Some(code), Some(state_token)) = (q.code.as_deref(), q.state.as_deref()) else {
        return fail();
    };
    if q.error.is_some() {
        return fail();
    }
    let tx_row = match crate::oidc::consume_transaction(&state.db, state_token).await {
        Ok(Some(t)) => t,
        _ => return fail(),
    };
    let provider =
        match crate::oidc::load_provider(&state.db, tx_row.tenant_id, Some(tx_row.provider_id))
            .await
        {
            Ok(p) => p,
            Err(_) => return fail(),
        };
    let discovery = match crate::oidc::discover(&provider.issuer).await {
        Ok(d) => d,
        Err(_) => return fail(),
    };
    let secret = match crate::oidc::client_secret(&state.crypto, &provider) {
        Ok(s) => s,
        Err(_) => return fail(),
    };
    let verifier = match crate::oidc::code_verifier(&state.crypto, &tx_row) {
        Ok(v) => v,
        Err(_) => return fail(),
    };
    let id_token = match crate::oidc::exchange_code(
        &provider,
        &secret,
        &discovery,
        code,
        &tx_row.redirect_uri,
        &verifier,
    )
    .await
    {
        Ok(t) => t,
        Err(_) => return fail(),
    };
    let claims = match crate::oidc::verify_id_token(
        &discovery,
        &provider.client_id,
        &id_token,
        &tx_row.nonce,
    )
    .await
    {
        Ok(c) => c,
        Err(_) => return fail(),
    };
    let identity: VerifiedIdentity =
        match crate::oidc::resolve_or_provision(&state, &provider, &claims).await {
            Ok(i) => i,
            Err(_) => return fail(),
        };
    let (user, token, _expires) = match crate::auth_mfa::issue_session(
        &state,
        &identity,
        client.ip.clone(),
        client.user_agent.clone(),
    )
    .await
    {
        Ok(v) => v,
        Err(_) => return fail(),
    };
    crate::audit::record_with_meta(
        &state.db,
        identity.tenant_id,
        Some(identity.user_id),
        "auth.login.success",
        "sys_user",
        Some(&identity.user_id.to_string()),
        client.ip.as_deref(),
        client.user_agent.as_deref(),
        Some(serde_json::json!({ "via": "oidc", "provider": provider.name })),
    )
    .await;
    let _ = user;
    let target = tx_row
        .redirect_after
        .clone()
        .unwrap_or_else(|| "/".to_string());
    let mut resp = StatusCode::SEE_OTHER.into_response();
    resp.headers_mut().insert(
        header::LOCATION,
        HeaderValue::from_str(&target).unwrap_or_else(|_| HeaderValue::from_static("/")),
    );
    resp.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&crate::auth_session_api::build_session_cookie(
            &token,
            state.config.auth.session_ttl_secs,
        ))
        .unwrap_or_else(|_| HeaderValue::from_static("")),
    );
    resp
}

/// OpenAPI 片段：OIDC 公开流程。
#[derive(utoipa::OpenApi)]
#[openapi(
    paths(list_providers, login_url, callback),
    components(schemas(OidcProviderVo, LoginUrlResponse)),
    tags((name = "auth", description = "认证与会话"))
)]
pub struct OidcApi;
