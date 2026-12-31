//! 认证与会话。
//!
//! # 当前实现（M1-a）
//!
//! | 项 | 实现 |
//! |---|---|
//! | 用户来源 | `sys.sys_user`（真实表） |
//! | 密码校验 | Argon2id（[`crate::password`]） |
//! | 会话存储 | PostgreSQL `sys.sys_session` 与本实例短 TTL 缓存 |
//! | 令牌 | 随机 UUID + HttpOnly Cookie |
//! | 权限 | 登录时计算并写入会话，超级管理员为 `["*"]` |
//!
//! # 安全约束
//!
//! - 登录失败不区分「用户不存在 / 密码错误 / 账号被禁用」，统一 401，
//!   避免账号枚举；具体原因只写日志。
//! - 服务端仅持久化令牌摘要，浏览器通过 HttpOnly Cookie 携带令牌，不写入日志。
//! - 生产环境 Cookie 自动加 `Secure`（`cfg!(debug_assertions)` 为假时）。

pub use crate::auth_pat::hash_api_token;
use crate::error::AppError;
pub use crate::session::{Session, SessionStore};

use crate::auth_identity::scope_matches;

use chrono::{DateTime, Utc};

use crate::state::AppState;
use axum::extract::FromRequestParts;
use axum::http::header;
use axum::http::request::Parts;

use axum::Router;
use serde::Serialize;
use uuid::Uuid;

/// 认证相关路由。
pub fn routes() -> Router<AppState> {
    Router::new()
        .merge(crate::auth_login::router())
        .merge(crate::auth_captcha::router())
        .merge(crate::auth_tokens::router())
        .merge(crate::auth_session_api::router())
        .merge(crate::auth_mfa_api::router())
        .merge(crate::auth_mfa_verify_api::router())
        .merge(crate::oidc_api::router())
}

/// 会话 Cookie 的名称。
pub const SESSION_COOKIE: &str = "zcadmin_token";

/// 当前登录用户（axum 提取器）。
///
/// handler 参数里写 `user: CurrentUser` 即可自动完成
/// 「读 Cookie → 查会话 → 401」，无需手写重复代码。
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CurrentUser {
    /// 用户唯一标识。
    pub user_id: Uuid,
    /// 用户所属租户。
    pub tenant_id: Uuid,
    /// 用户所属部门（可空）。
    pub dept_id: Option<Uuid>,
    /// 数据范围：all / dept_and_child / dept / self。
    pub data_scope: String,
    /// 登录名。
    pub username: String,
    /// 权限点集合；`["*"]` 表示超级管理员。
    pub permissions: Vec<String>,
    /// 当前会话 id（PAT 认证为 None）。
    pub session_id: Option<Uuid>,
    /// 是否必须先修改密码。
    pub must_change_password: bool,
    /// 主认证完成时刻（PAT 为令牌创建时间）。
    pub authenticated_at: DateTime<Utc>,
    /// 最近一次敏感操作二次验证时刻（PAT 恒为空）。
    pub stepped_up_at: Option<DateTime<Utc>>,
    /// 当前会话来源 IP（不序列化）。
    #[serde(skip)]
    pub ip: Option<String>,
    /// 当前会话 User-Agent（不序列化）。
    #[serde(skip)]
    pub user_agent: Option<String>,
}

impl CurrentUser {
    /// 是否拥有某个权限点。
    ///
    /// 目前只支持通配 `*`；后续会换成位图（O(1) 且省内存）。
    pub fn has_permission(&self, code: &str) -> bool {
        self.permissions.iter().any(|p| scope_matches(p, code))
    }

    /// 是否平台超级管理员（`is_super` 登录时会展开为通配 `*`）。
    ///
    /// 用途：平台级能力（租户管理、权限点分域）必须只对平台超管开放。
    /// 注意：带 scopes 的访问令牌会被收窄，因此不算平台超管——
    /// 这正是期望行为，避免一个只读令牌能改租户。
    pub fn is_super_admin(&self) -> bool {
        self.permissions.iter().any(|p| p == "*")
    }

    /// 敏感操作是否具备足够新的认证证据。
    ///
    /// 主认证刚完成（如登录后立即操作导出）与二次验证都算；PAT 只有创建时间，
    /// 且高风险接口应另行拒绝 PAT（见 step-up 接口仅限会话）。
    pub fn has_fresh_auth(&self, max_age_secs: i64) -> bool {
        if max_age_secs <= 0 {
            return true;
        }
        let freshest = self
            .stepped_up_at
            .map(|t| t.max(self.authenticated_at))
            .unwrap_or(self.authenticated_at);
        Utc::now().signed_duration_since(freshest).num_seconds() <= max_age_secs
    }

    /// 敏感接口守卫：认证证据过期时要求先调用 step-up。
    pub fn require_fresh_auth(&self, max_age_secs: i64) -> Result<(), AppError> {
        if self.has_fresh_auth(max_age_secs) {
            Ok(())
        } else {
            Err(AppError::StepUpRequired)
        }
    }
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let current = if let Some(token) = extract_bearer(parts) {
            if token.starts_with("zcapp.") {
                crate::auth_pat::resolve_app_credential(state, &token, parts).await?
            } else {
                crate::auth_pat::resolve_api_token(state, &token, parts).await?
            }
        } else {
            let token = extract_token(parts).ok_or(AppError::Unauthorized)?;
            let session = state
                .sessions
                .get(&token)
                .await
                .map_err(AppError::Database)?
                .ok_or(AppError::Unauthorized)?;
            Self {
                user_id: session.user_id,
                tenant_id: session.tenant_id,
                dept_id: session.dept_id,
                data_scope: session.data_scope,
                username: session.username,
                permissions: session.permissions,
                session_id: Some(session.id),
                must_change_password: session.must_change_password,
                authenticated_at: session.authenticated_at,
                stepped_up_at: session.stepped_up_at,
                ip: session.ip.clone(),
                user_agent: session.user_agent.clone(),
            }
        };
        // 嵌套路由下 parts.uri 已被剥掉前缀，必须优先取 OriginalUri 做完整路径白名单。
        let orig_uri = parts
            .extensions
            .get::<axum::extract::OriginalUri>()
            .map(|u| &u.0)
            .unwrap_or(&parts.uri);
        enforce_password_change(current, orig_uri.path())
    }
}

/// 强制改密期间只允许访问改密/登出/当前用户接口。
fn enforce_password_change(user: CurrentUser, path: &str) -> Result<CurrentUser, AppError> {
    const ALLOWED: [&str; 6] = [
        "/api/auth/change-password",
        "/api/auth/me",
        "/api/auth/logout",
        "/api/v1/auth/change-password",
        "/api/v1/auth/me",
        "/api/v1/auth/logout",
    ];
    if user.must_change_password && !ALLOWED.contains(&path) {
        return Err(AppError::Forbidden);
    }
    Ok(user)
}

/// 从请求头里提取 Bearer 令牌。
fn extract_bearer(parts: &Parts) -> Option<String> {
    let value = parts.headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    value
        .strip_prefix("Bearer ")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// 从请求头里提取会话令牌（仅 Cookie）。
pub(crate) fn extract_token(parts: &Parts) -> Option<String> {
    let cookie_header = parts.headers.get(header::COOKIE)?.to_str().ok()?;
    cookie_header.split(';').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k.trim() == SESSION_COOKIE).then(|| v.trim().to_string())
    })
}

/// OpenAPI 片段：认证相关接口。
///
/// 每个模块自带一个片段，最后由 [`crate::openapi::ApiDoc`] 合并。
/// 这样新增模块时不需要改动全局文档定义，符合"插件化"的一致思路。
#[derive(utoipa::OpenApi)]
#[openapi(
    paths(
        crate::auth_login::login,
        crate::auth_captcha::login_options,
        crate::auth_captcha::site_config,
        crate::auth_captcha::captcha,
        crate::auth_session_api::logout,
        crate::auth_session_api::me,
        crate::auth_tokens::list_tokens,
        crate::auth_tokens::create_token,
        crate::auth_tokens::revoke_token,
        crate::auth_session_api::change_password,
        crate::auth_session_api::step_up
    ),
    components(schemas(
        crate::auth_login::LoginRequest,
        crate::auth_login::LoginResponse,
        crate::auth_captcha::CaptchaAnswer,
        crate::auth_captcha::LoginOptionsVo,
        crate::auth_captcha::CaptchaVo,
        CurrentUser,
        crate::auth_tokens::TokenVo,
        crate::auth_tokens::CreateTokenRequest,
        crate::auth_tokens::CreatedTokenVo,
        crate::auth_session_api::ChangePasswordRequest,
        crate::auth_session_api::StepUpRequest,
        crate::auth_session_api::StepUpResponse
    )),
    tags((name = "auth", description = "认证与会话"))
)]
pub struct AuthApi;
