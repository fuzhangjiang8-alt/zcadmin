//! 运维手工录入：每台设备同时最多一个未恢复告警，确认不等同于恢复。
use crate::{model::*, repository as repo};
use kernel::{audit::RequestOrigin, prelude::*};

// 拒绝空白、控制字符和过长字段，数值在数据库约束范围内。
fn valid(s: &str, n: usize) -> bool {
    !s.trim().is_empty() && s.trim().chars().count() <= n && !s.chars().any(char::is_control)
}

// 同时拒绝 NaN 和无限值，避免比较时错误恢复。
fn check_number(x: f64) -> AppResult<()> {
    if !(-1e12..=1e12).contains(&x) {
        return Err(AppError::Validation("读数或上限超出范围".into()));
    }
    Ok(())
}

/// 返回授权设备，校验分页上界后再查询。
pub(super) async fn list(
    mut tx: TenantTx,
    u: &CurrentUser,
    q: DeviceFilter,
) -> AppResult<DeviceList> {
    let page = q.page.unwrap_or(1);
    if !(1..=5000).contains(&page) || q.q.as_ref().is_some_and(|s| s.chars().count() > 80) {
        return Err(AppError::Validation("无效页码或搜索词".into()));
    }
    let mut items = repo::list(&mut tx, u, &q, (page - 1) * 20).await?;
    tx.commit().await?;
    let has_next = items.len() > 20;
    items.truncate(20);
    Ok(DeviceList { items, has_next })
}

/// 验证编码与指标后登记，若登记后对本人不可见则回滚。
pub(super) async fn register(
    mut tx: TenantTx,
    u: &CurrentUser,
    origin: RequestOrigin,
    d: RegisterDevice,
    pool: &PgPool,
) -> AppResult<Uuid> {
    if !valid(&d.code, 40)
        || !d
            .code
            .trim()
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        || !valid(&d.name, 80)
        || !valid(&d.metric, 40)
        || !valid(&d.unit, 16)
    {
        return Err(AppError::Validation(
            "检查设备编码、名称、指标和单位".into(),
        ));
    }
    check_number(d.upper_limit)?;
    let id = repo::register(&mut tx, u, &d).await?;
    repo::device(&mut tx, u, id, false).await?;
    tx.commit().await?;
    kernel::audit::record_user(
        pool,
        u,
        "iot.device.create",
        "iot_device",
        Some(&id.to_string()),
        Some(origin.detail()),
    )
    .await;
    Ok(id)
}

/// 先校验设备范围，避免通过历史旁路访问。
pub(super) async fn history(
    mut tx: TenantTx,
    u: &CurrentUser,
    id: Uuid,
) -> AppResult<Vec<ReadingView>> {
    repo::device(&mut tx, u, id, false).await?;
    let rows = repo::history(&mut tx, u.tenant_id, id).await?;
    tx.commit().await?;
    Ok(rows)
}

// 首次超限才创建新告警，连续超限保留确认，回到边界即恢复。
fn transition(active: Option<Uuid>, high: bool, new: Uuid) -> (&'static str, Option<Uuid>) {
    match (active, high) {
        (None, true) => ("raised", Some(new)),
        (Some(_), true) => ("high", active),
        (Some(_), false) => ("cleared", None),
        (None, false) => ("normal", None),
    }
}

/// 行锁内防重并提交读数；同号不同用户或内容返回冲突。
pub(super) async fn record(
    mut tx: TenantTx,
    u: &CurrentUser,
    origin: RequestOrigin,
    id: Uuid,
    r: RecordReading,
    pool: &PgPool,
) -> AppResult<Uuid> {
    check_number(r.value)?;
    let device = repo::device(&mut tx, u, id, true).await?;
    if let Some((old, value, by)) = repo::previous(&mut tx, u.tenant_id, id, r.request_id).await? {
        if value != r.value || by != u.user_id {
            return Err(AppError::Conflict("录入请求号已使用".into()));
        }
        tx.commit().await?;
        return Ok(old);
    }
    let reading = Uuid::now_v7();
    let (event, alarm) = transition(device.alarm_id, r.value > device.upper_limit, reading);
    repo::record(&mut tx, u, id, &r, event, alarm, reading).await?;
    tx.commit().await?;
    kernel::audit::record_user(
        pool,
        u,
        "iot.reading.add",
        "iot_reading",
        Some(&reading.to_string()),
        Some(origin.detail()),
    )
    .await;
    Ok(reading)
}

/// 只确认客户端实际看到的告警，避免历史页面误确认下一轮。
pub(super) async fn ack(
    mut tx: TenantTx,
    u: &CurrentUser,
    origin: RequestOrigin,
    id: Uuid,
    alarm: Uuid,
    pool: &PgPool,
) -> AppResult<()> {
    let device = repo::device(&mut tx, u, id, true).await?;
    if device.alarm_id != Some(alarm) {
        return Err(AppError::Conflict("告警已恢复或变更，请刷新".into()));
    }
    let changed = repo::acknowledge(&mut tx, u, id, alarm).await?;
    tx.commit().await?;
    if changed {
        kernel::audit::record_user(
            pool,
            u,
            "iot.alarm.ack",
            "iot_reading",
            Some(&alarm.to_string()),
            Some(origin.detail()),
        )
        .await;
    }
    Ok(())
}

/// 分页读取告警；非法状态不能静默扩大为全部。
pub(super) async fn alarms(
    mut tx: TenantTx,
    u: &CurrentUser,
    q: AlarmFilter,
) -> AppResult<AlarmPage> {
    let page = q.page.unwrap_or(1);
    let status = q.status.as_deref().unwrap_or("all");
    if !(1..=5000).contains(&page)
        || !matches!(status, "all" | "pending" | "acknowledged" | "cleared")
    {
        return Err(AppError::Validation("无效页码或告警状态".into()));
    }
    let mut items = repo::alarms(&mut tx, u, status, (page - 1) * 20).await?;
    tx.commit().await?;
    let has_next = items.len() > 20;
    items.truncate(20);
    Ok(AlarmPage { items, has_next })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn alarm_cycle() {
        let first = Uuid::now_v7();
        let next = Uuid::now_v7();
        assert_eq!(transition(None, true, first), ("raised", Some(first)));
        assert_eq!(transition(Some(first), true, next), ("high", Some(first)));
        assert_eq!(transition(Some(first), false, next), ("cleared", None));
        assert_eq!(transition(None, false, next), ("normal", None));
        assert!(check_number(f64::NAN).is_err());
    }
}
