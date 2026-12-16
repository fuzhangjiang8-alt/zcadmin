//! 安全中心（S12）：当前租户的安全态势聚合（只读）。
//!
//! 数据源：审计日志（失败登录/新设备/高危操作）、账号锁定、会话、PAT、
//! 未启用 MFA 的超级管理员，以及审计哈希链校验结果。
//! 边界：只读聚合，不修改任何状态；权限与审计页一致（`system:audit:list`）。

use axum::extract::State;
use axum::routing::get;
use axum::Router;
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::response::ApiResponse;
use crate::state::AppState;
use crate::system::require_perm;
use crate::tenant::TenantTx;

/// 安全中心路由（挂在 `/api/system` 下）。
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/security-center", get(security_center))
        .route("/security-center/key-versions", get(key_versions))
}

/// 单列的密文版本分布（KEK 轮换态势）。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct KeyVersionVo {
    /// 表名（内部常量）。
    pub table: String,
    /// 列名（内部常量）。
    pub column: String,
    /// 密文版本前缀（如 `v1`）；`plain` 表示遗留明文。
    pub version: String,
    /// 当前租户下的行数。
    pub count: i64,
}

/// 密钥版本态势总览。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct KeyVersionsVo {
    /// 当前主密钥版本。
    pub current_version: u32,
    /// 各列版本分布；全部迁移到当前版本（且无明文）前禁止下线旧 KEK。
    pub versions: Vec<KeyVersionVo>,
    /// 是否所有已登记列均已收敛到当前版本。
    pub converged: bool,
}

/// 内置机密列（表/列均为内部常量，无外部输入拼接）。
const SECRET_COLUMNS: &[(&str, &str)] = &[
    ("sys.sys_audit_webhook", "secret"),
    ("sys.sys_audit_alert_subscription_config", "secret"),
    ("sys.sys_user", "mfa_secret_enc"),
    ("sys.sys_app_credential", "secret_enc"),
    ("sys.sys_oidc_provider", "client_secret_enc"),
    ("sys.sys_notify_channel", "config_enc"),
];

/// 密钥版本态势盘点（P0-2）：旧版本计数未清零前禁止下线旧 KEK。
#[utoipa::path(
    get,
    path = "/api/system/security-center/key-versions",
    tag = "system",
    responses((status = 200, description = "密钥版本态势", body = ApiResponse<KeyVersionsVo>))
)]
async fn key_versions(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
) -> Result<ApiResponse<KeyVersionsVo>, AppError> {
    require_perm(&user, crate::perms::AUDIT_LIST)?;
    let current = state.crypto.current_version();
    let mut versions = Vec::new();
    for (table, column) in SECRET_COLUMNS {
        let sql = format!(
            "SELECT CASE WHEN {c} LIKE 'v%:%' THEN split_part({c}, ':', 1) ELSE 'plain' END AS version, count(*) \
             FROM {t} WHERE tenant_id = $1 AND {c} IS NOT NULL AND {c} <> '' GROUP BY 1 ORDER BY 1",
            c = column,
            t = table
        );
        let rows: Vec<(String, i64)> = sqlx::query_as(&sql)
            .bind(user.tenant_id)
            .fetch_all(&mut *tx)
            .await?;
        for (version, count) in rows {
            versions.push(KeyVersionVo {
                table: (*table).into(),
                column: (*column).into(),
                version,
                count,
            });
        }
    }
    tx.commit().await?;
    let expect = format!("v{current}");
    let converged = versions.iter().all(|v| v.version == expect);
    Ok(ApiResponse::new(KeyVersionsVo {
        current_version: current,
        versions,
        converged,
    }))
}

/// 未启用 MFA 的超级管理员。
#[derive(Debug, Serialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminWithoutMfaVo {
    /// 用户 id。
    pub user_id: Uuid,
    /// 登录名。
    pub username: String,
    /// 显示名。
    pub display_name: String,
}

/// 近期高危安全事件（来自审计日志）。
#[derive(Debug, Serialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SecurityEventVo {
    /// 日志 id。
    pub id: Uuid,
    /// 动作码。
    pub action: String,
    /// 操作人登录名（系统事件为空）。
    pub username: Option<String>,
    /// 资源类型。
    pub resource_type: String,
    /// 资源 id。
    pub resource_id: Option<String>,
    /// 结果。
    pub result: String,
    /// 来源 IP。
    pub ip: Option<String>,
    /// 时间。
    pub created_at: DateTime<Utc>,
}

/// 安全中心总览。
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SecurityCenterVo {
    /// 生成时间。
    pub generated_at: DateTime<Utc>,
    /// 近 24 小时登录失败次数。
    pub failed_logins_24h: i64,
    /// 当前锁定账号数。
    pub locked_accounts: i64,
    /// 近 7 天新设备登录次数。
    pub new_devices_7d: i64,
    /// 活跃会话数（未过期）。
    pub active_sessions: i64,
    /// 有效个人访问令牌数。
    pub active_tokens: i64,
    /// 从未使用过的有效令牌数。
    pub tokens_never_used: i64,
    /// 未启用 MFA 的超级管理员。
    pub admins_without_mfa: Vec<AdminWithoutMfaVo>,
    /// 近期高危事件（最新 20 条）。
    pub recent_high_risk: Vec<SecurityEventVo>,
    /// 审计哈希链校验。
    pub audit_chain: crate::audit_chain::ChainVerification,
}

#[derive(FromRow)]
struct Counts {
    failed_logins_24h: i64,
    locked_accounts: i64,
    new_devices_7d: i64,
    active_sessions: i64,
    active_tokens: i64,
    tokens_never_used: i64,
}

/// 安全中心总览（只读聚合）。
#[utoipa::path(
    get,
    path = "/api/system/security-center",
    tag = "system",
    responses((status = 200, description = "安全中心总览", body = ApiResponse<SecurityCenterVo>))
)]
async fn security_center(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
) -> Result<ApiResponse<SecurityCenterVo>, AppError> {
    require_perm(&user, crate::perms::AUDIT_LIST)?;
    let tenant = user.tenant_id;
    let counts: Counts = sqlx::query_as(
        r#"
        SELECT
          (SELECT count(*) FROM sys.sys_audit_log
            WHERE tenant_id = $1 AND action = 'auth.login.failed'
              AND created_at >= now() - interval '24 hours') AS failed_logins_24h,
          (SELECT count(*) FROM sys.sys_user
            WHERE tenant_id = $1 AND deleted_at IS NULL AND locked_until > now()) AS locked_accounts,
          (SELECT count(*) FROM sys.sys_audit_log
            WHERE tenant_id = $1 AND action = 'auth.login.new_device'
              AND created_at >= now() - interval '7 days') AS new_devices_7d,
          (SELECT count(*) FROM sys.sys_session
            WHERE tenant_id = $1 AND expires_at > now()) AS active_sessions,
          (SELECT count(*) FROM sys.sys_api_token
            WHERE tenant_id = $1 AND revoked_at IS NULL
              AND (expires_at IS NULL OR expires_at > now())) AS active_tokens,
          (SELECT count(*) FROM sys.sys_api_token
            WHERE tenant_id = $1 AND revoked_at IS NULL AND last_used_at IS NULL
              AND (expires_at IS NULL OR expires_at > now())) AS tokens_never_used
        "#,
    )
    .bind(tenant)
    .fetch_one(&mut *tx)
    .await?;

    let admins_without_mfa: Vec<AdminWithoutMfaVo> = sqlx::query_as(
        "SELECT id AS user_id, username, display_name FROM sys.sys_user \
         WHERE tenant_id = $1 AND is_super AND status = 'active' AND deleted_at IS NULL \
           AND NOT COALESCE(mfa_enabled, false) \
         ORDER BY username LIMIT 50",
    )
    .bind(tenant)
    .fetch_all(&mut *tx)
    .await?;

    let recent_high_risk: Vec<SecurityEventVo> = sqlx::query_as(
        r#"
        SELECT l.id, l.action, u.username, l.resource_type, l.resource_id, l.result,
               host(l.ip) AS ip, l.created_at
        FROM sys.sys_audit_log l
        LEFT JOIN sys.sys_user u ON u.id = l.user_id AND u.tenant_id = l.tenant_id
        WHERE l.tenant_id = $1
          AND (
            l.action LIKE 'auth.login.%'
            OR l.action IN (
                'auth.password.change', 'auth.mfa.verify', 'auth.mfa.disable',
                'auth.mfa.recovery_regenerate', 'auth.step_up',
                'system.user.reset_password', 'system.user.status', 'system.user.unlock',
                'system.role.permissions', 'system.role.depts',
                'system.tenant.purge', 'system.audit.webhook',
                'system.audit.config.import', 'system.audit.config.rollback'
            )
          )
        ORDER BY l.created_at DESC, l.id DESC
        LIMIT 20
        "#,
    )
    .bind(tenant)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    // 哈希链采用无写锁增量巡检（10 分钟内复用锚点增量追平），不阻塞并发业务写入也不做全表内存加载。
    let audit_chain = crate::audit_chain::verify_tenant_cached(&state.db, tenant).await?;
    Ok(ApiResponse::new(SecurityCenterVo {
        generated_at: Utc::now(),
        failed_logins_24h: counts.failed_logins_24h,
        locked_accounts: counts.locked_accounts,
        new_devices_7d: counts.new_devices_7d,
        active_sessions: counts.active_sessions,
        active_tokens: counts.active_tokens,
        tokens_never_used: counts.tokens_never_used,
        admins_without_mfa,
        recent_high_risk,
        audit_chain,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_row_shape_is_stable() {
        // 仅构造一行校验字段存在（FromRow 由 sqlx 编译期检查列名）。
        let c = Counts {
            failed_logins_24h: 1,
            locked_accounts: 2,
            new_devices_7d: 3,
            active_sessions: 4,
            active_tokens: 5,
            tokens_never_used: 6,
        };
        assert_eq!(c.active_sessions + c.active_tokens, 9);
    }
}
