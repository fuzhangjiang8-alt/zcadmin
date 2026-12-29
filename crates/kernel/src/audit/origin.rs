//! 审计操作来源：只记白名单类别，不复制请求头、业务内容或设备指纹。
//! 当前请求与登录时的 UA 可能不同；不作为认证、权限或风险判定的依据。

use crate::client_ip::ClientMeta;

/// 当前请求的声明渠道；令牌调用不按浏览器 UA 归类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestOrigin(&'static str);

impl RequestOrigin {
    /// 从本次请求元数据和是否有会话判断渠道；未知客户端返回 unknown。
    pub fn from_client(client: &ClientMeta, has_session: bool) -> Self {
        if !has_session {
            return Self("api");
        }
        let ua = client
            .user_agent
            .as_deref()
            .map(str::trim)
            .unwrap_or_default();
        Self(match ua {
            "ZcMobile/1 (Android)" | "ZcMobile/1 (iOS)" => "mobile",
            "ZcDesktop/1 (Windows)" | "ZcDesktop/1 (macOS)" | "ZcDesktop/1 (Linux)" => "desktop",
            s if s.starts_with("Mozilla/")
                && ["Chrome/", "Firefox/", "Safari/", "FxiOS/", "CriOS/"]
                    .iter()
                    .any(|token| s.contains(token)) =>
            {
                "browser"
            }
            _ => "unknown",
        })
    }

    /// 返回可交给标准审计记录器的最小摘要；历史无字段与当前无法识别分开。
    pub fn detail(self) -> serde_json::Value {
        serde_json::json!({"requestOrigin": self.0})
    }

    /// 仅允许使用已定义的来源枚举过滤，防止错误输入被当成无筛选。
    pub(crate) fn valid_filter(value: &str) -> bool {
        matches!(
            value,
            "mobile" | "desktop" | "browser" | "api" | "unknown" | "unrecorded"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_current_request_without_recording_raw_ua() {
        for (ua, expected) in [
            ("ZcMobile/1 (Android)", "mobile"),
            ("ZcMobile/1 (iOS)", "mobile"),
            ("ZcDesktop/1 (Windows)", "desktop"),
            ("ZcDesktop/1 (macOS)", "desktop"),
            ("Mozilla/5.0 (Android) Chrome/122.0", "browser"),
            ("ZcMobile/1 (Windows)", "unknown"),
            ("Dart/3.5 (dart:io)", "unknown"),
            ("", "unknown"),
        ] {
            let client = ClientMeta {
                user_agent: Some(ua.into()),
                ip: None,
            };
            let origin = RequestOrigin::from_client(&client, true);
            assert_eq!(
                origin.detail(),
                serde_json::json!({"requestOrigin": expected})
            );
            assert!(RequestOrigin::valid_filter(expected));
            assert_eq!(RequestOrigin::from_client(&client, false).0, "api");
        }
        assert!(RequestOrigin::valid_filter("unrecorded"));
        assert!(!RequestOrigin::valid_filter("all"));
    }
}
