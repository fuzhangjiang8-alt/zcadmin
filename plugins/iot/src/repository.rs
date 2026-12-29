//! 设备查询及写入：锁定归属范围内的设备，确保告警状态与读数原子提交。
use crate::model::*;
use kernel::prelude::*;
use sqlx::PgConnection;

// 列表与记录查询共用归属过滤；额外条件只来自代码常量。
fn selection() -> String {
    let scope = kernel::scope::condition("d", "$2", "$3", "$4");
    format!(
        "SELECT d.id,d.code,d.name,d.metric,d.unit,d.upper_limit,d.last_value,d.last_at,
       d.alarm_id,r.created_at AS raised_at,r.ack_at FROM iot.device d
       LEFT JOIN iot.reading r ON r.tenant_id=d.tenant_id AND r.device_id=d.id AND r.id=d.alarm_id
       WHERE d.tenant_id=$1 AND d.deleted_at IS NULL {scope}"
    )
}

/// 返回指定页和一条探测行，由业务层判定是否还有下一页。
pub(super) async fn list(
    db: &mut PgConnection,
    u: &CurrentUser,
    q: &DeviceFilter,
    offset: i32,
) -> AppResult<Vec<DeviceView>> {
    let sql = format!(
        "{} AND (NOT $5 OR d.alarm_id IS NOT NULL)
        AND ($6='' OR strpos(lower(d.name),lower($6))>0 OR strpos(lower(d.code),lower($6))>0)
        ORDER BY d.created_at DESC,d.id LIMIT 21 OFFSET $7",
        selection()
    );
    Ok(sqlx::query_as(&sql)
        .bind(u.tenant_id)
        .bind(&u.data_scope)
        .bind(u.user_id)
        .bind(u.dept_id)
        .bind(q.alarms.unwrap_or(false))
        .bind(q.q.as_deref().unwrap_or_default().trim())
        .bind(offset)
        .fetch_all(db)
        .await?)
}

/// 查找授权设备，写操作串行化，同租户越权与不存在均返回 404。
pub(super) async fn device(
    db: &mut PgConnection,
    u: &CurrentUser,
    id: Uuid,
    lock: bool,
) -> AppResult<DeviceView> {
    let suffix = if lock { " FOR UPDATE OF d" } else { "" };
    let sql = format!("{} AND d.id=$5{suffix}", selection());
    sqlx::query_as(&sql)
        .bind(u.tenant_id)
        .bind(&u.data_scope)
        .bind(u.user_id)
        .bind(u.dept_id)
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(AppError::NotFound)
}

/// 插入当前用户所属设备，租户内重复编码映射为业务冲突。
pub(super) async fn register(
    db: &mut PgConnection,
    u: &CurrentUser,
    d: &RegisterDevice,
) -> AppResult<Uuid> {
    sqlx::query_scalar(
        "INSERT INTO iot.device(id,tenant_id,created_by,owner_id,dept_id,
        code,name,metric,unit,upper_limit)
      VALUES ($1,$2,$3,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT(tenant_id,code) DO NOTHING RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(u.tenant_id)
    .bind(u.user_id)
    .bind(u.dept_id)
    .bind(d.code.trim().to_ascii_uppercase())
    .bind(d.name.trim())
    .bind(d.metric.trim())
    .bind(d.unit.trim())
    .bind(d.upper_limit)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| AppError::Conflict("设备编码已使用".into()))
}

/// 仅在已验证设备归属后查询最近 50 条。
pub(super) async fn history(
    db: &mut PgConnection,
    tenant: Uuid,
    id: Uuid,
) -> AppResult<Vec<ReadingView>> {
    Ok(sqlx::query_as(
        "SELECT id,value,event,created_at,ack_at FROM iot.reading
      WHERE tenant_id=$1 AND device_id=$2 AND deleted_at IS NULL
      ORDER BY created_at DESC,id DESC LIMIT 50",
    )
    .bind(tenant)
    .bind(id)
    .fetch_all(db)
    .await?)
}

/// 在设备行锁内查重，旧请求不得覆盖最新快照。
pub(super) async fn previous(
    db: &mut PgConnection,
    tenant: Uuid,
    id: Uuid,
    key: Uuid,
) -> AppResult<Option<(Uuid, f64, Uuid)>> {
    Ok(sqlx::query_as(
        "SELECT id,value,created_by FROM iot.reading
      WHERE tenant_id=$1 AND device_id=$2 AND request_id=$3",
    )
    .bind(tenant)
    .bind(id)
    .bind(key)
    .fetch_optional(db)
    .await?)
}

/// 先写历史再更新快照，沿用同一采样时间，失败由上层回滚。
pub(super) async fn record(
    db: &mut PgConnection,
    u: &CurrentUser,
    id: Uuid,
    r: &RecordReading,
    event: &str,
    alarm: Option<Uuid>,
    reading: Uuid,
) -> AppResult<()> {
    sqlx::query(
        "WITH sample AS (
        INSERT INTO iot.reading(id,tenant_id,device_id,created_by,request_id,value,event)
        VALUES ($1,$2,$3,$4,$5,$6,$7) RETURNING created_at)
        UPDATE iot.device SET last_at=sample.created_at,last_value=$6,alarm_id=$8,version=version+1
        FROM sample WHERE tenant_id=$2 AND id=$3",
    )
    .bind(reading)
    .bind(u.tenant_id)
    .bind(id)
    .bind(u.user_id)
    .bind(r.request_id)
    .bind(r.value)
    .bind(event)
    .bind(alarm)
    .execute(db)
    .await?;
    Ok(())
}

/// 仅写首次确认人和时间；返回是否实际变更，重复确认不改审计信息。
pub(super) async fn acknowledge(
    db: &mut PgConnection,
    u: &CurrentUser,
    id: Uuid,
    alarm: Uuid,
) -> AppResult<bool> {
    let result = sqlx::query(
        "UPDATE iot.reading SET ack_at=clock_timestamp(),ack_by=$1,version=version+1
        WHERE tenant_id=$2 AND device_id=$3 AND id=$4 AND ack_at IS NULL AND event='raised'",
    )
    .bind(u.user_id)
    .bind(u.tenant_id)
    .bind(id)
    .bind(alarm)
    .execute(db)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// 每次首次超限只返回一条；按设备查其后首个恢复事件，不受近期读数窗口限制。
pub(super) async fn alarms(
    db: &mut PgConnection,
    u: &CurrentUser,
    status: &str,
    offset: i32,
) -> AppResult<Vec<AlarmView>> {
    let scope = kernel::scope::condition("d", "$2", "$3", "$4");
    let sql = format!("SELECT r.id AS alarm_id,d.id AS device_id,d.name,d.code,d.metric,d.unit,
        d.upper_limit,r.value,r.created_at AS raised_at,r.ack_at,d.alarm_id IS NOT DISTINCT FROM r.id AS active,
        (SELECT c.created_at FROM iot.reading c WHERE c.tenant_id=r.tenant_id AND c.device_id=r.device_id
         AND c.deleted_at IS NULL AND c.event='cleared' AND (c.created_at,c.id)>(r.created_at,r.id)
         ORDER BY c.created_at,c.id LIMIT 1) AS cleared_at
        FROM iot.reading r JOIN iot.device d ON r.tenant_id=d.tenant_id AND r.device_id=d.id
        WHERE d.tenant_id=$1 AND d.deleted_at IS NULL AND r.event='raised' AND r.deleted_at IS NULL {scope}
        AND ($5='all' OR ($5='pending' AND d.alarm_id=r.id AND r.ack_at IS NULL)
        OR ($5='acknowledged' AND d.alarm_id=r.id AND r.ack_at IS NOT NULL)
        OR ($5='cleared' AND d.alarm_id IS DISTINCT FROM r.id))
        ORDER BY r.created_at DESC,r.id DESC LIMIT 21 OFFSET $6");
    Ok(sqlx::query_as(&sql)
        .bind(u.tenant_id)
        .bind(&u.data_scope)
        .bind(u.user_id)
        .bind(u.dept_id)
        .bind(status)
        .bind(offset)
        .fetch_all(db)
        .await?)
}
