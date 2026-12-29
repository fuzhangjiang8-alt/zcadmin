//! HTTP 入口仅负责提取身份、声明权限与映射响应，事务交由服务层管理。
use crate::{console, control_types::*, model::*, perm, service, socket};
use kernel::{audit::RequestOrigin, client_ip::ClientMeta, prelude::*};

/// 筛选设备和活动告警。
#[utoipa::path(
    get, path = "/api/iot/devices", tag = "iot",
    params(DeviceFilter),
    responses(
        (status = 200, description = "筛选设备和活动告警", body = ApiResponse<DeviceList>),
        (status = 403, description = "无功能权限"),
        (status = 422, description = "参数无效")
    )
)]
async fn list_devices(
    user: CurrentUser,
    tx: TenantTx,
    Query(q): Query<DeviceFilter>,
) -> ApiResult<DeviceList> {
    perm::require(&user, perm::DEVICE_LIST)?;
    service::list(tx, &user, q).await.map(ApiResponse::new)
}

/// 登记监测设备。
#[utoipa::path(
    post, path = "/api/iot/devices", tag = "iot",
    request_body = RegisterDevice,
    responses(
        (status = 200, description = "登记监测设备", body = ApiResponse<Uuid>),
        (status = 403, description = "无功能权限"),
        (status = 404, description = "资源不存在或不可见"),
        (status = 409, description = "重复请求冲突或状态已变更"),
        (status = 422, description = "参数无效")
    )
)]
async fn register_device(
    State(state): State<AppState>,
    user: CurrentUser,
    client: ClientMeta,
    tx: TenantTx,
    Json(input): Json<RegisterDevice>,
) -> ApiResult<Uuid> {
    perm::require(&user, perm::DEVICE_LIST)?;
    perm::require(&user, perm::DEVICE_ADD)?;
    let origin = RequestOrigin::from_client(&client, user.session_id.is_some());
    service::register(tx, &user, origin, input, &state.db)
        .await
        .map(ApiResponse::new)
}

/// 最近 50 条读数及告警轨迹。
#[utoipa::path(
    get, path = "/api/iot/devices/{id}/readings", tag = "iot",
    params(("id" = Uuid, Path, description = "设备 ID")),
    responses(
        (status = 200, description = "最近 50 条读数及告警轨迹", body = ApiResponse<Vec<ReadingView>>),
        (status = 403, description = "无功能权限"),
        (status = 404, description = "资源不存在或不可见")
    )
)]
async fn device_readings(
    user: CurrentUser,
    tx: TenantTx,
    Path(id): Path<Uuid>,
) -> ApiResult<Vec<ReadingView>> {
    perm::require(&user, perm::DEVICE_LIST)?;
    service::history(tx, &user, id).await.map(ApiResponse::new)
}

/// 幂等录入设备读数。
#[utoipa::path(
    post, path = "/api/iot/devices/{id}/readings", tag = "iot",
    params(("id" = Uuid, Path, description = "设备 ID")),
    request_body = RecordReading,
    responses(
        (status = 200, description = "幂等录入设备读数", body = ApiResponse<Uuid>),
        (status = 403, description = "无功能权限"),
        (status = 404, description = "资源不存在或不可见"),
        (status = 409, description = "重复请求冲突或状态已变更"),
        (status = 422, description = "参数无效")
    )
)]
async fn record_reading(
    State(state): State<AppState>,
    user: CurrentUser,
    client: ClientMeta,
    tx: TenantTx,
    Path(id): Path<Uuid>,
    Json(input): Json<RecordReading>,
) -> ApiResult<Uuid> {
    perm::require(&user, perm::DEVICE_LIST)?;
    perm::require(&user, perm::READING_ADD)?;
    let origin = RequestOrigin::from_client(&client, user.session_id.is_some());
    service::record(tx, &user, origin, id, input, &state.db)
        .await
        .map(ApiResponse::new)
}

/// 确认当前告警。
#[utoipa::path(
    post, path = "/api/iot/devices/{id}/alarms/{alarm}/ack", tag = "iot",
    params(("id" = Uuid, Path, description = "设备 ID"), ("alarm" = Uuid, Path, description = "告警 ID")),
    responses(
        (status = 200, description = "确认当前告警"),
        (status = 403, description = "无功能权限"),
        (status = 404, description = "资源不存在或不可见"),
        (status = 409, description = "重复请求冲突或状态已变更")
    )
)]
async fn ack_alarm(
    State(state): State<AppState>,
    user: CurrentUser,
    client: ClientMeta,
    tx: TenantTx,
    Path((id, alarm)): Path<(Uuid, Uuid)>,
) -> ApiResult<()> {
    perm::require(&user, perm::DEVICE_LIST)?;
    perm::require(&user, perm::ALARM_ACK)?;
    let origin = RequestOrigin::from_client(&client, user.session_id.is_some());
    service::ack(tx, &user, origin, id, alarm, &state.db)
        .await
        .map(ApiResponse::new)
}

/// 查看授权设备的当前和历史告警。
#[utoipa::path(
    get, path = "/api/iot/alarms", tag = "iot", params(AlarmFilter),
    responses(
        (status = 200, description = "分页告警及确认、恢复时间", body = ApiResponse<AlarmPage>),
        (status = 403, description = "无功能权限"),
        (status = 422, description = "页码或状态无效")
    )
)]
async fn list_alarms(
    user: CurrentUser,
    tx: TenantTx,
    Query(q): Query<AlarmFilter>,
) -> ApiResult<AlarmPage> {
    perm::require(&user, perm::DEVICE_LIST)?;
    service::alarms(tx, &user, q).await.map(ApiResponse::new)
}

/// 构建插件内相对路由，统一由内核挂载。
pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/alarms", get(list_alarms))
        .route("/devices/{id}/console", get(console::console_snapshot))
        .route("/devices/{id}/events", get(socket::events))
        .route("/devices/{id}/commands", post(console::queue_command))
        .route(
            "/devices/{id}/commands/{job}/decision",
            post(console::command_decision),
        )
        .route("/devices/{id}/sync", post(console::device_sync))
        .route("/devices/{id}/firmware", post(console::register_firmware))
        .route("/devices", get(list_devices).post(register_device))
        .route(
            "/devices/{id}/readings",
            get(device_readings).post(record_reading),
        )
        .route("/devices/{id}/alarms/{alarm}/ack", post(ack_alarm))
}

/// 插件契约，由服务端统一合并。
#[derive(utoipa::OpenApi)]
#[openapi(
    paths(
        socket::events,
        console::console_snapshot,
        console::queue_command,
        console::command_decision,
        console::device_sync,
        console::register_firmware,
        list_alarms,
        list_devices,
        register_device,
        device_readings,
        record_reading,
        ack_alarm
    ),
    components(schemas(
        DevicePulse,
        DeviceReceipt,
        DeviceAction,
        DeviceDelivery,
        DeviceRelease,
        DeviceConsole,
        DeviceHealth,
        DeviceJob,
        FirmwareManifest,
        AlarmView,
        AlarmPage,
        DeviceList,
        DeviceView,
        RegisterDevice,
        RecordReading,
        ReadingView
    ))
)]
pub(super) struct Api;
