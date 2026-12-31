//! 通知投递引擎（P1-1）：渠道级投递隔离——每渠道独立状态/退避，
//! 一渠道失败重试不重发已成功渠道（含付费短信）；出站附 Idempotency-Key。
//!
//! 渠道行存于 `sys_notification_delivery`（0084），通知主状态在全部适用渠道
//! 成功后置 `sent`，任一渠道死信且无在途渠道时置 `dead`，其余退避 `pending`。

use chrono::{Duration, Utc};
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::OnceLock;
use uuid::Uuid;

use crate::notify::{load_channels, mark, ChannelConfig, Notification};
use crate::notify_delivery::{deliver_channel, delivery_row, mark_delivery};
use crate::tenant::TenantTx;

/// 全局共享 HTTP 客户端（复用连接池/TLS 会话，禁止每条通知新建）。
fn shared_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default()
    })
}

/// 渠道是否适用于该通知（kind 过滤；空 kinds = 全部）。
fn applicable(cfg: &ChannelConfig, n: &Notification) -> bool {
    cfg.kinds.is_empty() || cfg.kinds.iter().any(|k| k == &n.kind)
}

/// 投递单租户一批 pending 通知（渠道级隔离）。
async fn dispatch_tenant(
    pool: &PgPool,
    crypto: &crate::crypto::Crypto,
    tenant_id: Uuid,
    lease_token: Uuid,
) -> anyhow::Result<u64> {
    let (claimed, max_attempts_limit): (Vec<Notification>, i32) = {
        let mut tx = TenantTx::begin_tenant(pool, tenant_id).await?;
        // 投递最大尝试次数由租户参数决定（默认 5），超过后标记为死信。
        let limit = crate::config_catalog::get_i64(
            &mut tx,
            tenant_id,
            "notify.retry.max_attempts",
            5,
            1,
            20,
        )
        .await? as i32;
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
        (rows, limit)
    };
    if claimed.is_empty() {
        return Ok(0);
    }
    let channels = load_channels(pool, crypto, tenant_id).await?;
    // 批量加载收件人联系方式（一次查询替代逐通知开事务的 N+1）。
    let user_ids: Vec<Uuid> = claimed.iter().map(|n| n.user_id).collect();
    let contacts: HashMap<Uuid, (Option<String>, Option<String>)> = {
        let mut tx = TenantTx::begin_tenant(pool, tenant_id).await?;
        let rows: Vec<(Uuid, Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT id, email, phone FROM sys.sys_user WHERE tenant_id = $1 AND id = ANY($2)",
        )
        .bind(tenant_id)
        .bind(&user_ids)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        rows.into_iter().map(|(id, e, p)| (id, (e, p))).collect()
    };

    let client = shared_client();
    let mut sent = 0u64;
    for n in &claimed {
        let lease = n.lease_token.unwrap_or(lease_token);
        let contact = contacts.get(&n.user_id).cloned().unwrap_or_default();
        let applicable_cfgs: Vec<&ChannelConfig> =
            channels.iter().filter(|c| applicable(c, n)).collect();
        let mut all_sent = true;
        let mut any_dead = false;
        let mut any_pending = false;
        let mut max_attempts = n.attempts;
        let mut last_error: Option<String> = None;
        for cfg in &applicable_cfgs {
            let (delivery_id, status, d_attempts) =
                delivery_row(pool, tenant_id, n.id, &cfg.channel).await?;
            match status.as_str() {
                "sent" => continue,
                "dead" => {
                    any_dead = true;
                    all_sent = false;
                    continue;
                }
                _ => {}
            }
            match deliver_channel(
                client,
                cfg,
                n,
                contact.0.as_deref(),
                contact.1.as_deref(),
                delivery_id,
            )
            .await
            {
                Ok(()) => {
                    mark_delivery(
                        pool,
                        tenant_id,
                        n.id,
                        &cfg.channel,
                        "sent",
                        d_attempts + 1,
                        None,
                    )
                    .await?;
                }
                Err(e) => {
                    let attempts = d_attempts + 1;
                    max_attempts = max_attempts.max(attempts);
                    let message: String = e.to_string().chars().take(500).collect();
                    last_error = Some(message.clone());
                    all_sent = false;
                    if attempts >= max_attempts_limit {
                        any_dead = true;
                        mark_delivery(
                            pool,
                            tenant_id,
                            n.id,
                            &cfg.channel,
                            "dead",
                            attempts,
                            Some(&message),
                        )
                        .await?;
                    } else {
                        any_pending = true;
                        mark_delivery(
                            pool,
                            tenant_id,
                            n.id,
                            &cfg.channel,
                            "pending",
                            attempts,
                            Some(&message),
                        )
                        .await?;
                    }
                }
            }
        }
        let attempts = max_attempts + 1;
        if all_sent {
            mark(
                pool, tenant_id, n.id, "sent", attempts, lease, None, None, true,
            )
            .await?;
            sent += 1;
        } else if any_dead && !any_pending {
            mark(
                pool,
                tenant_id,
                n.id,
                "dead",
                attempts,
                lease,
                None,
                last_error.as_deref(),
                false,
            )
            .await?;
            tracing::error!(notification = %n.id, kind = %n.kind, "通知进入死信");
        } else {
            let next = Utc::now() + Duration::seconds(crate::outbox::backoff_secs(attempts.max(1)));
            mark(
                pool,
                tenant_id,
                n.id,
                "pending",
                attempts,
                lease,
                Some(next),
                last_error.as_deref(),
                false,
            )
            .await?;
        }
    }
    Ok(sent)
}

/// 投递到期通知；后台任务周期调用（到期发现免全租户空扫，多实例并行安全）。
pub async fn dispatch_pending(
    pool: &PgPool,
    crypto: &crate::crypto::Crypto,
) -> anyhow::Result<u64> {
    let tenants = crate::outbox::due_tenants(pool, "notify").await?;
    let mut total = 0u64;
    for tenant in tenants {
        match dispatch_tenant(pool, crypto, tenant, Uuid::now_v7()).await {
            Ok(n) => total += n,
            Err(error) => tracing::warn!(%tenant, %error, "通知租户投递失败"),
        }
    }
    Ok(total)
}
