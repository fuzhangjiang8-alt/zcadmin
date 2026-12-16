//! 接口限流配置（从 `config` 拆出，控制单文件行数，P1-4）。

use serde::Deserialize;

/// 接口限流配置（固定窗口，进程内计数）。
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RateLimitConfig {
    /// 登录接口每 IP 每分钟上限（企业 NAT 出口共用 IP，放宽到 120）。
    #[serde(default = "default_login_per_min")]
    pub login_per_min: u32,
    /// 登录接口每 (租户,用户名) 每分钟上限。
    #[serde(default = "default_login_account_per_min")]
    pub login_account_per_min: u32,
    /// 高成本接口每主体（会话/令牌指纹）每分钟上限；IP 维度为其 10 倍兜底。
    #[serde(default = "default_heavy_per_min")]
    pub heavy_per_min: u32,
}

fn default_login_per_min() -> u32 {
    120
}
fn default_login_account_per_min() -> u32 {
    10
}
fn default_heavy_per_min() -> u32 {
    30
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            login_per_min: default_login_per_min(),
            login_account_per_min: default_login_account_per_min(),
            heavy_per_min: default_heavy_per_min(),
        }
    }
}
