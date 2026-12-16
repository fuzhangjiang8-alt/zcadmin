//! 通知渠道级投递原语（从 `notify_dispatch` 拆出，控制单文件行数，P1-1）：
//! 单渠道 HTTP 投递、投递行登记与状态回写。

use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::notify::{ChannelConfig, Notification};
use crate::tenant::TenantTx;

/// 投递到单个外部渠道；Ok 表示渠道返回 2xx（或无收件地址跳过）。
pub(crate) async fn deliver_channel(
    client: &reqwest::Client,
    cfg: &ChannelConfig,
    n: &Notification,
    email: Option<&str>,
    phone: Option<&str>,
    delivery_id: Uuid,
) -> anyhow::Result<()> {
    if cfg.url.trim().is_empty() {
        return Ok(());
    }
    crate::ssrf::validate_webhook_url_async(&cfg.url)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    let mut req = client
        .post(&cfg.url)
        .header("Idempotency-Key", delivery_id.to_string());
    let body = match cfg.channel.as_str() {
        "email" => {
            let Some(to) = email.filter(|s| !s.is_empty()) else {
                return Ok(());
            };
            json!({ "notificationId": n.id, "to": to, "subject": n.title, "text": n.content, "payload": n.payload })
        }
        "sms" => {
            let Some(to) = phone.filter(|s| !s.is_empty()) else {
                return Ok(());
            };
            json!({ "notificationId": n.id, "phone": to, "content": n.content, "payload": n.payload })
        }
        _ => json!({
            "id": n.id, "kind": n.kind, "title": n.title, "content": n.content,
            "userId": n.user_id, "payload": n.payload
        }),
    };
    let body_text = body.to_string();
    if let Some(secret) = &cfg.secret {
        if cfg.channel == "webhook" {
            let sig = crate::audit_notify::sign_payload(secret, &body_text)?;
            req = req.header("x-signature", format!("sha256={sig}"));
        } else {
            req = req.bearer_auth(secret);
        }
    }
    let resp = req
        .header("content-type", "application/json")
        .body(body_text)
        .send()
        .await?;
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(anyhow::anyhow!("HTTP {}", resp.status()))
    }
}

/// 确保渠道投递行存在并返回 (id, status, attempts)。
pub(crate) async fn delivery_row(
    pool: &PgPool,
    tenant_id: Uuid,
    notification_id: Uuid,
    channel: &str,
) -> anyhow::Result<(Uuid, String, i32)> {
    let mut tx = TenantTx::begin_tenant(pool, tenant_id).await?;
    sqlx::query(
        "INSERT INTO sys.sys_notification_delivery (id, tenant_id, notification_id, channel, created_by) \
         VALUES ($1, $2, $3, $4, $2) ON CONFLICT (tenant_id, notification_id, channel) DO NOTHING",
    )
    .bind(Uuid::now_v7())
    .bind(tenant_id)
    .bind(notification_id)
    .bind(channel)
    .execute(&mut *tx)
    .await?;
    let row: (Uuid, String, i32) = sqlx::query_as(
        "SELECT id, status, attempts FROM sys.sys_notification_delivery \
         WHERE tenant_id = $1 AND notification_id = $2 AND channel = $3 AND deleted_at IS NULL",
    )
    .bind(tenant_id)
    .bind(notification_id)
    .bind(channel)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(row)
}

pub(crate) async fn mark_delivery(
    pool: &PgPool,
    tenant_id: Uuid,
    notification_id: Uuid,
    channel: &str,
    status: &str,
    attempts: i32,
    last_error: Option<&str>,
) -> anyhow::Result<()> {
    let mut tx = TenantTx::begin_tenant(pool, tenant_id).await?;
    sqlx::query(
        "UPDATE sys.sys_notification_delivery SET status = $4, attempts = $5, last_error = $6, \
         sent_at = CASE WHEN $4 = 'sent' THEN now() ELSE sent_at END, \
         updated_at = now(), version = version + 1 \
         WHERE tenant_id = $1 AND notification_id = $2 AND channel = $3 AND deleted_at IS NULL",
    )
    .bind(tenant_id)
    .bind(notification_id)
    .bind(channel)
    .bind(status)
    .bind(attempts)
    .bind(last_error)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}
