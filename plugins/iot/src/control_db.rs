//! 设备控制仓储。调用前必须通过设备数据范围校验，所有写入共用设备行锁。
use crate::control_types::*;
use kernel::prelude::*;
use sqlx::PgConnection;

/// 从设备心跳推导在线状态，绝不使用普通采样时间。
pub(super) async fn health(
    db: &mut PgConnection,
    u: &CurrentUser,
    id: Uuid,
) -> AppResult<DeviceHealth> {
    let offline_secs = kernel::config_catalog::get_i64(
        db,
        u.tenant_id,
        "iot.device.offline_seconds",
        180,
        30,
        3600,
    )
    .await? as i32;
    Ok(sqlx::query_as(
        "SELECT heartbeat_at,battery,rssi,board,firmware,capabilities,
        coalesce(heartbeat_at>now()-make_interval(secs => $3),false) AS online
        FROM iot.device WHERE tenant_id=$1 AND id=$2 AND deleted_at IS NULL",
    )
    .bind(u.tenant_id)
    .bind(id)
    .bind(offline_secs)
    .fetch_one(db)
    .await?)
}

/// 设备账号仅能更新本人已登记的唯一同名设备，已登记板型不可静默更换。
pub(super) async fn pulse(
    db: &mut PgConnection,
    u: &CurrentUser,
    id: Uuid,
    p: &DevicePulse,
) -> AppResult<()> {
    let affected=sqlx::query("UPDATE iot.device SET heartbeat_at=clock_timestamp(),battery=$4,rssi=$5,
        board=$6,firmware=$7,capabilities=$8,version=version+1
        WHERE tenant_id=$1 AND id=$2 AND owner_id=$3 AND (board IS NULL OR board=$6) AND deleted_at IS NULL")
        .bind(u.tenant_id).bind(id).bind(u.user_id).bind(p.battery).bind(p.rssi).bind(&p.board)
        .bind(&p.firmware).bind(&p.capabilities).execute(db).await?;
    if affected.rows_affected() != 1 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

/// 只有尚未发出的指令可以过期撤销，已发出的超时只能标记结果未知。
pub(super) async fn expire(db: &mut PgConnection, tenant: Uuid, id: Uuid) -> AppResult<()> {
    sqlx::query(include_str!("sql/expire.sql"))
        .bind(tenant)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

/// 最近任务，读操作按时钟投影过期状态，不产生写入。
pub(super) async fn jobs(
    db: &mut PgConnection,
    tenant: Uuid,
    id: Uuid,
) -> AppResult<Vec<DeviceJob>> {
    Ok(sqlx::query_as(include_str!("sql/jobs.sql"))
        .bind(tenant)
        .bind(id)
        .fetch_all(db)
        .await?)
}

/// 清单按登记倒序展示，限制单次返回。
pub(super) async fn releases(
    db: &mut PgConnection,
    tenant: Uuid,
    id: Uuid,
) -> AppResult<Vec<DeviceRelease>> {
    Ok(sqlx::query_as("SELECT id,board,target,digest FROM iot.firmware_release
        WHERE tenant_id=$1 AND device_id=$2 AND deleted_at IS NULL ORDER BY created_at DESC,id LIMIT 50")
        .bind(tenant).bind(id).fetch_all(db).await?)
}

/// 同设备、板型及版本不可替换制品。
pub(super) async fn register(
    db: &mut PgConnection,
    u: &CurrentUser,
    id: Uuid,
    m: &FirmwareManifest,
) -> AppResult<Uuid> {
    sqlx::query_scalar(
        "INSERT INTO iot.firmware_release(id,tenant_id,device_id,created_by,board,target,digest)
        SELECT $1,$2,id,$4,$5,$6,$7 FROM iot.device WHERE tenant_id=$2 AND id=$3 AND board=$5
        ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(u.tenant_id)
    .bind(id)
    .bind(u.user_id)
    .bind(&m.board)
    .bind(&m.target)
    .bind(&m.digest)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| AppError::Conflict("板型不匹配或版本已登记".into()))
}

/// 锁内检查旧请求，禁止同号覆盖其他内容。
pub(super) async fn previous(
    db: &mut PgConnection,
    u: &CurrentUser,
    id: Uuid,
    a: &DeviceAction,
    voice: bool,
) -> AppResult<Option<Uuid>> {
    let row: Option<(Uuid, bool)> = sqlx::query_as(
        "SELECT id,(created_by=$4 AND kind=$5 AND argument=$6 AND voice=$7)
        FROM iot.device_command WHERE tenant_id=$1 AND device_id=$2 AND request_id=$3",
    )
    .bind(u.tenant_id)
    .bind(id)
    .bind(a.request_id)
    .bind(u.user_id)
    .bind(&a.kind)
    .bind(&a.argument)
    .bind(voice)
    .fetch_optional(db)
    .await?;
    match row {
        Some((_, false)) => Err(AppError::Conflict("请求编号已用于其他指令".into())),
        _ => Ok(row.map(|v| v.0)),
    }
}

/// 仅在线且声明能力的设备接收任务，升级还须匹配本机清单并排除当前版本。
pub(super) async fn enqueue(
    db: &mut PgConnection,
    u: &CurrentUser,
    id: Uuid,
    a: &DeviceAction,
    voice: bool,
    release: Option<Uuid>,
) -> AppResult<Uuid> {
    sqlx::query_scalar(include_str!("sql/enqueue.sql"))
        .bind(Uuid::now_v7())
        .bind(u.tenant_id)
        .bind(id)
        .bind(u.user_id)
        .bind(a.request_id)
        .bind(&a.kind)
        .bind(&a.argument)
        .bind(voice)
        .bind(release)
        .fetch_optional(db)
        .await?
        .ok_or_else(|| AppError::Conflict("设备离线、能力或固件不匹配，或已有活动任务".into()))
}

/// 查找待处理指令的动作，供权限复核。
pub(super) async fn kind(db: &mut PgConnection, t: Uuid, id: Uuid, job: Uuid) -> AppResult<String> {
    sqlx::query_scalar("SELECT kind FROM iot.device_command WHERE tenant_id=$1 AND device_id=$2 AND id=$3 AND deleted_at IS NULL")
        .bind(t).bind(id).bind(job).fetch_optional(db).await?.ok_or(AppError::NotFound)
}

/// 审批语音申请或取消尚未领取的任务。
pub(super) async fn decide(
    db: &mut PgConnection,
    u: &CurrentUser,
    id: Uuid,
    job: Uuid,
    approve: bool,
) -> AppResult<()> {
    let r = sqlx::query(include_str!("sql/decision.sql"))
        .bind(u.tenant_id)
        .bind(id)
        .bind(job)
        .bind(u.user_id)
        .bind(approve)
        .execute(db)
        .await?;
    if r.rows_affected() != 1 {
        return Err(AppError::Conflict("任务已领取、已过期或设备离线".into()));
    }
    Ok(())
}

/// 原子领取后不重投，避免执行结果丢失造成重复操作。
pub(super) async fn claim(
    db: &mut PgConnection,
    t: Uuid,
    id: Uuid,
) -> AppResult<Option<DeviceDelivery>> {
    Ok(sqlx::query_as(include_str!("sql/claim.sql"))
        .bind(t)
        .bind(id)
        .fetch_optional(db)
        .await?)
}

/// 接收设备回执，升级成功必须同时上报目标版本。
pub(super) async fn finish(
    db: &mut PgConnection,
    t: Uuid,
    id: Uuid,
    r: &DeviceReceipt,
) -> AppResult<()> {
    let outcome = if r.success { "succeeded" } else { "failed" };
    let saved: Option<bool> = sqlx::query_scalar(include_str!("sql/finish.sql"))
        .bind(t)
        .bind(id)
        .bind(r.id)
        .bind(outcome)
        .bind(&r.result)
        .fetch_optional(db)
        .await?;
    if saved != Some(true) {
        return Err(AppError::Conflict(
            "任务未下发、回执冲突或版本不一致".into(),
        ));
    }
    Ok(())
}
