//! CRM 跟进记录的参数化数据库访问。
//!
//! # 别名约定
//!
//! `kernel::scope::condition` 的数据范围片段固定引用别名 `c`（见 `api::scope_filter`），
//! 因此带数据范围过滤的查询必须把 `crm.activity` 起别名为 `c`；
//! 只有 `insert` 的存在性校验把 `c` 让给 `crm.customer`（校验的是客户可见性）。

use crate::activity_types::{ActivityVo, CreateActivityRequest, ReminderCandidate};
use crate::api::scope_filter;
use kernel::prelude::*;
use sqlx::PgConnection;

const ACTIVITY_COLUMNS: &str = "c.id, c.customer_id, c.activity_type, c.subject, c.content, c.occurred_at, c.next_action_at, c.next_action_status, c.next_action_completed_by, c.owner_id, u.username AS owner_name, c.created_at, c.version";

/// 按数据范围查询客户时间线。
pub async fn list_for_customer(
    conn: &mut PgConnection,
    user: &CurrentUser,
    customer_id: Uuid,
    limit: i64,
) -> Result<Vec<ActivityVo>, AppError> {
    let sql = format!(
        "SELECT {ACTIVITY_COLUMNS} FROM crm.activity c LEFT JOIN sys.sys_user u ON u.id = c.owner_id AND u.tenant_id = c.tenant_id AND u.deleted_at IS NULL WHERE c.customer_id = $1 AND c.tenant_id = $2 AND c.deleted_at IS NULL {} ORDER BY c.occurred_at DESC, c.id DESC LIMIT $6",
        scope_filter("$3", "$4", "$5")
    );
    Ok(sqlx::query_as::<_, ActivityVo>(&sql)
        .bind(customer_id)
        .bind(user.tenant_id)
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .bind(limit)
        .fetch_all(&mut *conn)
        .await?)
}

/// 以幂等键插入记录，返回 None 表示已经存在同一幂等键。
///
/// 关键约束：`ON CONFLICT` 的谓词必须与 `uq_activity_idempotency`
/// （`WHERE deleted_at IS NULL AND idempotency_key IS NOT NULL`）完全一致，
/// 否则 PostgreSQL 无法推断仲裁索引，整条 INSERT 会直接报错。
pub async fn insert(
    conn: &mut PgConnection,
    user: &CurrentUser,
    req: &CreateActivityRequest,
    id: Uuid,
) -> Result<Option<Uuid>, AppError> {
    let sql = format!(
        "INSERT INTO crm.activity (id, tenant_id, customer_id, activity_type, subject, content, occurred_at, next_action_at, next_action_status, owner_id, dept_id, idempotency_key, created_by) SELECT $1, $2, $3, $4, $5, $6, COALESCE($7, now()), $8, CASE WHEN $8 IS NULL THEN 'none' ELSE 'pending' END, $9, $10, $11, $9 WHERE EXISTS (SELECT 1 FROM crm.customer c WHERE c.id = $3 AND c.tenant_id = $2 AND c.deleted_at IS NULL {}) ON CONFLICT (tenant_id, idempotency_key) WHERE deleted_at IS NULL AND idempotency_key IS NOT NULL DO NOTHING RETURNING id",
        scope_filter("$12", "$13", "$14")
    );
    Ok(sqlx::query_scalar::<_, Uuid>(&sql)
        .bind(id)
        .bind(user.tenant_id)
        .bind(req.customer_id)
        .bind(req.activity_type.trim())
        .bind(req.subject.trim())
        .bind(req.content.trim())
        .bind(req.occurred_at)
        .bind(req.next_action_at)
        .bind(user.user_id)
        .bind(user.dept_id)
        .bind(req.idempotency_key.trim())
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .fetch_optional(&mut *conn)
        .await?)
}

/// 按主键读取当前用户可见的记录。
pub async fn find_by_id(
    conn: &mut PgConnection,
    user: &CurrentUser,
    id: Uuid,
) -> Result<Option<ActivityVo>, AppError> {
    let sql = format!(
        "SELECT {ACTIVITY_COLUMNS} FROM crm.activity c LEFT JOIN sys.sys_user u ON u.id = c.owner_id AND u.tenant_id = c.tenant_id AND u.deleted_at IS NULL WHERE c.tenant_id = $1 AND c.id = $2 AND c.deleted_at IS NULL {}",
        scope_filter("$3", "$4", "$5")
    );
    Ok(sqlx::query_as::<_, ActivityVo>(&sql)
        .bind(user.tenant_id)
        .bind(id)
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .fetch_optional(&mut *conn)
        .await?)
}

/// 按幂等键读取当前用户可见的既有记录。
pub async fn find_by_idempotency(
    conn: &mut PgConnection,
    user: &CurrentUser,
    key: &str,
) -> Result<Option<ActivityVo>, AppError> {
    let sql = format!(
        "SELECT {ACTIVITY_COLUMNS} FROM crm.activity c LEFT JOIN sys.sys_user u ON u.id = c.owner_id AND u.tenant_id = c.tenant_id AND u.deleted_at IS NULL WHERE c.tenant_id = $1 AND c.idempotency_key = $2 AND c.deleted_at IS NULL {}",
        scope_filter("$3", "$4", "$5")
    );
    Ok(sqlx::query_as::<_, ActivityVo>(&sql)
        .bind(user.tenant_id)
        .bind(key)
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .fetch_optional(&mut *conn)
        .await?)
}

/// 原子完成下一次联系，返回更新后的记录 id。
pub async fn complete(
    conn: &mut PgConnection,
    user: &CurrentUser,
    id: Uuid,
    expected_version: Option<i64>,
) -> Result<Option<Uuid>, AppError> {
    let sql = format!(
        "UPDATE crm.activity c SET next_action_status = 'completed', next_action_completed_at = COALESCE(c.next_action_completed_at, now()), next_action_completed_by = COALESCE(c.next_action_completed_by, $3), reminder_claimed_at = NULL, reminder_claim_token = NULL, updated_at = now(), updated_by = $3, version = c.version + 1 WHERE c.id = $1 AND c.tenant_id = $2 AND c.deleted_at IS NULL AND c.next_action_status = 'pending' AND ($7::bigint IS NULL OR c.version = $7) {} RETURNING c.id",
        scope_filter("$4", "$5", "$6")
    );
    Ok(sqlx::query_scalar::<_, Uuid>(&sql)
        .bind(id)
        .bind(user.tenant_id)
        .bind(user.user_id)
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .bind(expected_version)
        .fetch_optional(&mut *conn)
        .await?)
}

/// 软删除当前用户可见的跟进记录。
pub async fn soft_delete(
    conn: &mut PgConnection,
    user: &CurrentUser,
    id: Uuid,
) -> Result<bool, AppError> {
    let sql = format!(
        "UPDATE crm.activity c SET deleted_at = now(), updated_at = now(), updated_by = $3, version = c.version + 1 WHERE c.id = $1 AND c.tenant_id = $2 AND c.deleted_at IS NULL {}",
        scope_filter("$4", "$5", "$6")
    );
    Ok(sqlx::query(&sql)
        .bind(id)
        .bind(user.tenant_id)
        .bind(user.user_id)
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .execute(&mut *conn)
        .await?
        .rows_affected()
        == 1)
}

/// 领取一批到期提醒，跨实例由 `FOR UPDATE SKIP LOCKED` 保证单次领取。
pub async fn claim_due(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    token: Uuid,
    limit: i64,
    advance_minutes: i64,
) -> Result<Vec<ReminderCandidate>, sqlx::Error> {
    let rows = sqlx::query_as::<_, ReminderCandidate>(
        "SELECT a.tenant_id, a.id AS activity_id, a.owner_id, a.customer_id, cu.name AS customer_name, a.subject, a.next_action_at FROM crm.activity a JOIN crm.customer cu ON cu.id = a.customer_id AND cu.tenant_id = a.tenant_id AND cu.deleted_at IS NULL WHERE a.tenant_id = $1 AND a.deleted_at IS NULL AND a.next_action_status = 'pending' AND a.next_action_at <= now() + make_interval(mins => $3::int) AND (a.reminder_sent_at IS NULL) AND (a.reminder_claimed_at IS NULL OR a.reminder_claimed_at < now() - interval '10 minutes') ORDER BY a.next_action_at, a.id FOR UPDATE OF a SKIP LOCKED LIMIT $2",
    )
    .bind(tenant_id)
    .bind(limit)
    .bind(advance_minutes as i32)
    .fetch_all(&mut *conn)
    .await?;
    for row in &rows {
        sqlx::query(
            "UPDATE crm.activity SET reminder_claimed_at = now(), reminder_claim_token = $2, updated_at = now() WHERE tenant_id = $1 AND id = $3",
        )
        .bind(tenant_id)
        .bind(token)
        .bind(row.activity_id)
        .execute(&mut *conn)
        .await?;
    }
    Ok(rows)
}

/// 标记提醒已成功入队。
pub async fn mark_reminder_sent(
    conn: &mut PgConnection,
    candidate: &ReminderCandidate,
    token: Uuid,
) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query(
        "UPDATE crm.activity SET reminder_sent_at = now(), reminder_claimed_at = NULL, reminder_claim_token = NULL, updated_at = now() WHERE tenant_id = $1 AND id = $2 AND reminder_claim_token = $3 AND deleted_at IS NULL",
    )
    .bind(candidate.tenant_id)
    .bind(candidate.activity_id)
    .bind(token)
    .execute(&mut *conn)
    .await?
    .rows_affected()
        == 1)
}

/// 清除失败提醒的领取状态，允许下一轮重试。
pub async fn release_reminder(
    conn: &mut PgConnection,
    candidate: &ReminderCandidate,
    token: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE crm.activity SET reminder_claimed_at = NULL, reminder_claim_token = NULL, updated_at = now() WHERE tenant_id = $1 AND id = $2 AND reminder_claim_token = $3",
    )
    .bind(candidate.tenant_id)
    .bind(candidate.activity_id)
    .bind(token)
    .execute(&mut *conn)
    .await?;
    Ok(())
}
