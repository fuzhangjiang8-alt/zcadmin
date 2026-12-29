//! 后台周期任务与多实例选主锁（P1-2 停机托管版）。
//!
//! # 多实例并发安全
//!
//! 多副本下以 PostgreSQL 会话级咨询锁选主：同周期仅一个实例执行维护类任务；
//! Outbox/通知投递靠 `FOR UPDATE SKIP LOCKED` + 租约并行，不再单实例串行。
//!
//! # 停机托管
//!
//! 全部任务经 [`AppState::register_job`] 注册，循环在睡眠/等待处监听停机通知；
//! `main` 在 HTTP 排空后、关池前调用 `shutdown_jobs` 有界等待收尾。
//! 日维护任务带启动抖动错峰，避免滚动发布瞬间全量并发冲峰。

use crate::config::Config;
use crate::jobs_schedule::{jitter_secs, sleep_or_shutdown};
use crate::state::AppState;
use std::future::Future;
use std::time::Duration;

const LOCK_AUDIT_ALERT: i64 = 0x7A63_0001;
pub(crate) const LOCK_AUDIT_PARTITION: i64 = 0x7A63_0002;
pub(crate) const LOCK_TENANT_PURGE: i64 = 0x7A63_0003;
pub(crate) const LOCK_TENANT_USAGE: i64 = 0x7A63_0004;
pub(crate) const LOCK_TENANT_OVERDUE: i64 = 0x7A63_0006;
pub(crate) const LOCK_COLLECTION_REMIND: i64 = 0x7A63_0007;
pub(crate) const LOCK_SECRET_REWRAP: i64 = 0x7A63_0008;
const LOCK_STORAGE_GC: i64 = 0x7A63_000A;

/// 尝试获取 PostgreSQL 会话级咨询锁并执行任务，区分正常锁竞争和数据库故障。
pub(crate) async fn try_with_leader_lock<F, Fut>(pool: &sqlx::PgPool, lock_id: i64, task: F)
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = ()>,
{
    let mut conn = match pool.acquire().await {
        Ok(conn) => conn,
        Err(error) => {
            report_lock_error(lock_id, "acquire", &error);
            return;
        }
    };
    match sqlx::query_scalar::<_, bool>("SELECT pg_try_advisory_lock($1)")
        .bind(lock_id)
        .fetch_one(&mut *conn)
        .await
    {
        Ok(true) => task().await,
        Ok(false) => return,
        Err(error) => {
            report_lock_error(lock_id, "lock", &error);
            conn.close_on_drop();
            return;
        }
    }
    if let Err(error) = sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(lock_id)
        .execute(&mut *conn)
        .await
    {
        report_lock_error(lock_id, "unlock", &error);
        conn.close_on_drop();
    }
}

/// 记录后台任务选主阶段故障，便于区分未执行与已由其他实例执行。
fn report_lock_error(lock_id: i64, phase: &'static str, error: &sqlx::Error) {
    metrics::counter!("job_leader_lock_errors_total", "phase" => phase).increment(1);
    tracing::warn!(lock_id, phase, %error, "后台任务锁操作失败");
}

/// 通用周期任务：抖动启动 → 每轮经选主锁执行 → 停机可中断睡眠。
pub(crate) fn spawn_periodic<F, Fut>(
    state: &AppState,
    job: &'static str,
    period: Duration,
    lock: i64,
    make: F,
) where
    F: Fn(sqlx::PgPool) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let job_state = state.clone();
    let pool = state.db.clone();
    let handle = tokio::spawn(async move {
        if sleep_or_shutdown(&job_state, Duration::from_secs(jitter_secs(job))).await {
            return;
        }
        loop {
            if job_state.is_shutting_down() {
                break;
            }
            let p = pool.clone();
            try_with_leader_lock(&pool, lock, || make(p)).await;
            if sleep_or_shutdown(&job_state, period).await {
                break;
            }
        }
    });
    state.register_job(handle);
}

/// 启动全部后台周期任务（会话清理、审计告警与分区维护、租户计费与清理）。
pub fn spawn(state: AppState, config: &Config) {
    crate::exports_runner::spawn(&state);
    // 启动后的维护改为周期执行，避免全租户扫描阻塞 HTTP 监听。
    let maintenance = state.clone();
    spawn_periodic(
        &state,
        "export_cleanup",
        Duration::from_secs(900),
        0x7A63_000C,
        move |_| {
            let state = maintenance.clone();
            async move {
                crate::jobs_schedule::tracked(
                    &state.db,
                    "export_cleanup",
                    crate::jobs_schedule::today(),
                    crate::exports_maintenance::tracked_cleanup(&state),
                )
                .await;
            }
        },
    );
    // 会话清理：600 秒一轮（无需选主，幂等删除）。
    {
        let s = state.clone();
        let handle = tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(600));
            ticker.tick().await;
            loop {
                tokio::select! {
                    _ = ticker.tick() => {}
                    _ = s.shutdown_notify.notified() => break,
                }
                if s.is_shutting_down() {
                    break;
                }
                match s.sessions.purge_expired().await {
                    Ok(removed) if removed > 0 => tracing::info!(removed, "已清理过期会话"),
                    Ok(_) => {}
                    Err(e) => tracing::warn!(error = %e, "清理过期会话失败"),
                }
                // OIDC/MFA 过期挑战顺带清理（P1-3）。
                let _ =
                    sqlx::query("DELETE FROM sys.sys_oidc_transaction WHERE expires_at < now()")
                        .execute(&s.db)
                        .await;
            }
        });
        state.register_job(handle);
    }

    // 审计告警：300 秒一轮（选主）。
    spawn_periodic(
        &state,
        "audit_alert",
        Duration::from_secs(300),
        LOCK_AUDIT_ALERT,
        |pool| async move {
            crate::jobs_schedule::tracked(
                &pool,
                "audit_alert",
                crate::jobs_schedule::today(),
                async {
                    // 三项相互独立，一项失败不阻塞其余投递；运行结果统一反映失败。
                    let scan = crate::audit::detect_alerts(&pool).await;
                    let notify = crate::audit::notify_pending(&pool).await;
                    let sent = crate::audit::dispatch_subscriptions(&pool).await;
                    Ok(format!(
                        "detected={}, notified={}, sent={}",
                        scan?, notify?, sent?
                    ))
                },
            )
            .await;
        },
    );

    // Outbox/通知投递：唤醒优先、30 秒兜底（SKIP LOCKED 并行，无选主锁）。
    {
        let outbox_pool = state.db.clone();
        let outbox_crypto = state.crypto.clone();
        let outbox_disabled = state.config.plugins.disabled.clone();
        let s = state.clone();
        let handle = tokio::spawn(async move {
            let wakeup = crate::outbox::wakeup();
            let mut ticker = tokio::time::interval(Duration::from_secs(30));
            ticker.tick().await;
            loop {
                tokio::select! {
                    _ = ticker.tick() => {}
                    _ = wakeup.notified() => {}
                    _ = s.shutdown_notify.notified() => break,
                }
                if s.is_shutting_down() {
                    break;
                }
                match crate::outbox::dispatch_pending_with(&outbox_pool, &outbox_disabled).await {
                    Ok(n) if n > 0 => tracing::info!(published = n, "Outbox 事件已投递"),
                    Ok(_) => {}
                    Err(e) => tracing::warn!(error = %e, "Outbox 投递失败"),
                }
                match crate::notify::dispatch_pending(&outbox_pool, &outbox_crypto).await {
                    Ok(n) if n > 0 => tracing::info!(sent = n, "通知已投递"),
                    Ok(_) => {}
                    Err(e) => tracing::warn!(error = %e, "通知投递失败"),
                }
            }
        });
        state.register_job(handle);
    }

    // 存储 GC：60 秒一轮（选主）。
    {
        let storage = state.storage.clone();
        spawn_periodic(
            &state,
            "storage_gc",
            Duration::from_secs(60),
            LOCK_STORAGE_GC,
            move |pool| {
                let storage = storage.clone();
                async move {
                    crate::jobs_schedule::tracked(
                        &pool,
                        "storage_gc",
                        crate::jobs_schedule::today(),
                        async {
                            let removed = crate::storage_gc::run_due(&pool, &*storage).await?;
                            if removed > 0 {
                                tracing::info!(removed, "存储回收完成");
                            }
                            Ok(format!("removed={removed}"))
                        },
                    )
                    .await;
                }
            },
        );
    }

    // 跨实例会话失效监听（ADR-0014）：独立常驻协程，断线自动重连。
    state.sessions.spawn_listener();

    crate::jobs_daily::spawn_daily_maintenance(&state, config);
    crate::telemetry::spawn_worker(state.clone());
    tracing::info!("后台任务已启动（含 PostgreSQL advisory lock 多实例防重与异步探针）");
}
