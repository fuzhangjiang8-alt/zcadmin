//! 持久化物理存储回收队列（P0-5 / ADR-0015）。
//!
//! 统一承接三条失败路径：单文件软删后物理删除失败、上传写库失败兜底、
//! 退租清理时整租户目录擦除。队列行由后台任务 `run_due` 幂等消费：
//! 成功删除队列行，失败按指数退避重试（上限 10 次，之后保留行待人工处理）。

use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

/// 在给定连接/事务内登记一笔待回收物理对象（同 key 重复登记幂等）。
pub(crate) async fn enqueue(
    conn: &mut PgConnection,
    storage_key: &str,
    is_prefix: bool,
    reason: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO sys.sys_storage_gc (id, storage_key, is_prefix, reason) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (storage_key) DO NOTHING",
    )
    .bind(Uuid::now_v7())
    .bind(storage_key)
    .bind(is_prefix)
    .bind(reason)
    .execute(conn)
    .await?;
    Ok(())
}

/// 经连接池登记（事务外失败路径使用）。
pub async fn enqueue_pool(
    pool: &PgPool,
    storage_key: &str,
    is_prefix: bool,
    reason: &str,
) -> Result<(), sqlx::Error> {
    let mut conn = pool.acquire().await?;
    enqueue(&mut conn, storage_key, is_prefix, reason).await
}

/// 消费一轮到期回收项，返回成功处理数。单项失败不影响其余项。
pub async fn run_due(
    pool: &PgPool,
    storage: &dyn crate::storage::StorageBackend,
) -> anyhow::Result<usize> {
    // 跳过发布事务正在撤销的暂存项，防止按未提交前的旧快照删除已发布文件。
    let rows: Vec<(Uuid, String, bool, i32)> = sqlx::query_as(
        "SELECT id, storage_key, is_prefix, attempts FROM sys.sys_storage_gc \
         WHERE next_attempt_at <= now() AND attempts < 10 ORDER BY next_attempt_at LIMIT 100 FOR UPDATE SKIP LOCKED",
    )
    .fetch_all(pool)
    .await?;
    let mut done = 0usize;
    for (id, key, is_prefix, attempts) in rows {
        let outcome = if is_prefix {
            storage.remove_prefix(&key).await
        } else {
            storage.remove(&key).await
        };
        match outcome {
            Ok(()) => {
                sqlx::query("DELETE FROM sys.sys_storage_gc WHERE id = $1")
                    .bind(id)
                    .execute(pool)
                    .await?;
                done += 1;
            }
            Err(e) => {
                let backoff = (60i64 << attempts.min(5)).min(3600);
                let msg: String = e.to_string().chars().take(500).collect();
                tracing::warn!(%key, attempts, error = %e, "存储回收失败，将退避重试");
                sqlx::query(
                    "UPDATE sys.sys_storage_gc SET attempts = attempts + 1, last_error = $2, \
                     next_attempt_at = now() + make_interval(secs => $3::double precision) WHERE id = $1",
                )
                .bind(id)
                .bind(msg)
                .bind(backoff as f64)
                .execute(pool)
                .await?;
            }
        }
    }
    Ok(done)
}
