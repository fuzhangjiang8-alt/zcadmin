//! 统一通知中心投递（F2）：定向通知 + 多渠道至少一次投递。
//!
//! 渠道：站内（通知本身）、`webhook`（签名 POST）、`email`/`sms`（HTTP 网关 POST）。
//! 渠道配置 JSON 加密存 `sys_notify_channel.config_enc`，接口只回 url 与 hasSecret。
//! 失败指数退避、5 次死信；站内通知在入队后即可在「我的通知」看到（先于渠道结果）。

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::tenant::TenantTx;

fn db_err(error: crate::error::AppError) -> sqlx::Error {
    match error {
        crate::error::AppError::Database(db) => db,
        other => sqlx::Error::Protocol(other.to_string()),
    }
}

/// 最大投递尝试次数。
pub const MAX_ATTEMPTS: i32 = 5;

/// 待投递通知（worker 入参）。
#[derive(Debug, Clone, FromRow)]
pub struct Notification {
    /// id。
    pub id: Uuid,
    /// 收件人。
    pub user_id: Uuid,
    /// 类型。
    pub kind: String,
    /// 标题。
    pub title: String,
    /// 正文。
    pub content: String,
    /// 载荷。
    pub payload: Value,
    /// 已尝试次数。
    pub attempts: i32,
    /// 当前领取租约令牌，完成回写时必须匹配。
    pub lease_token: Option<Uuid>,
}

/// 解密后的渠道配置。
#[derive(Debug, Clone)]
pub struct ChannelConfig {
    /// 渠道：webhook / email / sms。
    pub channel: String,
    /// 是否启用。
    pub enabled: bool,
    /// 网关/回调地址。
    pub url: String,
    /// 签名密钥（webhook）或 Bearer token（email/sms 网关）。
    pub secret: Option<String>,
    /// 订阅的通知 kind（空 = 全部）。
    pub kinds: Vec<String>,
}

fn config_aad(tenant_id: Uuid, channel: &str) -> String {
    crate::secret_field::aad(tenant_id, "sys_notify_channel.config_enc", channel)
}

pub use crate::notify_dispatch::dispatch_pending;

/// 入队一条定向通知（独立事务，失败不影响调用方主流程时由调用方决定 best-effort）。
#[allow(clippy::too_many_arguments)]
pub async fn enqueue(
    pool: &PgPool,
    tenant_id: Uuid,
    recipient: Uuid,
    kind: &str,
    title: &str,
    content: &str,
    payload: Value,
    created_by: Uuid,
) -> Result<Uuid, sqlx::Error> {
    let mut tx = TenantTx::begin_tenant(pool, tenant_id)
        .await
        .map_err(db_err)?;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO sys.sys_notification \
         (id, tenant_id, user_id, kind, title, content, payload, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(recipient)
    .bind(kind)
    .bind(title)
    .bind(content)
    .bind(payload)
    .bind(created_by)
    .execute(&mut *tx)
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(id)
}

/// 保存（upsert）渠道配置：config 明文 JSON 先加密；`url` 同时校验 SSRF。
pub async fn save_channel(
    pool: &PgPool,
    crypto: &crate::crypto::Crypto,
    tenant_id: Uuid,
    actor: Uuid,
    channel: &str,
    enabled: bool,
    config: &Value,
) -> Result<(), crate::error::AppError> {
    let url = config["url"].as_str().unwrap_or_default();
    if enabled {
        if url.trim().is_empty() {
            return Err(crate::error::AppError::Validation(
                "渠道配置缺少 url".into(),
            ));
        }
        crate::ssrf::validate_webhook_url_async(url)
            .await
            .map_err(crate::error::AppError::Validation)?;
    }
    let mut tx = TenantTx::begin_tenant(pool, tenant_id).await?;
    // 合并已有 kinds 订阅过滤：新 UI/调用方只提交 url/secret 时不得把既有订阅范围覆盖掉。
    let mut merged = config.clone();
    if merged.get("kinds").is_none() {
        let existing: Option<String> = sqlx::query_scalar(
            "SELECT config_enc FROM sys.sys_notify_channel              WHERE tenant_id = $1 AND channel = $2 AND deleted_at IS NULL",
        )
        .bind(tenant_id)
        .bind(channel)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(enc) = existing {
            if let Ok(old_plain) =
                crate::secret_field::open_value(crypto, &enc, &config_aad(tenant_id, channel))
            {
                if let Ok(old_cfg) = serde_json::from_str::<Value>(&old_plain) {
                    if let Some(kinds) = old_cfg.get("kinds") {
                        if let Value::Object(map) = &mut merged {
                            map.insert("kinds".to_string(), kinds.clone());
                        }
                    }
                }
            }
        }
    }
    let plain = serde_json::to_string(&merged)
        .map_err(|_| crate::error::AppError::Internal(anyhow::anyhow!("渠道配置序列化失败")))?;
    let sealed = crate::secret_field::seal_value(crypto, &plain, &config_aad(tenant_id, channel))
        .map_err(|e| crate::error::AppError::Internal(e.into()))?;
    sqlx::query(
        "INSERT INTO sys.sys_notify_channel (id, tenant_id, channel, enabled, config_enc, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6) \
         ON CONFLICT (tenant_id, channel) DO UPDATE \
         SET enabled = EXCLUDED.enabled, config_enc = EXCLUDED.config_enc, \
             updated_at = now(), version = sys.sys_notify_channel.version + 1",
    )
    .bind(Uuid::now_v7())
    .bind(tenant_id)
    .bind(channel)
    .bind(enabled)
    .bind(sealed)
    .bind(actor)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// 加载并解密全部已启用渠道配置。
pub async fn load_channels(
    pool: &PgPool,
    crypto: &crate::crypto::Crypto,
    tenant_id: Uuid,
) -> Result<Vec<ChannelConfig>, sqlx::Error> {
    let mut tx = TenantTx::begin_tenant(pool, tenant_id)
        .await
        .map_err(db_err)?;
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT channel, config_enc FROM sys.sys_notify_channel \
         WHERE tenant_id = $1 AND enabled AND deleted_at IS NULL ORDER BY channel",
    )
    .bind(tenant_id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await.map_err(db_err)?;
    let mut out = Vec::new();
    for (channel, enc) in rows {
        let plain =
            match crate::secret_field::open_value(crypto, &enc, &config_aad(tenant_id, &channel)) {
                Ok(p) => p,
                Err(e) => {
                    tracing::warn!(%channel, %e, "通知渠道配置解密失败，已跳过");
                    continue;
                }
            };
        let Ok(value) = serde_json::from_str::<Value>(&plain) else {
            continue;
        };
        out.push(ChannelConfig {
            channel,
            enabled: true,
            url: value["url"].as_str().unwrap_or_default().to_string(),
            secret: value["secret"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            kinds: value["kinds"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
        });
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn mark(
    pool: &PgPool,
    tenant_id: Uuid,
    id: Uuid,
    status: &str,
    attempts: i32,
    lease_token: Uuid,
    next: Option<DateTime<Utc>>,
    error: Option<&str>,
    sent: bool,
) -> Result<(), sqlx::Error> {
    let mut tx = TenantTx::begin_tenant(pool, tenant_id)
        .await
        .map_err(db_err)?;
    sqlx::query(
        "UPDATE sys.sys_notification SET status = $3, attempts = $4, next_attempt_at = $5, \
         last_error = $6, sent_at = CASE WHEN $7 THEN now() ELSE sent_at END, \
         updated_at = now(), version = version + 1 \
         WHERE tenant_id = $1 AND id = $2 AND lease_token = $8 AND deleted_at IS NULL",
    )
    .bind(tenant_id)
    .bind(id)
    .bind(status)
    .bind(attempts)
    .bind(next)
    .bind(error)
    .bind(sent)
    .bind(lease_token)
    .execute(&mut *tx)
    .await?;
    tx.commit().await.map_err(db_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_aad_is_scoped() {
        let t = Uuid::from_u128(1);
        assert_ne!(config_aad(t, "webhook"), config_aad(t, "email"));
        assert!(config_aad(t, "webhook").contains("sys_notify_channel.config_enc"));
    }
}
