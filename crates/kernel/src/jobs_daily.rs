//! 24 小时周期维护任务（从 `jobs` 拆出，控制单文件行数，P1-2）：
//! 分区维护、机密字段轮换、退租清理、用量采集、月账单补账、逾期与催收扫描。

use crate::config::Config;
use crate::jobs::{
    spawn_periodic, LOCK_AUDIT_PARTITION, LOCK_COLLECTION_REMIND, LOCK_SECRET_REWRAP,
    LOCK_TENANT_OVERDUE, LOCK_TENANT_PURGE, LOCK_TENANT_USAGE,
};
use crate::jobs_schedule::{bill_catchup, jitter_secs, sleep_or_shutdown, today, tracked};
use crate::state::AppState;
use std::time::Duration;

/// 启动 24 小时周期的分区、租户与计费维护任务（抖动错峰；月账单按水位补账）。
pub(crate) fn spawn_daily_maintenance(state: &AppState, config: &Config) {
    let day = Duration::from_secs(86400);
    let retention = config.audit.retention_days;
    spawn_periodic(
        state,
        "audit_partition",
        day,
        LOCK_AUDIT_PARTITION,
        move |pool| async move {
            tracked(&pool, "audit_partition", today(), async {
                crate::audit::ensure_partitions(&pool, 2).await?;
                crate::audit::drop_old_partitions(&pool, retention).await?;
                crate::audit_chain::backfill_all(&pool).await?;
                Ok("maintenance".into())
            })
            .await;
        },
    );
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
                tracked(&pool, "secret_rewrap", today(), async {
                    let s =
                        crate::secret_rewrap::rewrap_all_with_storage(&pool, &crypto, &*storage)
                            .await?;
                    anyhow::ensure!(s.failed == 0, "{} 条重包裹校验未通过", s.failed);
                    Ok(format!("rewrapped={}", s.rewrapped))
                })
                .await;
            }
        },
    );
    let retention = config.tenant.retention_days as i64;
    spawn_periodic(
        state,
        "tenant_purge",
        day,
        LOCK_TENANT_PURGE,
        move |pool| async move {
            tracked(&pool, "tenant_purge", today(), async {
                let result =
                    crate::tenant_purge::purge_deleted_tenants(&pool, retention, false).await?;
                Ok(format!("purged={}", result.purged))
            })
            .await;
        },
    );
    spawn_periodic(
        state,
        "tenant_usage",
        day,
        LOCK_TENANT_USAGE,
        |pool| async move {
            tracked(&pool, "tenant_usage", today(), async {
                let n = crate::tenant_usage::capture_usage(&pool).await?;
                Ok(format!("tenants={n}"))
            })
            .await;
        },
    );
    spawn_billing(state, config);
}

/// 账单、逾期和催收各自选主，维护各自的调度周期与结果。
fn spawn_billing(state: &AppState, config: &Config) {
    let day = Duration::from_secs(86400);
    // 每轮只处理一个账期，与常规补账共用租户月份锁。
    spawn_periodic(
        state,
        "bill_backfill",
        Duration::from_secs(10),
        0x7A63_000D,
        |pool| async move {
            if let Err(error) = crate::tenant_bill_queue::advance(&pool).await {
                tracing::warn!(%error,"读取或更新回填进度失败");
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

    let overdue_days = config.tenant.bill_overdue_days as i64;
    spawn_periodic(
        state,
        "tenant_overdue",
        day,
        LOCK_TENANT_OVERDUE,
        move |pool| async move {
            tracked(&pool, "tenant_overdue", today(), async {
                let n = crate::system::scan_overdue_bills_internal(&pool, overdue_days).await?;
                if n > 0 {
                    tracing::warn!(bills = n, "已产生逾期账单告警");
                }
                Ok(format!("bills={n}"))
            })
            .await;
        },
    );
    spawn_periodic(
        state,
        "collection_remind",
        day,
        LOCK_COLLECTION_REMIND,
        |pool| async move {
            tracked(&pool, "collection_remind", today(), async {
                let n = crate::system::scan_collection_reminders(&pool, 3).await?;
                if n > 0 {
                    tracing::warn!(records = n, "已产生催收承诺提醒");
                }
                Ok(format!("records={n}"))
            })
            .await;
        },
    );
}
