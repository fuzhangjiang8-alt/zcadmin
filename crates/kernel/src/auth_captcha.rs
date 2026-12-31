//! 登录图文验证码：开关查询、签发与一次性校验。
//!
//! # 边界
//!
//! - 生成与渲染在 [`crate::captcha`]；开关来自租户登录策略 `sys_login_policy.captcha_enabled`；
//! - 登录主流程在 `auth_login`，本模块只提供前置门控与两个公开接口。
//!
//! # 关键约束
//!
//! - 验证码一次性消费：校验即删除，同一 `id` 不能反复试错；错误统一返回 422；
//! - 开关关闭时登录流程与既有客户端完全不受影响；
//! - `sys_captcha` 不启用 RLS（登录完成前没有租户上下文，见 `migrations/0025` 说明），
//!   所有读写都带 `tenant_id` 条件并只按主键命中。

use axum::extract::{Query, State};
use axum::routing::get;
use axum::Router;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

use crate::auth_identity::resolve_tenant;
use crate::auth_policy::{load_login_policy, LoginPolicy};
use crate::error::AppError;
use crate::response::ApiResponse;
use crate::state::AppState;
use crate::tenant::TenantTx;

/// 验证码有效期（秒）。
const CAPTCHA_TTL_SECS: i64 = 120;

/// 登录验证码路由（挂在 `/api/auth` 下，按 IP 限流）。
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/login-options", get(login_options))
        .route("/site-config", get(site_config))
        .route("/captcha", get(captcha))
        .layer(axum::middleware::from_fn(crate::ratelimit::captcha))
}

/// 租户编码查询参数。
#[derive(Debug, Deserialize)]
pub(crate) struct TenantQuery {
    /// 租户编码（单租户可留空）。
    pub(crate) tenant: Option<String>,
}

/// 登录验证码提交体（登录请求内嵌）。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CaptchaAnswer {
    /// 验证码标识（由签发接口返回）。
    pub id: String,
    /// 用户输入的验证码内容（忽略大小写与首尾空白）。
    pub code: String,
}

/// 登录前置选项。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoginOptionsVo {
    /// 当前租户是否要求图文验证码。
    pub captcha_enabled: bool,
}

/// 图文验证码。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CaptchaVo {
    /// 验证码标识，登录时放在 `captcha.id` 提交。
    pub id: Uuid,
    /// SVG 图片 data URI，可直接作为 `<img src>`。
    pub image: String,
    /// 过期时间。
    pub expires_at: DateTime<Utc>,
}

/// 查询当前租户是否要求登录验证码（未登录可访问）。
#[utoipa::path(
    get,
    path = "/api/auth/login-options",
    tag = "auth",
    params(("tenant" = Option<String>, Query, description = "租户编码")),
    responses(
        (status = 200, description = "登录选项", body = ApiResponse<LoginOptionsVo>),
        (status = 401, description = "租户不存在或状态不可用"),
        (status = 422, description = "多租户部署未填写租户编码")
    )
)]
async fn login_options(
    State(state): State<AppState>,
    Query(q): Query<TenantQuery>,
) -> Result<ApiResponse<LoginOptionsVo>, AppError> {
    let tenant_id = resolve_tenant(&state, q.tenant.as_deref()).await?;
    let policy = load_policy(&state, tenant_id).await?;
    Ok(ApiResponse::new(LoginOptionsVo {
        captcha_enabled: policy.captcha_enabled,
    }))
}

/// 登录页站点信息（未登录可访问，只返回 `site` 模块且 `is_public` 的参数）。
///
/// 登录页在拿到会话前就需要展示系统名称、副标题、版权与客服联系方式；
/// 这里只放行站点品牌相关键，其余公开参数仍需登录后走 `/api/system/configs/public`。
#[utoipa::path(
    get,
    path = "/api/auth/site-config",
    tag = "auth",
    params(("tenant" = Option<String>, Query, description = "租户编码")),
    responses(
        (status = 200, description = "站点公开配置键值对", body = ApiResponse<HashMap<String, String>>),
        (status = 401, description = "租户不存在或状态不可用"),
        (status = 422, description = "多租户部署未填写租户编码")
    )
)]
async fn site_config(
    State(state): State<AppState>,
    Query(q): Query<TenantQuery>,
) -> Result<ApiResponse<HashMap<String, String>>, AppError> {
    let tenant_id = resolve_tenant(&state, q.tenant.as_deref()).await?;
    let mut tx = TenantTx::begin_tenant(&state.db, tenant_id).await?;
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT key, value FROM sys.sys_config \
         WHERE tenant_id = $1 AND module = 'site' AND is_public = true AND deleted_at IS NULL",
    )
    .bind(tenant_id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(ApiResponse::new(rows.into_iter().collect()))
}

/// 签发一张登录验证码（仅开启验证码的租户可用）。
#[utoipa::path(
    get,
    path = "/api/auth/captcha",
    tag = "auth",
    params(("tenant" = Option<String>, Query, description = "租户编码")),
    responses(
        (status = 200, description = "验证码图片与标识", body = ApiResponse<CaptchaVo>),
        (status = 401, description = "租户不存在或状态不可用"),
        (status = 422, description = "未启用登录验证码或未填写租户编码")
    )
)]
async fn captcha(
    State(state): State<AppState>,
    Query(q): Query<TenantQuery>,
) -> Result<ApiResponse<CaptchaVo>, AppError> {
    let tenant_id = resolve_tenant(&state, q.tenant.as_deref()).await?;
    if !load_policy(&state, tenant_id).await?.captcha_enabled {
        return Err(AppError::Validation("当前租户未启用登录验证码".into()));
    }
    Ok(ApiResponse::new(issue(&state, tenant_id).await?))
}

/// 登录入口的验证码门控：未开启直接放行；开启时校验并消费验证码。
pub(crate) async fn enforce(
    state: &AppState,
    tenant_id: Uuid,
    answer: Option<&CaptchaAnswer>,
) -> Result<(), AppError> {
    if !load_policy(state, tenant_id).await?.captcha_enabled {
        return Ok(());
    }
    verify(state, tenant_id, answer).await
}

/// 在独立短事务内读取租户登录策略。
async fn load_policy(state: &AppState, tenant_id: Uuid) -> Result<LoginPolicy, AppError> {
    let mut tx = TenantTx::begin_tenant(&state.db, tenant_id).await?;
    let policy = load_login_policy(&mut tx, tenant_id).await?;
    tx.commit().await?;
    Ok(policy)
}

/// 生成并持久化验证码；顺手清理已过期记录，避免表无限增长。
async fn issue(state: &AppState, tenant_id: Uuid) -> Result<CaptchaVo, AppError> {
    let code = crate::captcha::generate_code();
    let id = Uuid::now_v7();
    let expires_at = Utc::now() + Duration::seconds(CAPTCHA_TTL_SECS);
    sqlx::query("DELETE FROM sys.sys_captcha WHERE expires_at < now()")
        .execute(&state.db)
        .await?;
    sqlx::query(
        "INSERT INTO sys.sys_captcha (id, tenant_id, code, expires_at) VALUES ($1, $2, $3, $4)",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(&code)
    .bind(expires_at)
    .execute(&state.db)
    .await?;
    Ok(CaptchaVo {
        id,
        image: crate::captcha::render_svg_data_uri(&code),
        expires_at,
    })
}

/// 校验并一次性删除验证码；不匹配、过期或不存在统一返回 422。
async fn verify(
    state: &AppState,
    tenant_id: Uuid,
    answer: Option<&CaptchaAnswer>,
) -> Result<(), AppError> {
    let Some(answer) = answer else {
        return Err(invalid());
    };
    let id = Uuid::parse_str(answer.id.trim()).map_err(|_| invalid())?;
    // 先删除再比对：无论对错都作废本次验证码，防止同一 id 被反复猜测。
    let row: Option<(String, DateTime<Utc>)> = sqlx::query_as(
        "DELETE FROM sys.sys_captcha WHERE id = $1 AND tenant_id = $2 RETURNING code, expires_at",
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_optional(&state.db)
    .await?;
    let Some((expected, expires_at)) = row else {
        return Err(invalid());
    };
    let typed = answer.code.trim().to_ascii_uppercase();
    let matched = expires_at > Utc::now()
        && crate::crypto::constant_time_eq(expected.as_bytes(), typed.as_bytes());
    if matched {
        Ok(())
    } else {
        Err(invalid())
    }
}

/// 统一的验证码错误（不区分缺失、过期、错答，避免泄露校验细节）。
fn invalid() -> AppError {
    AppError::Validation("验证码错误或已过期".into())
}
