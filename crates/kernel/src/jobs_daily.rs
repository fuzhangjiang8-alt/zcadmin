//! 24 小时周期维护任务（从 `jobs` 拆出，控制单文件行数，P1-2）：
//! 分区维护、机密字段轮换、退租清理、用量采集、月账单补账、逾期与催收扫描。

use crate::config::Config;
use crate::jobs::{
    spawn_periodic, LOCK_AUDIT_PARTITION, LOCK_COLLECTION_REMIND, LOCK_SECRET_REWRAP,
    LOCK_TENANT_OVERDUE, LOCK_TENANT_PURGE, LOCK_TENANT_USAGE,
};
use crate::jobs_schedule::{bill_catchup, jitter_secs, record_schedule, sleep_or_shutdown, today};
use crate::state::AppState;
use std::time::Duration;

/// 启动 24 小时周期的分区、租户与计费维护任务（抖动错峰；月账单按水位补账）。
pub(crate) fn spawn_daily_maintenance(state: &AppState, config: &Config) {
    let day = Duration::from_secs(24 * 3600);

    {
        let retention_days = config.audit.retention_days;
        spawn_periodic(
            state,
            "audit_partition",
            day,
            LOCK_AUDIT_PARTITION,
            move |pool| async move {
                record_schedule(&pool, "audit_partition", &today(), "running", None, None).await;
                let r = async {
                    crate::audit::ensure_partitions(&pool, 2).await?;
                    crate::audit::drop_old_partitions(&pool, retention_days).await?;
                    crate::audit_chain::backfill_all(&pool).await?;
                    Ok::<_, anyhow::Error>(())
                }
                .await;
                match r {
                    Ok(()) => {
                        record_schedule(&pool, "audit_partition", &today(), "succeeded", None, None)
                            .await
                    }
                    Err(e) => {
                        record_schedule(
                            &pool,
                            "audit_partition",
                            &today(),
                            "failed",
                            None,
                            Some(&e.to_string()),
                        )
                        .await
                    }
                }
            },
        );
    }

    {
        let storage = state.storage.clone();
        let crypto = state.crypto.clone();
        spawn_periodic(
            state,
            "secret_rewrap",
            day,
            LOCK_SECRET_REWRAP,
            move |pool| {
                let storage = storage.clone();
                let crypto = crypto.clone();
                async move {
                    record_schedule(&pool, "secret_rewrap", &today(), "running", None, None).await;
                    let r =
                        crate::secret_rewrap::rewrap_all_with_storage(&pool, &crypto, &*storage)
                            .await;
                    match r {
                        Ok(s) => {
                            record_schedule(
                                &pool,
                                "secret_rewrap",
                                &today(),
                                "succeeded",
                                Some(&format!("rewrapped={}", s.rewrapped)),
                                None,
                            )
                            .await
                        }
                        Err(e) => {
                            record_schedule(
                                &pool,
                                "secret_rewrap",
                                &today(),
                                "failed",
                                None,
                                Some(&e.to_string()),
                            )
                            .await
                        }
                    }
                }
            },
        );
    }

    {
        let tenant_retention = config.tenant.retention_days;
        spawn_periodic(
            state,
            "tenant_purge",
            day,
            LOCK_TENANT_PURGE,
            move |pool| async move {
                record_schedule(&pool, "tenant_purge", &today(), "running", None, None).await;
                let r = crate::tenant_purge::purge_deleted_tenants(
                    &pool,
                    tenant_retention as i64,
                    false,
                )
                .await;
                match r {
                    Ok(outcome) => {
                        record_schedule(
                            &pool,
                            "tenant_purge",
                            &today(),
                            "succeeded",
                            Some(&format!("purged={}", outcome.purged)),
                            None,
                        )
                        .await
                    }
                    Err(e) => {
                        record_schedule(
                            &pool,
                            "tenant_purge",
                            &today(),
                            "failed",
                            None,
                            Some(&e.to_string()),
                        )
                        .await
                    }
                }
            },
        );
    }

    spawn_periodic(
        state,
        "tenant_usage",
        day,
        LOCK_TENANT_USAGE,
        |pool| async move {
            record_schedule(&pool, "tenant_usage", &today(), "running", None, None).await;
            match crate::tenant_usage::capture_usage(&pool).await {
                Ok(n) => {
                    record_schedule(
                        &pool,
                        "tenant_usage",
                        &today(),
                        "succeeded",
                        Some(&format!("tenants={n}")),
                        None,
                    )
                    .await
                }
                Err(e) => {
                    record_schedule(
                        &pool,
                        "tenant_usage",
                        &today(),
                        "failed",
                        None,
                        Some(&e.to_string()),
                    )
                    .await
                }
            }
        },
    );

    // 月度账单：每小时检查上一完整自然月水位，未完成自动补账（不再依赖 1 号当天）。
    {
        let s = state.clone();
        let pool = state.db.clone();
        let handle = tokio::spawn(async move {
            if sleep_or_shutdown(&s, Duration::from_secs(jitter_secs("tenant_bill"))).await {
                return;
            }
            loop {
                if s.is_shutting_down() {
                    break;
                }
                bill_catchup(&pool).await;
                if sleep_or_shutdown(&s, Duration::from_secs(3600)).await {
                    break;
                }
            }
        });
        state.register_job(handle);
    }

    {
        let overdue_days = config.tenant.bill_overdue_days as i64;
        spawn_periodic(
            state,
            "tenant_overdue",
            day,
            LOCK_TENANT_OVERDUE,
            move |pool| async move {
                match crate::system::scan_overdue_bills_internal(&pool, overdue_days).await {
                    Ok(n) if n > 0 => tracing::warn!(bills = n, "已产生逾期账单告警"),
                    Ok(_) => {}
                    Err(e) => tracing::warn!(error = %e, "逾期账单扫描失败"),
                }
            },
        );
    }

    spawn_periodic(
        state,
        "collection_remind",
        day,
        LOCK_COLLECTION_REMIND,
        |pool| async move {
            match crate::system::scan_collection_reminders(&pool, 3).await {
                Ok(n) if n > 0 => tracing::warn!(records = n, "已产生催收承诺提醒"),
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %e, "催收提醒扫描失败"),
            }
        },
    );
}
