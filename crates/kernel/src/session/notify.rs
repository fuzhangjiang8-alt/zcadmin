//! 跨实例会话缓存失效广播（ADR-0014）：PostgreSQL LISTEN/NOTIFY。
//!
//! 每个实例一条常驻监听连接；任一实例撤销会话后 `pg_notify` 广播，
//! 其余实例收到后按载荷失效本地缓存（代次递增防回填）。断线重连成功时先全量失效一次
//! 兜底（覆盖断线期间错过的通知）；30 秒本地 TTL 仍是最终一致上界。
//! NOTIFY 不是持久化队列：不投递保证下，正确性不依赖它（数据库行已删除，
//! 缓存过期后回源必然拿不到已撤销会话）。

use sqlx::PgPool;
use std::sync::Arc;
use std::time::Duration;

use super::cache::SessionCache;

const CHANNEL: &str = "zcadmin_session_invalidation";

/// pg_notify 广播（autocommit 立即投递；已知载荷定向失效）。
pub(super) async fn broadcast(pool: &PgPool, payload: &str) {
    if let Err(e) = sqlx::query("SELECT pg_notify($1, $2)")
        .bind(CHANNEL)
        .bind(payload)
        .execute(pool)
        .await
    {
        tracing::warn!(error = %e, "会话失效广播失败，将由 30 秒 TTL 兜底");
    }
}

/// 启动常驻监听协程（每实例一份，随注册表交给 JobSupervisor 之外独立托管）。
pub(super) fn spawn(cache: Arc<SessionCache>, pool: PgPool) {
    tokio::spawn(async move {
        loop {
            match run_listener(&cache, &pool).await {
                Ok(()) => {}
                Err(e) => tracing::warn!(error = %e, "会话失效监听断开，将在 5 秒后重连"),
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });
}

async fn run_listener(cache: &Arc<SessionCache>, pool: &PgPool) -> Result<(), sqlx::Error> {
    let mut listener = sqlx::postgres::PgListener::connect_with(pool).await?;
    listener.listen(CHANNEL).await?;
    // 每次(重)连接先全量失效：覆盖断线期间错过的广播（实例刚启动时缓存为空，无副作用）。
    cache.invalidate();
    loop {
        // try_recv 在重连时返回 None，断线窗口中遗漏的撤销须全量失效。
        match listener.try_recv().await? {
            Some(message) => cache.invalidate_payload(message.payload()),
            None => cache.invalidate(),
        }
    }
}
