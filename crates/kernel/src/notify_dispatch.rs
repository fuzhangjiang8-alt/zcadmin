//! 通知投递引擎（从 `notify` 拆出，控制单文件 ≤ 300 行）：渠道投递、退避与死信。

use chrono::{Duration, Utc};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::notify::{load_channels, mark, ChannelConfig, Notification, MAX_ATTEMPTS};
use crate::tenant::TenantTx;

/// 投递到单个外部渠道；Ok 表示渠道返回 2xx（或无收件地址跳过）。
async fn deliver_channel(
    client: &reqwest::Client,
    cfg: &ChannelConfig,
    n: &Notification,
    email: Option<&str>,
    phone: Option<&str>,
) -> anyhow::Result<()> {
    if !cfg.kinds.is_empty() && !cfg.kinds.iter().any(|k| k == &n.kind) {
        return Ok(());
    }
    if cfg.url.trim().is_empty() {
        return Ok(());
    }
    crate::ssrf::validate_webhook_url_async(&cfg.url)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    let mut req = client.post(&cfg.url);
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

/// 投递单租户一批 pending 通知。
async fn dispatch_tenant(
    pool: &PgPool,
    crypto: &crate::crypto::Crypto,
    client: &reqwest::Client,
    tenant_id: Uuid,
    lease_token: Uuid,
) -> anyhow::Result<u64> {
    let claimed: Vec<Notification> = {
        let mut tx = TenantTx::begin_tenant(pool, tenant_id).await?;
        let rows = sqlx::query_as::<_, Notification>(
            r#"
            WITH claimed AS (
                SELECT id FROM sys.sys_notification
                WHERE tenant_id = $1 AND deleted_at IS NULL
                  AND ((status = 'pending' AND (next_attempt_at IS NULL OR next_attempt_at <= now()))
                    OR (status = 'processing' AND next_attempt_at <= now()))
                ORDER BY created_at LIMIT 20 FOR UPDATE SKIP LOCKED
            )
            UPDATE sys.sys_notification n SET status = 'processing', lease_token = $2,
                   next_attempt_at = now() + interval '60 seconds',
                   updated_at = now(), version = n.version + 1
            FROM claimed c WHERE n.id = c.id
            RETURNING n.id, n.user_id, n.kind, n.title, n.content, n.payload, n.attempts, n.lease_token
            "#,
        )
        .bind(tenant_id)
        .bind(lease_token)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        rows
    };
    if claimed.is_empty() {
        return Ok(0);
    }
    let channels = load_channels(pool, crypto, tenant_id).await?;
    let mut sent = 0u64;
    for n in &claimed {
        let contact: (Option<String>, Option<String>) = {
            let mut tx = TenantTx::begin_tenant(pool, tenant_id).await?;
            let row = sqlx::query_as(
                "SELECT email, phone FROM sys.sys_user WHERE id = $1 AND tenant_id = $2",
            )
            .bind(n.user_id)
            .bind(tenant_id)
            .fetch_optional(&mut *tx)
            .await?;
            tx.commit().await?;
            row.unwrap_or_default()
        };
        let mut failure: Option<String> = None;
        for cfg in &channels {
            if let Err(e) =
                deliver_channel(client, cfg, n, contact.0.as_deref(), contact.1.as_deref()).await
            {
                failure = Some(e.to_string());
                break;
            }
        }
        let attempts = n.attempts + 1;
        match failure {
            None => {
                mark(
                    pool,
                    tenant_id,
                    n.id,
                    "sent",
                    attempts,
                    n.lease_token.unwrap_or(lease_token),
                    None,
                    None,
                    true,
                )
                .await?;
                sent += 1;
            }
            Some(message) => {
                let message: String = message.chars().take(500).collect();
                if attempts >= MAX_ATTEMPTS {
                    mark(
                        pool,
                        tenant_id,
                        n.id,
                        "dead",
                        attempts,
                        n.lease_token.unwrap_or(lease_token),
                        None,
                        Some(&message),
                        false,
                    )
                    .await?;
                    tracing::error!(notification = %n.id, kind = %n.kind, "通知进入死信");
                } else {
                    let next =
                        Utc::now() + Duration::seconds(crate::outbox::backoff_secs(attempts));
                    mark(
                        pool,
                        tenant_id,
                        n.id,
                        "pending",
                        attempts,
                        n.lease_token.unwrap_or(lease_token),
                        Some(next),
                        Some(&message),
                        false,
                    )
                    .await?;
                }
            }
        }
    }
    Ok(sent)
}

/// 投递全部租户的 pending 通知；后台任务周期调用（与 Outbox 同轮）。
pub async fn dispatch_pending(
    pool: &PgPool,
    crypto: &crate::crypto::Crypto,
) -> anyhow::Result<u64> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let tenants: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM sys.sys_tenant WHERE deleted_at IS NULL")
            .fetch_all(pool)
            .await?;
    let mut total = 0u64;
    for tenant in tenants {
        match dispatch_tenant(pool, crypto, &client, tenant, Uuid::now_v7()).await {
            Ok(n) => total += n,
            Err(error) => tracing::warn!(%tenant, %error, "通知租户投递失败"),
        }
    }
    Ok(total)
}
