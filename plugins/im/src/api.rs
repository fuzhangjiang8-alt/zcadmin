//! HTTP 入口仅负责提取身份、声明权限与映射响应，事务交由服务层管理。
use crate::{model::*, perm, service};
use kernel::{audit::RequestOrigin, client_ip::ClientMeta, prelude::*};

/// 本人会话，查找新联系人另需发送权限。
#[utoipa::path(
    get, path = "/api/im/peers", tag = "im",
    params(ImFilter),
    responses(
        (status = 200, description = "本人会话，查找新联系人另需发送权限", body = ApiResponse<ImPeers>),
        (status = 403, description = "无功能权限"),
        (status = 422, description = "参数无效")
    )
)]
async fn im_peers(
    user: CurrentUser,
    tx: TenantTx,
    Query(q): Query<ImFilter>,
) -> ApiResult<ImPeers> {
    perm::require(&user, perm::MESSAGE_LIST)?;
    if q.directory.unwrap_or(false) && !user.has_permission(perm::MESSAGE_SEND) {
        return Err(AppError::Forbidden);
    }
    service::peers(tx, &user, q).await.map(ApiResponse::new)
}

/// 分页查看本人单聊消息。
#[utoipa::path(
    get, path = "/api/im/peers/{peer}/messages", tag = "im",
    params(("peer" = Uuid, Path, description = "对方账号 ID"), ImCursor),
    responses(
        (status = 200, description = "分页查看本人单聊消息", body = ApiResponse<DirectHistory>),
        (status = 403, description = "无功能权限"),
        (status = 404, description = "资源不存在或不可见"),
        (status = 422, description = "参数无效")
    )
)]
async fn direct_history(
    State(state): State<AppState>,
    user: CurrentUser,
    tx: TenantTx,
    Path(peer): Path<Uuid>,
    Query(q): Query<ImCursor>,
) -> ApiResult<DirectHistory> {
    perm::require(&user, perm::MESSAGE_LIST)?;
    service::history(tx, &user, peer, q, &state.crypto)
        .await
        .map(ApiResponse::new)
}

/// 发送单聊文本。
#[utoipa::path(
    post, path = "/api/im/peers/{peer}/messages", tag = "im",
    params(("peer" = Uuid, Path, description = "对方账号 ID")),
    request_body = SendDirect,
    responses(
        (status = 200, description = "发送单聊文本", body = ApiResponse<Uuid>),
        (status = 403, description = "无功能权限"),
        (status = 404, description = "资源不存在或不可见"),
        (status = 409, description = "重复请求冲突或状态已变更"),
        (status = 422, description = "参数无效")
    )
)]
async fn send_direct(
    State(state): State<AppState>,
    user: CurrentUser,
    client: ClientMeta,
    tx: TenantTx,
    Path(peer): Path<Uuid>,
    Json(input): Json<SendDirect>,
) -> ApiResult<Uuid> {
    perm::require(&user, perm::MESSAGE_LIST)?;
    perm::require(&user, perm::MESSAGE_SEND)?;
    let origin = RequestOrigin::from_client(&client, user.session_id.is_some());
    service::send(tx, &user, origin, peer, input, &state)
        .await
        .map(ApiResponse::new)
}

/// 标记本页指定消息已读。
#[utoipa::path(
    post, path = "/api/im/peers/{peer}/read", tag = "im",
    params(("peer" = Uuid, Path, description = "对方账号 ID")),
    request_body = MarkDirectRead,
    responses(
        (status = 200, description = "标记本页指定消息已读"),
        (status = 403, description = "无功能权限"),
        (status = 404, description = "资源不存在或不可见"),
        (status = 422, description = "参数无效")
    )
)]
async fn mark_direct_read(
    user: CurrentUser,
    tx: TenantTx,
    Path(peer): Path<Uuid>,
    Json(input): Json<MarkDirectRead>,
) -> ApiResult<()> {
    perm::require(&user, perm::MESSAGE_LIST)?;
    perm::require(&user, perm::MESSAGE_READ)?;
    service::mark(tx, &user, peer, input)
        .await
        .map(ApiResponse::new)
}

/// 两分钟内撤回本人发送的消息。
#[utoipa::path(
    post, path = "/api/im/messages/{id}/recall", tag = "im",
    params(("id" = Uuid, Path, description = "消息 ID")),
    responses(
        (status = 200, description = "撤回成功或已撤回"),
        (status = 403, description = "无功能权限"),
        (status = 404, description = "消息不存在或非本人发送"),
        (status = 409, description = "超过两分钟撤回时限")
    )
)]
async fn recall_direct(
    State(state): State<AppState>,
    user: CurrentUser,
    client: ClientMeta,
    tx: TenantTx,
    Path(id): Path<Uuid>,
) -> ApiResult<()> {
    perm::require(&user, perm::MESSAGE_LIST)?;
    perm::require(&user, perm::MESSAGE_RECALL)?;
    let origin = RequestOrigin::from_client(&client, user.session_id.is_some());
    service::recall(tx, &user, origin, id, &state)
        .await
        .map(ApiResponse::new)
}

/// 构建插件内相对路由，统一由内核挂载。
pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/messages/{id}/recall", post(recall_direct))
        .route("/peers", get(im_peers))
        .route(
            "/peers/{peer}/messages",
            get(direct_history).post(send_direct),
        )
        .route("/peers/{peer}/read", post(mark_direct_read))
}

/// 插件契约，由服务端统一合并。
#[derive(utoipa::OpenApi)]
#[openapi(
    paths(im_peers, direct_history, send_direct, mark_direct_read, recall_direct),
    components(schemas(
        ImPeer,
        ImPeers,
        DirectHistory,
        DirectMessage,
        SendDirect,
        MarkDirectRead
    ))
)]
pub(super) struct Api;
