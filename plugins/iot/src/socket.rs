//! 控制台只读 WebSocket。仅传刷新提示，所有数据和写权限仍由原 HTTP 路由验证。
use crate::{perm, realtime::Live, repository};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        FromRequestParts,
    },
    http::{header, HeaderMap, HeaderValue, Request},
    response::Response,
    Extension,
};
use kernel::prelude::*;
use std::sync::Arc;
use tokio::{
    sync::broadcast,
    time::{interval, timeout, Duration},
};

/// 浏览器要求同源 HTTPS 或显式 CORS 来源，原生客户端须带独立标识。
fn origin_allowed(h: &HeaderMap, allowed: &[String]) -> bool {
    let Some(origin) = h.get(header::ORIGIN) else {
        return h.get("x-zc-native").is_some_and(|s| s == "1");
    };
    let Ok(value) = origin.to_str() else {
        return false;
    };
    if !value.starts_with("https://") && !value.starts_with("http://") {
        return false;
    }
    allowed.iter().any(|a| a == value)
        || value
            .strip_prefix("https://")
            .is_some_and(|o| h.get(header::HOST).is_some_and(|host| host == o))
}

/// 订阅单设备变更信号，禁止应用凭据、跨站 Cookie 和超出数据范围的连接。
#[utoipa::path(get,path="/api/iot/devices/{id}/events",tag="iot",
 params(("id"=Uuid,Path,description="设备编号")),
 responses((status=101,description="WebSocket 升级，文本 changed 表示需重新读取控制台"),
 (status=400,description="需要 WebSocket 握手"),(status=403,description="无权限或来源不合法"),
 (status=404,description="不可见"),(status=503,description="通道不可用或已达容量")))]
pub(crate) async fn events(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
    live: Option<Extension<Live>>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> AppResult<Response> {
    perm::require(&user, perm::DEVICE_LIST)?;
    if user.session_id.is_none() || !origin_allowed(&headers, &state.config.server.cors_origins) {
        return Err(AppError::Forbidden);
    }
    let cookie = headers
        .get(header::COOKIE)
        .cloned()
        .ok_or(AppError::Forbidden)?;
    let Extension(live) = live.ok_or(AppError::Unavailable)?;
    let slot = Arc::clone(&live.slots)
        .try_acquire_owned()
        .map_err(|_| AppError::Unavailable)?;
    let rx = live.changes.subscribe();
    repository::device(&mut tx, &user, id, false).await?;
    tx.commit().await?;
    Ok(ws
        .max_message_size(128)
        .max_frame_size(128)
        .on_upgrade(move |socket| async move {
            let _slot = slot;
            listen(socket, rx, state, &user, id, cookie).await;
        }))
}

/// 重新校验会话和当前设备范围，发送消息前释放事务。断开或校验失败时终止订阅。
async fn visible(
    state: &AppState,
    initial: &CurrentUser,
    id: Uuid,
    cookie: &HeaderValue,
) -> AppResult<()> {
    let (mut parts, _) = Request::new(()).into_parts();
    parts.headers.insert(header::COOKIE, cookie.clone());
    let u = CurrentUser::from_request_parts(&mut parts, state).await?;
    if initial.session_id != u.session_id
        || initial.tenant_id != u.tenant_id
        || initial.user_id != u.user_id
    {
        return Err(AppError::Forbidden);
    }
    perm::require(&u, perm::DEVICE_LIST)?;
    let mut tx = TenantTx::begin(&state.db, u.tenant_id, u.user_id).await?;
    repository::device(&mut tx, &u, id, false).await?;
    tx.commit().await
}

/// 只允许协议级保活。慢客户端断开，由客户端重新拉取快照，避免积压历史。
async fn listen(
    mut socket: WebSocket,
    mut rx: broadcast::Receiver<(Uuid, Uuid)>,
    state: AppState,
    u: &CurrentUser,
    id: Uuid,
    cookie: HeaderValue,
) {
    let mut timer = interval(Duration::from_secs(25));
    timer.tick().await;
    let mut pending_ping = false;
    while !state.is_shutting_down() {
        let message = tokio::select! {
            _=state.shutdown_notify.notified()=>break,
            _=timer.tick()=>{
                if pending_ping {break;}
                pending_ping=true;
                Message::Ping(Default::default())
            },
            frame=socket.recv()=>match frame{
                Some(Ok(Message::Pong(_)))=>{pending_ping=false;continue;}
                Some(Ok(Message::Ping(_)))=>continue,
                _=>break,
            },
            changed=rx.recv()=>match changed{
                Ok(key) if key==(u.tenant_id,id)=>Message::Text("changed".into()),
                Ok(_)=>continue,
                Err(_)=>break,
            }
        };
        if visible(&state, u, id, &cookie).await.is_err()
            || !matches!(
                timeout(Duration::from_secs(3), socket.send(message)).await,
                Ok(Ok(()))
            )
        {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_cookie_origins() {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, "board.example".parse().unwrap());
        assert!(!origin_allowed(&h, &[]));
        h.insert("x-zc-native", "1".parse().unwrap());
        assert!(origin_allowed(&h, &[]));
        h.insert(header::ORIGIN, "https://other.example".parse().unwrap());
        assert!(!origin_allowed(&h, &["*".into()]));
        h.insert(header::ORIGIN, "https://board.example".parse().unwrap());
        assert!(origin_allowed(&h, &[]));
    }
}
