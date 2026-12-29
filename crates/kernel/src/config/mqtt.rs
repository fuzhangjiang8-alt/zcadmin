//! TLS 消息通知配置。凭据不允许写入 TOML，也不参与 Debug。
use serde::Deserialize;

/// 可选的消息发布与订阅配置。
#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MqttConfig {
    /// 是否连接 broker。
    pub enabled: bool,
    /// 由部署方提供的证书域名。
    pub host: String,
    /// TLS 监听端口。
    pub port: u16,
    /// 独立服务身份。
    #[serde(skip)]
    pub username: String,
    /// 独立口令，禁止复用会话及应用凭据。
    #[serde(skip)]
    pub password: String,
}

impl Default for MqttConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: String::new(),
            port: 8883,
            username: String::new(),
            password: String::new(),
        }
    }
}

impl std::fmt::Debug for MqttConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MqttConfig")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl MqttConfig {
    /// 仅允许主机名，禁止把 URI 或转义字符带到连接器。
    pub(super) fn validate(&self) -> anyhow::Result<()> {
        if !self.enabled {
            return Ok(());
        }
        anyhow::ensure!(
            self.port > 0
                && self.host.len() <= 253
                && self
                    .host
                    .split('.')
                    .all(|label| (1..=63).contains(&label.len())
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                        && label
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || c == b'-')),
            "检查 IOT_MQTT_HOST 和 IOT_MQTT_PORT"
        );
        for s in [&self.username, &self.password] {
            anyhow::ensure!(
                !s.trim().is_empty() && s.len() <= 256 && !s.chars().any(char::is_control),
                "检查 IOT_MQTT_USERNAME 和 IOT_MQTT_PASSWORD"
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn environment_only_credentials() {
        let mut config = crate::config::Config::default();
        config
            .apply_env_with(|k| {
                Ok(match k {
                    "IOT_MQTT_ENABLED" => Some("true".into()),
                    "IOT_MQTT_HOST" => Some("broker.example".into()),
                    "IOT_MQTT_USERNAME" => Some("service".into()),
                    "IOT_MQTT_PASSWORD" => Some("fixture".into()),
                    _ => None,
                })
            })
            .unwrap();
        assert!(config.plugins.mqtt.enabled);
        assert!(config.validate().is_ok());
        config.plugins.mqtt.port = 0;
        assert!(config.validate().is_err());
        assert!(toml::from_str::<MqttConfig>("password='forbidden'").is_err());
    }

    #[test]
    fn disabled_or_validated_and_redacted() {
        let mut m = MqttConfig::default();
        assert!(m.validate().is_ok());
        m.enabled = true;
        m.host = "broker.example".into();
        assert!(m.validate().is_err());
        m.username = "notify".into();
        m.password = "fixture-redaction".into();
        assert!(m.validate().is_ok());
        assert!(!format!("{m:?}").contains(&m.password));
        for host in ["", "a..b", "mqtt://host", "a:8883", "a/b", "host@other"] {
            m.host = host.into();
            assert!(m.validate().is_err());
        }
    }
}
