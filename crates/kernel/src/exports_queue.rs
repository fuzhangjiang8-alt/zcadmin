//! 持久导出队列。全局提示只调度租户；先锁提示再访问 RLS 下的任务，认领事务不做文件 I/O。
use crate::tenant::TenantTx;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

/// 单次认领的身份与请求快照；每次接管均更换 token 和产物路径。
#[derive(sqlx::FromRow)]
pub(crate) struct Job {
    /// 任务标识。
    pub(crate) id: Uuid,
    /// 任务所属租户。
    pub(crate) tenant_id: Uuid,
    /// 发起人标识。
    pub(crate) user_id: Uuid,
    /// 注册的导出类型。
    pub(crate) kind: String,
    /// 审计关键词。
    pub(crate) keyword: Option<String>,
    /// 原始筛选条件。
    pub(crate) filters: serde_json::Value,
    /// 提交时数据范围。
    pub(crate) request_scope: String,
    /// 提交时所属部门。
    pub(crate) request_dept_id: Option<Uuid>,
    /// 提交时的敏感字段授权。
    pub(crate) request_sensitive: bool,
    /// 本次租约令牌。
    pub(crate) lease_token: Uuid,
}

/// 与任务同事务登记提示；已有租约不提前唤醒，冲突时等待空队列的清理提交。
pub(crate) async fn enqueue(conn: &mut PgConnection, tenant: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO sys.sys_worker_wakeup(kind,target_tenant_id) VALUES('export',$1)
        ON CONFLICT(kind,target_tenant_id) DO UPDATE SET updated_at=now()",
    )
    .bind(tenant)
    .execute(conn)
    .await?;
    Ok(())
}

/// 在删除事务内按统一顺序锁定租户提示，只撤销本人目标任务的在用租约。
pub(crate) async fn cancel(
    conn: &mut PgConnection,
    tenant: Uuid,
    user: Uuid,
    task: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT 1 FROM sys.sys_worker_wakeup WHERE kind='export' AND target_tenant_id=$1 FOR UPDATE")
        .bind(tenant).execute(&mut *conn).await?;
    sqlx::query("UPDATE sys.sys_worker_wakeup SET next_run_at=now(),export_lease_token=NULL,updated_at=now()
        WHERE kind='export' AND target_tenant_id=$1 AND export_lease_token=(
        SELECT lease_token FROM sys.sys_export_task WHERE tenant_id=$1 AND user_id=$2 AND id=$3)")
        .bind(tenant).bind(user).bind(task).execute(conn).await?;
    Ok(())
}

/// 全集群至多四个有效租约，同租户串行。仅槽位检查和认领短事务串行化。
pub(crate) async fn claim(pool: &PgPool) -> anyhow::Result<Option<Job>> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(0x7A63_000B_i64)
        .execute(&mut *tx)
        .await?;
    let tenant: Option<Uuid> = sqlx::query_scalar(
        "SELECT target_tenant_id FROM sys.sys_worker_wakeup
        WHERE kind='export' AND next_run_at<=now() AND
        (SELECT count(*) FROM sys.sys_worker_wakeup WHERE kind='export' AND export_lease_token IS NOT NULL AND next_run_at>now())<4
        ORDER BY next_run_at,target_tenant_id LIMIT 1 FOR UPDATE SKIP LOCKED",
    )
    .fetch_optional(&mut *tx)
    .await?;
    let Some(tenant) = tenant else {
        tx.commit().await?;
        return Ok(None);
    };
    sqlx::query("SELECT set_config('app.tenant_id',$1,true)")
        .bind(tenant.to_string())
        .execute(&mut *tx)
        .await?;
    let job = take(&mut tx, tenant).await?;
    if let Some(ref job) = job {
        sqlx::query("UPDATE sys.sys_worker_wakeup SET export_lease_token=$2,
            next_run_at=now()+interval '90 seconds',updated_at=now() WHERE kind='export' AND target_tenant_id=$1")
            .bind(tenant).bind(job.lease_token).execute(&mut *tx).await?;
    } else {
        sqlx::query(
            "DELETE FROM sys.sys_worker_wakeup WHERE kind='export' AND target_tenant_id=$1",
        )
        .bind(tenant)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(job)
}

/// 只重领有权限快照且中断的任务；第三次租约失效后转为人工重试。
async fn take(conn: &mut PgConnection, tenant: Uuid) -> Result<Option<Job>, sqlx::Error> {
    sqlx::query(
        "UPDATE sys.sys_export_task SET status='failed',finished_at=now(),lease_token=NULL,
        lease_until=NULL,error='任务多次中断，请重试' WHERE tenant_id=$1 AND status='running'
        AND request_scope IS NOT NULL AND lease_until<=now() AND attempts>=3",
    )
    .bind(tenant)
    .execute(&mut *conn)
    .await?;
    sqlx::query_as(
        "WITH candidate AS (SELECT id FROM sys.sys_export_task
        WHERE tenant_id=$1 AND request_scope IS NOT NULL AND status IN ('pending','running')
        AND (status='pending' OR lease_until<=now()) ORDER BY created_at,id LIMIT 1 FOR UPDATE)
        UPDATE sys.sys_export_task t SET status='running',started_at=now(),attempts=attempts+1,
            lease_token=$2,lease_until=now()+interval '90 seconds'
        FROM candidate c WHERE t.id=c.id AND t.tenant_id=$1 RETURNING t.*",
    )
    .bind(tenant)
    .bind(Uuid::now_v7())
    .fetch_optional(conn)
    .await
}

impl Job {
    /// 仅有效持有者可续租或结束。调用方必须同事务更新任务，未命中则回滚。
    async fn lock_slot(&self, pool: &PgPool, renew: bool) -> anyhow::Result<TenantTx> {
        let mut tx = TenantTx::begin(pool, self.tenant_id, self.user_id).await?;
        sqlx::query(
            "UPDATE sys.sys_worker_wakeup SET updated_at=now(),
            next_run_at=CASE WHEN $3 THEN now()+interval '90 seconds' ELSE now() END,
            export_lease_token=CASE WHEN $3 THEN export_lease_token ELSE NULL END
            WHERE kind='export' AND target_tenant_id=$1 AND export_lease_token=$2
              AND next_run_at>clock_timestamp() RETURNING 1",
        )
        .bind(self.tenant_id)
        .bind(self.lease_token)
        .bind(renew)
        .fetch_one(&mut *tx)
        .await?;
        Ok(tx)
    }

    /// 在独立短事务中续租；任务已取消或被接管时返回错误并停止发布。
    pub async fn heartbeat(&self, pool: &PgPool) -> anyhow::Result<()> {
        let mut tx = self.lock_slot(pool, true).await?;
        sqlx::query("UPDATE sys.sys_export_task SET lease_until=now()+interval '90 seconds'
            WHERE id=$1 AND tenant_id=$2 AND status='running' AND lease_token=$3 AND lease_until>clock_timestamp() RETURNING 1")
            .bind(self.id).bind(self.tenant_id).bind(self.lease_token).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    /// 文件写入前登记延迟回收；进程崩溃、提交不确定或任务取消均不丢失回收线索。
    pub async fn stage(&self, pool: &PgPool) -> anyhow::Result<String> {
        let key = format!(
            "{}/exports/{}-{}.xlsx",
            self.tenant_id, self.id, self.lease_token
        );
        let mut tx = TenantTx::begin(pool, self.tenant_id, self.user_id).await?;
        sqlx::query("INSERT INTO sys.sys_storage_gc(id,storage_key,reason,next_attempt_at)
            SELECT $1,$2,'export_staged',now()+interval '1 hour' FROM sys.sys_export_task
            WHERE id=$3 AND tenant_id=$4 AND status='running' AND lease_token=$5 AND lease_until>clock_timestamp() RETURNING 1")
            .bind(Uuid::now_v7()).bind(&key).bind(self.id).bind(self.tenant_id).bind(self.lease_token).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(key)
    }

    /// 按租约原子发布并撤销尚未到期的回收；失败时仅写稳定文案，保留暂存 GC。
    pub async fn finish(
        &self,
        pool: &PgPool,
        file: Option<(&str, &str, i64, bool)>,
        overflow: bool,
    ) -> anyhow::Result<()> {
        let mut tx = self.lock_slot(pool, false).await?;
        if let Some((key, name, rows, truncated)) = file {
            sqlx::query(
                "DELETE FROM sys.sys_storage_gc WHERE storage_key=$1 AND reason='export_staged'
                 AND attempts=0 AND next_attempt_at>clock_timestamp() RETURNING 1",
            )
            .bind(key)
            .fetch_one(&mut *tx)
            .await?;
            sqlx::query("UPDATE sys.sys_export_task SET status='success',file_key=$4,file_name=$5,total_rows=$6,
                truncated=$7,finished_at=now(),lease_token=NULL,lease_until=NULL
                WHERE id=$1 AND tenant_id=$2 AND status='running' AND lease_token=$3 AND lease_until>clock_timestamp() RETURNING 1")
                .bind(self.id).bind(self.tenant_id).bind(self.lease_token).bind(key).bind(name).bind(rows).bind(truncated)
                .fetch_one(&mut *tx).await?;
        } else {
            sqlx::query("UPDATE sys.sys_export_task SET status='failed',finished_at=now(),lease_token=NULL,lease_until=NULL,
                error=CASE WHEN $4 THEN '导出超过 20000 行，未生成文件，请联系管理员分批处理' ELSE '导出失败，请检查权限或稍后重试' END WHERE id=$1 AND tenant_id=$2 AND status='running'
                AND lease_token=$3 AND lease_until>clock_timestamp() RETURNING 1")
                .bind(self.id).bind(self.tenant_id).bind(self.lease_token).bind(overflow).fetch_one(&mut *tx).await?;
        }
        // 与入队提示使用同一行锁；未提交的并发入队会在此后重建提示，不会丢失唤醒。
        sqlx::query(
            "DELETE FROM sys.sys_worker_wakeup WHERE kind='export' AND target_tenant_id=$1
            AND NOT EXISTS (SELECT 1 FROM sys.sys_export_task WHERE tenant_id=$1
                 AND status IN ('pending','running') AND request_scope IS NOT NULL)",
        )
        .bind(self.tenant_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "test_export_queue.rs"]
mod concurrency;
