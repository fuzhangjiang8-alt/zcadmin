//! 小智控制台与固件直连接口。用户只提交意图，真实执行以设备回执为准。
use crate::realtime::Live;
use crate::{control, control_types::*, perm};
use axum::{http::HeaderMap, Extension};
use kernel::prelude::*;

/// 查看授权设备的实时状态、最近任务及可管理的固件。
#[utoipa::path(get,path="/api/iot/devices/{id}/console",tag="iot",
 params(("id"=Uuid,Path,description="设备编号")),
 responses((status=200,description="设备控制台",body=ApiResponse<DeviceConsole>),(status=403,description="权限不足"),(status=404,description="不可见")))]
pub(crate) async fn console_snapshot(
    user: CurrentUser,
    tx: TenantTx,
    Path(id): Path<Uuid>,
) -> ApiResult<DeviceConsole> {
    perm::require(&user, perm::DEVICE_LIST)?;
    control::console(tx, &user, id).await.map(ApiResponse::new)
}

/// 提交硬件、个性化或升级指令。按动作要求对应控制、定制或升级权限，继电器和升级需近期认证。
#[utoipa::path(post,path="/api/iot/devices/{id}/commands",tag="iot",
 params(("id"=Uuid,Path,description="设备编号")),request_body=DeviceAction,
 responses((status=200,description="任务编号",body=ApiResponse<Uuid>),(status=403,description="权限不足或需近期认证"),
 (status=404,description="不可见"),(status=409,description="离线、忙或不支持"),(status=422,description="参数无效")))]
pub(crate) async fn queue_command(
    State(s): State<AppState>,
    live: Option<Extension<Live>>,
    user: CurrentUser,
    tx: TenantTx,
    Path(id): Path<Uuid>,
    Json(a): Json<DeviceAction>,
) -> ApiResult<Uuid> {
    perm::require(&user, perm::DEVICE_LIST)?;
    let job = control::create(tx, &user, id, a).await?;
    if let Some(live) = live {
        live.changed(user.tenant_id, id, true);
    }
    audit(&s, &user, job, "iot.command.create").await;
    Ok(ApiResponse::new(job))
}

/// 审批语音申请或取消未领取任务，权限随目标动作复核。
#[utoipa::path(post,path="/api/iot/devices/{id}/commands/{job}/decision",tag="iot",
 params(("id"=Uuid,Path,description="设备编号"),("job"=Uuid,Path,description="指令编号"),("approve"=bool,Query,description="批准语音请求或取消任务")),
 responses((status=200,description="已处理"),(status=403,description="权限不足或需近期认证"),(status=404,description="不可见"),(status=409,description="状态变化")))]
pub(crate) async fn command_decision(
    State(s): State<AppState>,
    live: Option<Extension<Live>>,
    user: CurrentUser,
    tx: TenantTx,
    Path((id, job)): Path<(Uuid, Uuid)>,
    Query(q): Query<Decision>,
) -> ApiResult<()> {
    perm::require(&user, perm::DEVICE_LIST)?;
    control::decide(tx, &user, id, job, q.approve).await?;
    if let Some(live) = live {
        live.changed(user.tenant_id, id, q.approve);
    }
    audit(
        &s,
        &user,
        job,
        if q.approve {
            "iot.command.approve"
        } else {
            "iot.command.cancel"
        },
    )
    .await;
    Ok(ApiResponse::new(()))
}

/// 是否批准语音请求。
#[derive(Deserialize)]
pub(super) struct Decision {
    approve: bool,
}

/// 仅同名应用凭据和登记人可上报心跳、确认执行及领取任务，语音动作需人工审批。
#[utoipa::path(post,path="/api/iot/devices/{id}/sync",tag="iot",
 params(("id"=Uuid,Path,description="设备编号")),request_body=DevicePulse,
 responses((status=200,description="本轮指令，无任务时 data 为空",body=ApiResponse<Option<DeviceDelivery>>),
 (status=403,description="非授权设备"),(status=404,description="设备不可见或不匹配"),(status=409,description="任务冲突"),(status=422,description="心跳参数无效")))]
pub(crate) async fn device_sync(
    user: CurrentUser,
    tx: TenantTx,
    headers: HeaderMap,
    live: Option<Extension<Live>>,
    Path(id): Path<Uuid>,
    Json(p): Json<DevicePulse>,
) -> ApiResult<Option<DeviceDelivery>> {
    perm::require(&user, perm::DEVICE_LIST)?;
    perm::require(&user, perm::DEVICE_SYNC)?;
    let delivery = control::sync(tx, &user, id, &headers, p).await?;
    if let Some(live) = live {
        live.changed(user.tenant_id, id, false);
    }
    Ok(ApiResponse::new(delivery))
}

/// 登记目标设备的签名固件元数据，不接受下载地址。需要已登录会话及近期认证。
#[utoipa::path(post,path="/api/iot/devices/{id}/firmware",tag="iot",
 params(("id"=Uuid,Path,description="设备编号")),request_body=FirmwareManifest,
 responses((status=200,description="版本编号",body=ApiResponse<Uuid>),(status=403,description="权限不足或需近期认证"),
 (status=404,description="不可见"),(status=409,description="板型不符或版本重复"),(status=422,description="参数无效")))]
pub(crate) async fn register_firmware(
    State(s): State<AppState>,
    live: Option<Extension<Live>>,
    user: CurrentUser,
    tx: TenantTx,
    Path(id): Path<Uuid>,
    Json(m): Json<FirmwareManifest>,
) -> ApiResult<Uuid> {
    perm::require(&user, perm::DEVICE_LIST)?;
    perm::require(&user, perm::FIRMWARE_MANAGE)?;
    let release = control::register(tx, &user, id, m).await?;
    if let Some(live) = live {
        live.changed(user.tenant_id, id, false);
    }
    kernel::audit::record_user(
        &s.db,
        &user,
        "iot.firmware.register",
        "iot_firmware",
        Some(&release.to_string()),
        None,
    )
    .await;
    Ok(ApiResponse::new(release))
}

// 审计只记录指令标识，不保存应用密钥、语音或硬件原始响应。
async fn audit(s: &AppState, u: &CurrentUser, id: Uuid, action: &str) {
    kernel::audit::record_user(&s.db, u, action, "iot_command", Some(&id.to_string()), None).await;
}
