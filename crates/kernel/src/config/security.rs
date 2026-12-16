//! 生产环境安全基线校验：把「默认口令、明文数据库连接」这类低级但致命的错误
//! 挡在启动之前，而不是靠运维记得改。
//!
//! # 边界
//!
//! 只读配置、不访问网络/数据库；release 构建默认严格，debug 构建只告警（本地开发免配置）。
//! 通过 `SECURITY_ENFORCE`（true/false）可显式覆盖，用于在本地/CI 演练生产校验。
//!
//! # 校验项
//!
//! | 项 | 规则 |
//! |---|---|
//! | 初始管理员口令 | 不得等于内置默认值 `admin123456`，且满足强度策略 |
//! | 数据库口令 | 连接串口令不得是已知默认值（`zcadmin`、`zcadmin_app`） |
//! | 数据库传输加密 | 非本机地址必须 `sslmode=require/verify-ca/verify-full`；推荐 `verify-full` |
//! | 数据库账号 | 不得使用 `postgres` 超级用户（会绕过 RLS） |
//! | CORS | 不得含 `*` |

use super::Config;

/// 内置的已知弱口令，生产环境一律拒绝。
const KNOWN_WEAK_SECRETS: &[&str] = &[
    "admin123456",
    "zcadmin",
    "zcadmin_app",
    "postgres",
    "password",
];

/// 本机回环主机：连接不经网络，允许不加密。
fn is_loopback_host(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "::1" | "[::1]")
}

/// 从 `postgres://user:pass@host:port/db?query` 解析出的关键字段（不引入 URL 依赖）。
#[derive(Debug, PartialEq, Eq)]
pub(super) struct DbUrlParts {
    pub(super) user: String,
    pub(super) password: String,
    pub(super) host: String,
    pub(super) sslmode: Option<String>,
}

/// 解析连接串；格式异常返回 `None`（交给连接阶段报错，这里不重复校验语法）。
pub(super) fn parse_db_url(url: &str) -> Option<DbUrlParts> {
    let rest = url
        .strip_prefix("postgres://")
        .or_else(|| url.strip_prefix("postgresql://"))?;
    let (authority_and_path, query) = match rest.split_once('?') {
        Some((a, q)) => (a, Some(q)),
        None => (rest, None),
    };
    let authority = authority_and_path.split('/').next()?;
    let (userinfo, hostport) = authority.rsplit_once('@')?;
    let (user, password) = userinfo.split_once(':').unwrap_or((userinfo, ""));
    // IPv6 形如 [::1]:5432，其余取最后一个冒号前为主机名
    let host = if hostport.starts_with('[') {
        hostport.split(']').next().map(|h| format!("{h}]"))?
    } else {
        hostport
            .rsplit_once(':')
            .map_or(hostport, |(h, _)| h)
            .to_string()
    };
    let sslmode = query.and_then(|q| {
        q.split('&')
            .find_map(|kv| kv.strip_prefix("sslmode=").map(str::to_owned))
    });
    Some(DbUrlParts {
        user: user.to_string(),
        password: password.to_string(),
        host,
        sslmode,
    })
}

impl Config {
    /// 校验生产安全基线，返回全部违规项（而不是遇到第一项就退出，方便一次改完）。
    pub(super) fn security_violations(&self) -> Vec<String> {
        let mut problems = Vec::new();

        if KNOWN_WEAK_SECRETS.contains(&self.auth.dev_password.as_str()) {
            problems.push(
                "AUTH_DEV_PASSWORD 仍是内置默认/已知弱口令，必须通过环境变量设置强口令".into(),
            );
        } else if let Err(e) = crate::password::validate_strength(&self.auth.dev_password) {
            problems.push(format!("AUTH_DEV_PASSWORD 强度不足: {e}"));
        }

        match parse_db_url(&self.database.url) {
            Some(db) => {
                if KNOWN_WEAK_SECRETS.contains(&db.password.as_str()) || db.password.is_empty() {
                    problems.push("DATABASE_URL 使用了空口令或已知默认口令".into());
                }
                if db.user == "postgres" {
                    problems.push(
                        "DATABASE_URL 使用 postgres 超级用户：超级用户会绕过 RLS，必须改用 NOSUPERUSER/NOBYPASSRLS 的应用角色（见 ops/init-app-role.sql）".into(),
                    );
                }
                let encrypted = matches!(
                    db.sslmode.as_deref(),
                    Some("require" | "verify-ca" | "verify-full")
                );
                if !is_loopback_host(&db.host) && !encrypted {
                    problems.push(
                        "DATABASE_URL 指向非本机地址但未启用 TLS：请加 sslmode=verify-full（至少 require）".into(),
                    );
                }
            }
            None => problems.push("DATABASE_URL 无法解析，无法确认口令与 TLS 设置".into()),
        }

        if self.server.cors_origins.iter().any(|o| o.trim() == "*") {
            problems
                .push("server.cors_origins 不得包含 *（启用 Cookie 后必须是显式白名单）".into());
        }
        problems
    }

    /// 主密钥基线：生产必须通过 `ZCADMIN_MASTER_KEYS` 提供（读取器可注入，便于测试）。
    pub(super) fn master_key_violations(
        get: &impl Fn(&str) -> anyhow::Result<Option<String>>,
    ) -> Vec<String> {
        match get("ZCADMIN_MASTER_KEYS") {
            Ok(Some(v)) if !v.trim().is_empty() => {
                match crate::crypto::Crypto::from_config(Some(&v)) {
                    Ok(_) => Vec::new(),
                    Err(e) => vec![format!("ZCADMIN_MASTER_KEYS 无效: {e}")],
                }
            }
            _ => vec![
                "未设置 ZCADMIN_MASTER_KEYS：字段加密/文件加密将使用开发回退密钥，生产必须注入 32 字节主密钥（格式 版本:base64）".into(),
            ],
        }
    }

    /// 生产基线是否强制：release 默认强制，`SECURITY_ENFORCE` 可显式覆盖。
    pub(super) fn security_enforced(
        get: &impl Fn(&str) -> anyhow::Result<Option<String>>,
    ) -> anyhow::Result<bool> {
        match get("SECURITY_ENFORCE")?
            .as_deref()
            .map(|v| v.trim().to_ascii_lowercase())
        {
            Some(v) if matches!(v.as_str(), "1" | "true" | "yes") => Ok(true),
            Some(v) if matches!(v.as_str(), "0" | "false" | "no") => Ok(false),
            Some(_) => anyhow::bail!("环境变量 SECURITY_ENFORCE 必须是 true/false、1/0 或 yes/no"),
            None => Ok(!cfg!(debug_assertions)),
        }
    }

    /// 当前是否处于生产安全强制模式（供连接期角色实测复用同一判定）。
    pub fn is_security_enforced(&self) -> bool {
        Self::security_enforced(&|k| Ok(std::env::var(k).ok())).unwrap_or(false)
    }

    /// 执行基线校验：强制模式下有违规即拒绝启动，否则只告警。
    pub(super) fn enforce_security(
        &self,
        enforced: bool,
        extra: Vec<String>,
    ) -> anyhow::Result<()> {
        let mut problems = self.security_violations();
        problems.extend(extra);
        if problems.is_empty() {
            return Ok(());
        }
        if enforced {
            anyhow::bail!(
                "生产安全基线校验失败（设置 SECURITY_ENFORCE=false 可临时跳过，不建议）：\n  - {}",
                problems.join("\n  - ")
            );
        }
        for p in &problems {
            tracing::warn!("安全基线（开发模式仅告警）: {p}");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hardened() -> Config {
        let mut c = Config::default();
        c.auth.dev_password = "Str0ng-Init-Pass#2026".into();
        c.database.url =
            "postgres://zcadmin_app:Xk9v-2mQp@db.internal:5432/zcadmin?sslmode=verify-full".into();
        c
    }

    #[test]
    fn parses_url_parts() {
        let p = parse_db_url("postgres://u:p%40ss@db.example.com:5432/app?sslmode=require&x=1")
            .unwrap();
        assert_eq!(p.user, "u");
        assert_eq!(p.password, "p%40ss");
        assert_eq!(p.host, "db.example.com");
        assert_eq!(p.sslmode.as_deref(), Some("require"));
        assert!(parse_db_url("mysql://x").is_none());
    }

    #[test]
    fn hardened_config_passes() {
        assert!(hardened().security_violations().is_empty());
    }

    #[test]
    fn default_config_is_flagged() {
        let problems = Config::default().security_violations();
        assert!(
            problems.iter().any(|p| p.contains("AUTH_DEV_PASSWORD")),
            "{problems:?}"
        );
        assert!(
            problems.iter().any(|p| p.contains("默认口令")),
            "{problems:?}"
        );
    }

    #[test]
    fn remote_db_without_tls_is_flagged_but_loopback_is_not() {
        let mut c = hardened();
        c.database.url = "postgres://zcadmin_app:Xk9v-2mQp@db.internal:5432/zcadmin".into();
        assert!(c.security_violations().iter().any(|p| p.contains("TLS")));
        c.database.url = "postgres://zcadmin_app:Xk9v-2mQp@127.0.0.1:5432/zcadmin".into();
        assert!(c.security_violations().is_empty());
        c.database.url = "postgres://zcadmin_app:Xk9v-2mQp@[::1]:5432/zcadmin".into();
        assert!(c.security_violations().is_empty());
    }

    #[test]
    fn superuser_and_wildcard_cors_are_flagged() {
        let mut c = hardened();
        c.database.url = "postgres://postgres:Xk9v-2mQp@127.0.0.1:5432/zcadmin".into();
        c.server.cors_origins = vec!["*".into()];
        let problems = c.security_violations();
        assert!(problems.iter().any(|p| p.contains("超级用户")));
        assert!(problems.iter().any(|p| p.contains("cors_origins")));
    }

    #[test]
    fn enforcement_switch_is_parsed_strictly() {
        let get =
            |v: &'static str| move |k: &str| Ok((k == "SECURITY_ENFORCE").then(|| v.to_string()));
        assert!(Config::security_enforced(&get("true")).unwrap());
        assert!(!Config::security_enforced(&get("no")).unwrap());
        assert!(Config::security_enforced(&get("maybe")).is_err());
    }

    #[test]
    fn non_enforced_mode_only_warns() {
        assert!(Config::default().enforce_security(false, vec![]).is_ok());
        let err = Config::default()
            .enforce_security(true, vec![])
            .unwrap_err()
            .to_string();
        assert!(err.contains("生产安全基线校验失败"), "{err}");
    }

    #[test]
    fn master_key_is_required_and_validated() {
        let none = |_: &str| Ok(None);
        assert_eq!(Config::master_key_violations(&none).len(), 1);
        let blank = |_: &str| Ok(Some("  ".to_string()));
        assert_eq!(Config::master_key_violations(&blank).len(), 1);
        let bad = |_: &str| Ok(Some("1:short".to_string()));
        assert!(Config::master_key_violations(&bad)[0].contains("无效"));
        let key = format!("1:{}", "QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUE=");
        let good = move |_: &str| Ok(Some(key.clone()));
        assert!(Config::master_key_violations(&good).is_empty());
    }
}
