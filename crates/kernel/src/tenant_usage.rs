//! 租户用量日快照。
//!
//! 每天记录一次用户/文件/存储与 CRM 业务量，供运营趋势查看。

use chrono::NaiveDate;
use sqlx::PgPool;
use uuid::Uuid;

/// 单日用量。
#[derive(Debug, Clone, serde::Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UsagePoint {
    /// 日期。
    pub snapshot_date: NaiveDate,
    /// 用户数。
    pub user_count: i64,
    /// 文件数。
    pub file_count: i64,
    /// 存储字节。
    pub storage_used: i64,
    /// 客户数。
    pub customer_count: i64,
    /// 合同数。
    pub contract_count: i64,
}

/// 为所有活跃租户记录当日快照。
pub async fn capture_usage(pool: &PgPool) -> anyhow::Result<u64> {
    let tenants: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM sys.sys_tenant WHERE deleted_at IS NULL")
            .fetch_all(pool)
            .await?;
    let has_crm: bool = sqlx::query_scalar("SELECT to_regclass('crm.customer') IS NOT NULL")
        .fetch_one(pool)
        .await?;
    let mut captured = 0;
    for tenant in tenants {
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(tenant.to_string())
            .execute(&mut *tx)
            .await?;
        let users: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM sys.sys_user WHERE tenant_id = $1 AND deleted_at IS NULL",
        )
        .bind(tenant)
        .fetch_one(&mut *tx)
        .await?;
        // 文件数和字节数共用一次扫描，避免并发上传时两个指标分属不同快照。
        let (files, storage): (i64, i64) = sqlx::query_as(
            "SELECT count(*),coalesce(sum(size_bytes),0)::bigint
             FROM sys.sys_file WHERE tenant_id=$1 AND deleted_at IS NULL",
        )
        .bind(tenant)
        .fetch_one(&mut *tx)
        .await?;
        let previous: Option<(i64, i64)> = sqlx::query_as(
            "SELECT user_count, storage_used FROM sys.sys_tenant_usage_snapshot
             WHERE tenant_id = $1 AND snapshot_date < current_date
             ORDER BY snapshot_date DESC LIMIT 1",
        )
        .bind(tenant)
        .fetch_optional(&mut *tx)
        .await?;
        let (customers, contracts) = if has_crm {
            let c: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM crm.customer WHERE tenant_id = $1 AND deleted_at IS NULL",
            )
            .bind(tenant)
            .fetch_one(&mut *tx)
            .await?;
            let k: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM crm.contract WHERE tenant_id = $1 AND deleted_at IS NULL",
            )
            .bind(tenant)
            .fetch_one(&mut *tx)
            .await?;
            (c, k)
        } else {
            (0, 0)
        };
        sqlx::query(
            r#"
            INSERT INTO sys.sys_tenant_usage_snapshot
                (id, tenant_id, snapshot_date, user_count, file_count, storage_used,
                 customer_count, contract_count)
            VALUES (gen_random_uuid(), $1, current_date, $2, $3, $4, $5, $6)
            ON CONFLICT (tenant_id, snapshot_date) DO UPDATE
            SET user_count = EXCLUDED.user_count,
                file_count = EXCLUDED.file_count,
                storage_used = EXCLUDED.storage_used,
                customer_count = EXCLUDED.customer_count,
                contract_count = EXCLUDED.contract_count,
                created_at = now()
            "#,
        )
        .bind(tenant)
        .bind(users)
        .bind(files)
        .bind(storage)
        .bind(customers)
        .bind(contracts)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        if let Some((prev_users, prev_storage)) = previous {
            if is_spike(users, prev_users, 3) {
                let _ = crate::audit::record_alert(
                    pool,
                    tenant,
                    "system.tenant.usage.user_spike",
                    users,
                    prev_users.min(i32::MAX as i64) as i32,
                )
                .await;
            }
            if is_spike(storage, prev_storage, 10 * 1024 * 1024) {
                let _ = crate::audit::record_alert(
                    pool,
                    tenant,
                    "system.tenant.usage.storage_spike",
                    storage,
                    prev_storage.min(i32::MAX as i64) as i32,
                )
                .await;
            }
        }
        captured += 1;
    }
    Ok(captured)
}

/// 查询某租户最近 N 天用量。
pub async fn usage_history(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    days: i64,
) -> anyhow::Result<Vec<UsagePoint>> {
    let rows = sqlx::query_as(
        r#"
        SELECT snapshot_date, user_count, file_count, storage_used,
               customer_count, contract_count
        FROM sys.sys_tenant_usage_snapshot
        WHERE tenant_id = $1
          AND snapshot_date >= current_date - $2::int
        ORDER BY snapshot_date
        "#,
    )
    .bind(tenant_id)
    .bind(days as i32)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows)
}

/// 是否较上次快照出现显著增长：绝对增量达到阈值且增幅超过 50%。
fn is_spike(current: i64, previous: i64, min_delta: i64) -> bool {
    current > previous
        && current - previous >= min_delta
        && current.saturating_mul(2) > previous.saturating_mul(3)
}

/// 为在用租户生成指定月份（YYYY-MM）账单，返回实际新建或更新草稿的数量。
/// 按租户提交；无快照时明确标注估算，重试不覆盖正式账单、历史估算或未记录原价的旧草稿。
/// 月份非法或数据库失败时返回错误，已完成的租户可安全重跑。
pub async fn generate_bills(pool: &PgPool, month: &str) -> anyhow::Result<u64> {
    let month = crate::tenant_bill_report::month(Some(month.to_owned()))?
        .ok_or_else(|| anyhow::anyhow!("缺少账单月份"))?;
    let tenants: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM sys.sys_tenant WHERE deleted_at IS NULL ORDER BY code")
            .fetch_all(pool)
            .await?;
    let mut generated = 0;
    for id in tenants {
        generated += crate::tenant_bill_usage::generate(pool, id, month).await?;
    }
    Ok(generated)
}

#[cfg(test)]
mod tests {
    use super::is_spike;

    #[test]
    fn spike_requires_delta_and_ratio() {
        assert!(is_spike(10, 4, 3));
        assert!(!is_spike(5, 4, 3));
        assert!(!is_spike(11, 10, 3));
        assert!(!is_spike(10, 10, 3));
    }
}
