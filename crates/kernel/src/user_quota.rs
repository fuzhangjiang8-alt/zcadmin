//! 统一用户席位配额（P1-3）：建用户、批量导入、OIDC JIT 三条路径共用同一把锁。
//!
//! 语义与既有实现一致：`max_users = 0` 表示不限；计数为租户内未删除用户数。
//! 调用方须在写入新用户的同一事务内调用（先锁租户行，后计数，防并发击穿）。

use crate::error::AppError;
use uuid::Uuid;

/// 锁定租户行并校验席位：返回 `(已用, 上限)`（未限额时 `None`）。
pub async fn acquire_seat(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
) -> Result<Option<(i64, i32)>, AppError> {
    check_seats(conn, tenant_id, 1).await
}

/// 批量场景预检：再新增 `additional` 名是否超额（同事务锁租户行）。
pub async fn check_seats(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    additional: i64,
) -> Result<Option<(i64, i32)>, AppError> {
    let max_users: i32 =
        sqlx::query_scalar("SELECT max_users FROM sys.sys_tenant WHERE id = $1 FOR UPDATE")
            .bind(tenant_id)
            .fetch_one(&mut *conn)
            .await?;
    if max_users <= 0 {
        return Ok(None);
    }
    let used: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM sys.sys_user WHERE tenant_id = $1 AND deleted_at IS NULL",
    )
    .bind(tenant_id)
    .fetch_one(&mut *conn)
    .await?;
    if used + additional > i64::from(max_users) {
        return Err(AppError::Validation("租户用户数已达上限".into()));
    }
    Ok(Some((used, max_users)))
}
