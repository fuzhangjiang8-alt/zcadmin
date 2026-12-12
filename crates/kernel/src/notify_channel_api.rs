//! 通知渠道配置接口（从 `notify_api` 拆出，控制单文件 ≤ 300 行）。

use axum::extract::State;
use axum::routing::get;
use axum::Router;
use serde::{Deserialize, Serialize};

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::perms;
use crate::response::ApiResponse;
use crate::state::AppState;
use crate::system::require_perm;

/// 渠道配置路由（挂在 `/api/system` 下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new().route("/notify-channels", get(list_channels).put(save_channel))
}

/// 渠道配置视图（不回明文密钥）。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NotifyChannelVo {
    /// 渠道。
    pub channel: String,
    /// 是否启用。
    pub enabled: bool,
    /// 网关地址（配置中 url）。
    pub url: Option<String>,
    /// 是否已配置密钥。
    pub has_secret: bool,
}

/// 渠道列表（解密后只回 url/hasSecret）。
#[utoipa::path(
    get,
    path = "/api/system/notify-channels",
    tag = "system",
    responses((status = 200, description = "渠道列表", body = ApiResponse<Vec<NotifyChannelVo>>))
)]
async fn list_channels(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<ApiResponse<Vec<NotifyChannelVo>>, AppError> {
    require_perm(&user, perms::AUDIT_ALERT)?;
    let channels = crate::notify::load_channels(&state.db, &state.crypto, user.tenant_id).await?;
    Ok(ApiResponse::new(
        channels
            .into_iter()
            .map(|c| NotifyChannelVo {
                channel: c.channel,
                enabled: c.enabled,
                url: Some(c.url),
                has_secret: c.secret.is_some(),
            })
            .collect(),
    ))
}

/// 保存渠道请求。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SaveChannelRequest {
    /// 渠道：webhook / email / sms。
    pub channel: String,
    /// 是否启用。
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 配置 JSON：{url, secret?, kinds?[]}。
    pub config: serde_json::Value,
}

fn default_true() -> bool {
    true
}

/// 保存渠道配置（upsert；config 加密存库）。
#[utoipa::path(
    put,
    path = "/api/system/notify-channels",
    tag = "system",
    request_body = SaveChannelRequest,
    responses((status = 200, description = "已保存", body = ApiResponse<NotifyChannelVo>))
)]
async fn save_channel(
    State(state): State<AppState>,
    user: CurrentUser,
    axum::Json(req): axum::Json<SaveChannelRequest>,
) -> Result<ApiResponse<NotifyChannelVo>, AppError> {
    require_perm(&user, perms::AUDIT_ALERT)?;
    if !matches!(req.channel.as_str(), "webhook" | "email" | "sms") {
        return Err(AppError::Validation(
            "渠道只支持 webhook / email / sms".into(),
        ));
    }
    crate::notify::save_channel(
        &state.db,
        &state.crypto,
        user.tenant_id,
        user.user_id,
        &req.channel,
        req.enabled,
        &req.config,
    )
    .await?;
    crate::audit::record_user(
        &state.db,
        &user,
        "system.notify_channel.save",
        "notify_channel",
        None,
        Some(serde_json::json!({ "channel": req.channel, "enabled": req.enabled })),
    )
    .await;
    Ok(ApiResponse::new(NotifyChannelVo {
        channel: req.channel,
        enabled: req.enabled,
        url: req.config["url"].as_str().map(str::to_string),
        has_secret: req.config["secret"].as_str().is_some_and(|s| !s.is_empty()),
    }))
}

/// OpenAPI 片段：通知渠道。
#[derive(utoipa::OpenApi)]
#[openapi(
    paths(list_channels, save_channel),
    components(schemas(NotifyChannelVo, SaveChannelRequest)),
    tags((name = "system", description = "系统管理"))
)]
pub struct NotifyChannelApi;
