//! 事务提交后的无业务载荷通知。断网、拥塞或重复到达都由原定时同步兜底。
use axum::Extension;
use kernel::{app::App, config::mqtt::MqttConfig, state::AppState};
use rumqttc::tokio_rustls::rustls::{crypto::aws_lc_rs, ClientConfig, RootCertStore};
use rumqttc::{AsyncClient, Event, EventLoop, Incoming, MqttOptions, QoS, Transport};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::sync::{broadcast, Semaphore};
use uuid::Uuid;

const CHANGES: &str = "zc/v1/changed/+/+";

#[derive(Clone)]
struct Broker {
    client: AsyncClient,
    ready: Arc<AtomicBool>,
    node: Uuid,
}

/// 仅在本进程传递租户和设备标识，浏览器只收到刷新信号。
#[derive(Clone)]
pub(crate) struct Live {
    pub(crate) changes: broadcast::Sender<(Uuid, Uuid)>,
    pub(crate) slots: Arc<Semaphore>,
    broker: Option<Broker>,
}

/// 为已装配的应用挂接通知层并托管 MQTT 任务。禁用插件则原样返回，TLS 配置错误中止启动。
pub fn attach(mut app: App) -> anyhow::Result<App> {
    let state = &app.state;
    if state
        .config
        .plugins
        .disabled
        .iter()
        .any(|id| id.trim().eq_ignore_ascii_case("iot"))
    {
        return Ok(app);
    }
    let mut live = Live::local();
    let cfg = &state.config.plugins.mqtt;
    if cfg.enabled {
        let (broker, events) = connect(cfg)?;
        state.register_job(tokio::spawn(pump(
            state.clone(),
            events,
            broker.clone(),
            live.changes.clone(),
        )));
        live.broker = Some(broker);
    }
    app.router = app.router.layer(Extension(live));
    Ok(app)
}

impl Live {
    /// 每个服务实例使用独立、有界的本地刷新通道。
    pub(crate) fn local() -> Self {
        Self {
            changes: broadcast::channel(512).0,
            slots: Arc::new(Semaphore::new(512)),
            broker: None,
        }
    }

    /// 事务成功后先提醒本机，然后尝试跨实例通知。设备提醒不包含可执行参数。
    pub(crate) fn changed(&self, tenant: Uuid, id: Uuid, wake: bool) {
        let _listeners = self.changes.send((tenant, id));
        if let Some(b) = &self.broker {
            if !b.ready.load(Ordering::Acquire) {
                return;
            }
            if wake {
                b.publish(wake_topic(id), b"sync");
            }
            b.publish(format!("zc/v1/changed/{tenant}/{id}"), b.node.as_bytes());
        }
    }
}

impl Broker {
    /// 只写有界队列，避免请求线程等待 broker 或对已提交指令返回假失败。
    fn publish(&self, topic: String, bytes: &[u8]) {
        if self
            .client
            .try_publish(topic, QoS::AtLeastOnce, false, bytes.to_vec())
            .is_err()
        {
            tracing::warn!("MQTT 通知队列繁忙，等待周期同步");
        }
    }
}

fn wake_topic(id: Uuid) -> String {
    format!("zc/v1/device/{id}/wake")
}

/// 只使用受信任的 TLS 根和显式加密提供程序，避免影响进程内现有 HTTP 客户端。
fn connect(cfg: &MqttConfig) -> anyhow::Result<(Broker, EventLoop)> {
    let node = Uuid::now_v7();
    let mut options = MqttOptions::new(format!("zc-server-{node}"), &cfg.host, cfg.port);
    let tls = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()?
        .with_root_certificates(RootCertStore::from_iter(
            webpki_roots::TLS_SERVER_ROOTS.iter().cloned(),
        ))
        .with_no_client_auth();
    options
        .set_transport(Transport::tls_with_config(tls.into()))
        .set_credentials(&cfg.username, &cfg.password)
        .set_keep_alive(Duration::from_secs(30))
        .set_clean_session(true)
        .set_max_packet_size(1024, 1024);
    let (client, mut events) = AsyncClient::new(options, 256);
    events.network_options.set_connection_timeout(5);
    Ok((
        Broker {
            client,
            node,
            ready: Arc::new(AtomicBool::new(false)),
        },
        events,
    ))
}

/// 每次连接重订阅。只接收其他实例发出的、格式完全匹配的刷新提示。
fn parse_change(topic: &str, payload: &[u8], node: Uuid) -> Option<(Uuid, Uuid)> {
    if Uuid::from_slice(payload).ok()? == node {
        return None;
    }
    let (t, d) = topic.strip_prefix("zc/v1/changed/")?.split_once('/')?;
    Some((Uuid::parse_str(t).ok()?, Uuid::parse_str(d).ok()?))
}

/// 断开时暂停发布，指数退避至 30 秒，停机信号可打断连接或退避。
async fn pump(
    state: AppState,
    mut events: EventLoop,
    b: Broker,
    changes: broadcast::Sender<(Uuid, Uuid)>,
) {
    let mut delay = 1;
    while !state.is_shutting_down() {
        let result = tokio::select! {
            _=state.shutdown_notify.notified()=>break,
            event=events.poll()=>event,
        };
        match result {
            Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                delay = 1;
                b.ready.store(true, Ordering::Release);
                if b.client.try_subscribe(CHANGES, QoS::AtLeastOnce).is_err() {
                    tracing::warn!("MQTT 跨实例订阅排队失败");
                }
            }
            Ok(Event::Incoming(Incoming::SubAck(ack))) => {
                if ack
                    .return_codes
                    .contains(&rumqttc::SubscribeReasonCode::Failure)
                {
                    tracing::warn!("MQTT 跨实例订阅被拒绝，请核对 ACL");
                }
            }
            Ok(Event::Incoming(Incoming::Publish(p))) if !p.retain => {
                if let Some(key) = parse_change(&p.topic, &p.payload, b.node) {
                    let _listeners = changes.send(key);
                }
            }
            Err(_) => {
                b.ready.store(false, Ordering::Release);
                tracing::warn!(delay, "MQTT 连接中断，保留 HTTPS 同步");
                tokio::select! {
                    _=state.shutdown_notify.notified()=>break,
                    _=tokio::time::sleep(Duration::from_secs(delay))=>{}
                }
                delay = (delay * 2).min(30);
            }
            _ => {}
        }
    }
    b.ready.store(false, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 检查真实 rumqttc 队列里的 QoS、主题及载荷，不建立外部连接。
    #[test]
    fn bounded_wake_and_refresh_only() {
        let cfg = MqttConfig {
            host: "broker.example".into(),
            ..Default::default()
        };
        let (b, mut events) = connect(&cfg).unwrap();
        assert!(matches!(events.mqtt_options.transport(), Transport::Tls(_)));
        let mut live = Live::local();
        let mut rx = live.changes.subscribe();
        live.broker = Some(b.clone());
        let (t, d) = (Uuid::now_v7(), Uuid::now_v7());
        live.changed(t, d, true);
        assert_eq!(rx.try_recv().unwrap(), (t, d));
        events.clean();
        assert!(events.pending.is_empty());
        b.ready.store(true, Ordering::Release);
        live.changed(t, d, true);
        live.changed(t, d, false);
        events.clean();
        assert_eq!(events.pending.len(), 3);
        for (i, packet) in events.pending.iter().enumerate() {
            let rumqttc::Request::Publish(p) = packet else {
                panic!("unexpected MQTT packet")
            };
            assert_eq!(p.qos, QoS::AtLeastOnce);
            assert!(!p.retain);
            if i == 0 {
                assert_eq!(p.topic, format!("zc/v1/device/{d}/wake"));
                assert_eq!(p.payload.as_ref(), b"sync");
            } else {
                assert_eq!(p.topic, format!("zc/v1/changed/{t}/{d}"));
                assert_eq!(p.payload.as_ref(), b.node.as_bytes());
            }
        }
    }

    #[test]
    fn exact_topic_and_no_echo() {
        let (t, d, n) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
        let topic = format!("zc/v1/changed/{t}/{d}");
        assert_eq!(parse_change(&topic, t.as_bytes(), n), Some((t, d)));
        assert_eq!(parse_change(&topic, n.as_bytes(), n), None);
        assert_eq!(parse_change(&topic, b"sync", n), None);
        assert_eq!(parse_change(&wake_topic(d), t.as_bytes(), n), None);
        assert_eq!(parse_change(&(topic + "/x"), t.as_bytes(), n), None);
    }
}
