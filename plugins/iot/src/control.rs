//! 设备控制业务规则。设备只能同步本机，操作员审批与下发均要求交互会话。
use crate::{control_db as db, control_types::*, perm, repository};
use axum::http::{header, HeaderMap};
use kernel::prelude::*;
use sqlx::PgConnection;

const ACTIONS: [&str; 11] = [
    "light",
    "screen",
    "volume",
    "relay",
    "sensor",
    "boot_image",
    "logo",
    "expression",
    "wake_word",
    "persona",
    "ota",
];

fn valid_key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
        && !s.contains("..")
}

fn invalid() -> AppError {
    AppError::Validation("请核对设备标识、能力、参数或版本摘要".into())
}

/// 仅接受绝对值和固件内置资源标识，拒绝路径、脚本、任意地址和语音升级申请。
fn validate(a: &DeviceAction, voice: bool) -> AppResult<Option<Uuid>> {
    if a.request_id.is_nil() {
        return Err(invalid());
    }
    let s = a.argument.as_str();
    let ok = match a.kind.as_str() {
        "volume" | "screen" => s
            .parse::<u8>()
            .is_ok_and(|v| v <= 100 && v.to_string() == s),
        "light" | "relay" => matches!(s, "on" | "off"),
        "sensor" => valid_key(s),
        "boot_image" | "logo" | "expression" | "wake_word" | "persona" if !voice => valid_key(s),
        "ota" if !voice => return Uuid::parse_str(s).map(Some).map_err(|_| invalid()),
        _ => false,
    };
    if !ok {
        return Err(invalid());
    }
    Ok(None)
}

/// 每项动作独立校验，升级和继电器开启需要近期认证。
pub(super) fn authorize(u: &CurrentUser, kind: &str, activate: bool) -> AppResult<()> {
    if u.session_id.is_none() {
        return Err(AppError::Forbidden);
    }
    let required = match kind {
        "ota" => perm::FIRMWARE_MANAGE,
        "boot_image" | "logo" | "expression" | "wake_word" | "persona" => perm::DEVICE_CUSTOMIZE,
        "light" | "screen" | "volume" | "relay" | "sensor" => perm::DEVICE_CONTROL,
        _ => return Err(invalid()),
    };
    perm::require(u, required)?;
    if activate && matches!(kind, "ota" | "relay") {
        u.require_fresh_auth(900)?;
    }
    Ok(())
}

/// 获取设备健康、任务及当前身份可见的固件清单。
pub(super) async fn console(
    mut tx: TenantTx,
    u: &CurrentUser,
    id: Uuid,
) -> AppResult<DeviceConsole> {
    repository::device(&mut tx, u, id, false).await?;
    let health = db::health(&mut tx, u, id).await?;
    let jobs = db::jobs(&mut tx, u.tenant_id, id).await?;
    let releases = if u.has_permission(perm::FIRMWARE_MANAGE) {
        db::releases(&mut tx, u.tenant_id, id).await?
    } else {
        vec![]
    };
    tx.commit().await?;
    Ok(DeviceConsole {
        health,
        jobs,
        releases,
    })
}

/// 设备行锁保证同一时刻只有一个未决动作。
async fn queue(
    conn: &mut PgConnection,
    u: &CurrentUser,
    id: Uuid,
    a: &DeviceAction,
    voice: bool,
) -> AppResult<Uuid> {
    let release = validate(a, voice)?;
    if let Some(old) = db::previous(conn, u, id, a, voice).await? {
        return Ok(old);
    }
    db::enqueue(conn, u, id, a, voice, release).await
}

/// 申请操作，成功返回可追踪的任务号。
pub(super) async fn create(
    mut tx: TenantTx,
    u: &CurrentUser,
    id: Uuid,
    a: DeviceAction,
) -> AppResult<Uuid> {
    authorize(u, &a.kind, true)?;
    repository::device(&mut tx, u, id, true).await?;
    db::expire(&mut tx, u.tenant_id, id).await?;
    let job = queue(&mut tx, u, id, &a, false).await?;
    tx.commit().await?;
    Ok(job)
}

/// 只允许审核语音申请或取消尚未领取的动作，不承诺中止硬件执行。
pub(super) async fn decide(
    mut tx: TenantTx,
    u: &CurrentUser,
    id: Uuid,
    job: Uuid,
    approve: bool,
) -> AppResult<()> {
    repository::device(&mut tx, u, id, true).await?;
    let kind = db::kind(&mut tx, u.tenant_id, id, job).await?;
    authorize(u, &kind, approve)?;
    db::decide(&mut tx, u, id, job, approve).await?;
    tx.commit().await?;
    Ok(())
}

/// 已由内核验证 Bearer。额外要求应用身份与设备编码逐字绑定，不信任请求体里的设备声明。
fn app_code(headers: &HeaderMap) -> AppResult<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer zcapp."))
        .and_then(|s| s.split('.').nth(1))
        .filter(|s| !s.is_empty())
        .ok_or(AppError::Forbidden)
}

fn check_pulse(p: &DevicePulse) -> AppResult<()> {
    if !valid_key(&p.board)
        || !valid_key(&p.firmware)
        || p.battery.is_some_and(|v| !(0..=100).contains(&v))
        || p.rssi.is_some_and(|v| !(-127..=0).contains(&v))
        || p.capabilities.len() > ACTIONS.len()
        || p.capabilities
            .iter()
            .any(|k| !ACTIONS.contains(&k.as_str()))
        || p.receipt
            .as_ref()
            .and_then(|r| r.result.as_deref())
            .is_some_and(|s| {
                !(valid_key(s) || s.len() <= 32 && s.parse::<f64>().is_ok_and(f64::is_finite))
            })
    {
        return Err(invalid());
    }
    Ok(())
}

/// 在一个事务内更新状态、确认执行并领取下一任务。人工采样不进入本流程。
pub(super) async fn sync(
    mut tx: TenantTx,
    u: &CurrentUser,
    id: Uuid,
    headers: &HeaderMap,
    p: DevicePulse,
) -> AppResult<Option<DeviceDelivery>> {
    if u.session_id.is_some() {
        return Err(AppError::Forbidden);
    }
    let app = app_code(headers)?;
    check_pulse(&p)?;
    let device = repository::device(&mut tx, u, id, true).await?;
    if !device.code.eq_ignore_ascii_case(app) {
        return Err(AppError::NotFound);
    }
    db::pulse(&mut tx, u, id, &p).await?;
    db::expire(&mut tx, u.tenant_id, id).await?;
    if let Some(r) = p.receipt {
        db::finish(&mut tx, u.tenant_id, id, &r).await?;
    }
    if let Some(a) = p.voice {
        queue(&mut tx, u, id, &a, true).await?;
    }
    let delivery = db::claim(&mut tx, u.tenant_id, id).await?;
    tx.commit().await?;
    Ok(delivery)
}

/// 登记不可变的固件清单，仅接受板型和已签名制品的摘要。
pub(super) async fn register(
    mut tx: TenantTx,
    u: &CurrentUser,
    id: Uuid,
    m: FirmwareManifest,
) -> AppResult<Uuid> {
    authorize(u, "ota", true)?;
    if !valid_key(&m.board)
        || !valid_key(&m.target)
        || m.digest.len() != 64
        || !m
            .digest
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(invalid());
    }
    repository::device(&mut tx, u, id, true).await?;
    let release = db::register(&mut tx, u, id, &m).await?;
    tx.commit().await?;
    Ok(release)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_device_actions() {
        let cmd = |k: &str, v: &str| DeviceAction {
            request_id: Uuid::now_v7(),
            kind: k.into(),
            argument: v.into(),
        };
        assert!(validate(&cmd("volume", "100"), true).is_ok());
        assert!(validate(&cmd("volume", "101"), false).is_err());
        assert!(validate(&cmd("relay", "toggle"), false).is_err());
        assert!(validate(&cmd("logo", "../private"), false).is_err());
        assert!(validate(&cmd("logo", "default"), true).is_err());
        assert!(validate(&cmd("ota", &Uuid::now_v7().to_string()), true).is_err());
        assert!(validate(&cmd("ota", "https://example.invalid"), false).is_err());
    }
    #[test]
    fn machine_binding() {
        let mut h = HeaderMap::new();
        assert!(app_code(&h).is_err());
        h.insert(header::AUTHORIZATION, "Bearer pat.sample".parse().unwrap());
        assert!(app_code(&h).is_err());
        h.insert(
            header::AUTHORIZATION,
            "Bearer zcapp.tenant.board-1.sample".parse().unwrap(),
        );
        assert_eq!(app_code(&h).unwrap(), "board-1");
    }
}
