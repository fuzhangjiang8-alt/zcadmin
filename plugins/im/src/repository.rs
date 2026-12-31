//! 单聊数据访问。所有消息查询绑定当前租户及参与者，管理员不豁免。
use crate::model::*;
use kernel::prelude::*;
use sqlx::PgConnection;

// 只允许在本租户和数据范围内发现新联系人；同一条件也用于发起私聊。
fn directory_scope() -> String {
    kernel::scope::condition_with_owner("u.id", "u.dept_id", "$3", "$2", "$4")
}

/// 会话取本人双向索引，联系人模式仅查范围内在职账号。未读数只统计对方发给本人的消息。
pub(super) async fn peers(
    db: &mut PgConnection,
    u: &CurrentUser,
    q: &ImFilter,
    offset: i32,
    limit: i64,
) -> AppResult<Vec<ImPeer>> {
    let scope = directory_scope();
    let sql = format!("WITH participants AS (
        SELECT recipient_id AS peer,max(seq) AS latest FROM im.direct_message
        WHERE tenant_id=$1 AND created_by=$2 AND deleted_at IS NULL GROUP BY recipient_id
        UNION ALL
        SELECT created_by,max(seq) FROM im.direct_message
        WHERE tenant_id=$1 AND recipient_id=$2 AND deleted_at IS NULL GROUP BY created_by
    ), recent AS (SELECT peer,max(latest) AS latest FROM participants GROUP BY peer)
    SELECT u.id,COALESCE(NULLIF(u.display_name,''),u.username) AS name,u.username,
        u.status='active' AS active,m.created_at AS last_at,
        (SELECT count(*) FROM im.direct_message x WHERE x.tenant_id=$1 AND x.recipient_id=$2
        AND x.created_by=u.id AND x.deleted_at IS NULL AND x.read_at IS NULL AND x.recalled_at IS NULL) AS unread
    FROM sys.sys_user u LEFT JOIN recent r ON r.peer=u.id
    LEFT JOIN im.direct_message m ON m.tenant_id=$1 AND m.seq=r.latest
    WHERE u.tenant_id=$1 AND u.deleted_at IS NULL AND u.id<>$2
      AND (CASE WHEN $5 THEN (u.status='active' {scope}) ELSE r.peer IS NOT NULL END)
      AND ($6='' OR strpos(lower(u.username),lower($6))>0 OR strpos(lower(u.display_name),lower($6))>0)
      AND (NOT $8 OR EXISTS (SELECT 1 FROM im.direct_message z WHERE z.tenant_id=$1
        AND z.recipient_id=$2 AND z.created_by=u.id AND z.deleted_at IS NULL
        AND z.read_at IS NULL AND z.recalled_at IS NULL))
    ORDER BY r.latest DESC NULLS LAST,u.username,u.id LIMIT $9 OFFSET $7");
    Ok(sqlx::query_as(&sql)
        .bind(u.tenant_id)
        .bind(u.user_id)
        .bind(&u.data_scope)
        .bind(u.dept_id)
        .bind(q.directory.unwrap_or(false))
        .bind(q.q.as_deref().unwrap_or_default().trim())
        .bind(offset)
        .bind(q.unread_only.unwrap_or(false))
        .bind(limit)
        .fetch_all(db)
        .await?)
}

/// 校验参与关系或新联系人范围。停用用户仅可查看既有历史，不能向其发送。
pub(super) async fn check_peer(
    db: &mut PgConnection,
    u: &CurrentUser,
    peer: Uuid,
    sending: bool,
) -> AppResult<()> {
    let scope = directory_scope();
    let sql = format!("SELECT 1 FROM sys.sys_user u WHERE u.tenant_id=$1 AND u.id=$5 AND u.id<>$2
        AND u.deleted_at IS NULL AND (NOT $6 OR u.status='active') AND (
          ($7 AND u.status='active' {scope}) OR EXISTS (
            SELECT 1 FROM im.direct_message m WHERE m.tenant_id=$1 AND m.deleted_at IS NULL
            AND ((m.created_by=$2 AND m.recipient_id=$5) OR (m.created_by=$5 AND m.recipient_id=$2))))");
    sqlx::query(&sql)
        .bind(u.tenant_id)
        .bind(u.user_id)
        .bind(&u.data_scope)
        .bind(u.dept_id)
        .bind(peer)
        .bind(sending)
        .bind(u.has_permission(crate::perm::MESSAGE_SEND))
        .fetch_optional(db)
        .await?
        .ok_or(AppError::NotFound)?;
    Ok(())
}

/// 向前读取一页消息及一条探测行，永不包含其他双方的消息。
pub(super) async fn history(
    db: &mut PgConnection,
    u: &CurrentUser,
    peer: Uuid,
    before: i64,
    limit: i64,
) -> AppResult<Vec<Stored>> {
    Ok(sqlx::query_as(
        "SELECT id,seq,created_by,recipient_id,body_enc,created_at,read_at,recalled_at
      FROM im.direct_message WHERE tenant_id=$1 AND deleted_at IS NULL AND seq<$4
      AND ((created_by=$2 AND recipient_id=$3) OR (created_by=$3 AND recipient_id=$2))
      ORDER BY seq DESC LIMIT $5",
    )
    .bind(u.tenant_id)
    .bind(u.user_id)
    .bind(peer)
    .bind(before)
    .bind(limit)
    .fetch_all(db)
    .await?)
}

/// 按无向用户对串行分配序号，避免并发提交顺序和历史游标错位；幂等键由唯一约束兜底。
pub(super) async fn insert(
    db: &mut PgConnection,
    u: &CurrentUser,
    peer: Uuid,
    key: Uuid,
    id: Uuid,
    sealed: &str,
) -> AppResult<Option<Stored>> {
    let pair = format!(
        "im:{}:{}:{}",
        u.tenant_id,
        peer.min(u.user_id),
        peer.max(u.user_id)
    );
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(pair)
        .execute(&mut *db)
        .await?;
    let saved = sqlx::query(
        "INSERT INTO im.direct_message(id,tenant_id,created_by,recipient_id,client_id,body_enc)
        VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT(tenant_id,created_by,client_id) DO NOTHING",
    )
    .bind(id)
    .bind(u.tenant_id)
    .bind(u.user_id)
    .bind(peer)
    .bind(key)
    .bind(sealed)
    .execute(&mut *db)
    .await?;
    if saved.rows_affected() == 1 {
        return Ok(None);
    }
    let existing = sqlx::query_as(
        "SELECT id,seq,created_by,recipient_id,body_enc,created_at,read_at,recalled_at
        FROM im.direct_message WHERE tenant_id=$1 AND created_by=$2
        AND client_id=$3 AND deleted_at IS NULL",
    )
    .bind(u.tenant_id)
    .bind(u.user_id)
    .bind(key)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| AppError::Conflict("消息请求号已使用".into()))?;
    Ok(Some(existing))
}

/// 仅接收者可设置首次已读时间，忽略其他会话、已读或越权 ID，避免逐条泄露存在性。
pub(super) async fn mark(
    db: &mut PgConnection,
    u: &CurrentUser,
    peer: Uuid,
    ids: &[Uuid],
) -> AppResult<()> {
    sqlx::query(
        "UPDATE im.direct_message SET read_at=clock_timestamp(),version=version+1
      WHERE tenant_id=$1 AND recipient_id=$2 AND created_by=$3 AND id=ANY($4)
      AND deleted_at IS NULL AND read_at IS NULL AND recalled_at IS NULL",
    )
    .bind(u.tenant_id)
    .bind(u.user_id)
    .bind(peer)
    .bind(ids)
    .execute(db)
    .await?;
    Ok(())
}

/// 条件更新只允许原发送人在窗口内首次撤回，重试不重复记审计。
pub(super) async fn recall(db: &mut PgConnection, u: &CurrentUser, id: Uuid) -> AppResult<bool> {
    let changed = sqlx::query(
        "UPDATE im.direct_message SET recalled_at=clock_timestamp(),version=version+1
      WHERE tenant_id=$1 AND created_by=$2 AND id=$3 AND deleted_at IS NULL
      AND recalled_at IS NULL AND created_at>=clock_timestamp()-interval '120 seconds'",
    )
    .bind(u.tenant_id)
    .bind(u.user_id)
    .bind(id)
    .execute(&mut *db)
    .await?;
    if changed.rows_affected() == 1 {
        return Ok(true);
    }
    let recalled = sqlx::query_scalar(
        "SELECT recalled_at IS NOT NULL FROM im.direct_message
        WHERE tenant_id=$1 AND created_by=$2 AND id=$3 AND deleted_at IS NULL",
    )
    .bind(u.tenant_id)
    .bind(u.user_id)
    .bind(id)
    .fetch_optional(db)
    .await?;
    match recalled {
        Some(true) => Ok(false),
        Some(false) => Err(AppError::Conflict("消息已超过两分钟撤回时限".into())),
        None => Err(AppError::NotFound),
    }
}
