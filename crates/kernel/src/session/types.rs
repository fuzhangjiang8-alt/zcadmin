//! 会话数据类型（从 `session` 拆出，控制单文件 ≤ 300 行）。

use chrono::{DateTime, Utc};
use uuid::Uuid;

/// 会话数据。
#[derive(Debug, Clone)]
pub struct Session {
    /// 会话 id（用于在线会话管理，不暴露令牌）。
    pub id: Uuid,
    /// 用户唯一标识。
    pub user_id: Uuid,
    /// 用户所属租户。
    pub tenant_id: Uuid,
    /// 用户所属部门（可空）。
    pub dept_id: Option<Uuid>,
    /// 登录来源 IP。
    pub ip: Option<String>,
    /// 登录 User-Agent。
    pub user_agent: Option<String>,
    /// 数据范围：all / dept_and_child / dept / self。
    pub data_scope: String,
    /// 登录名。
    pub username: String,
    /// 权限点集合；`["*"]` 表示超级管理员。
    pub permissions: Vec<String>,
    /// 过期时间（UTC）。
    pub expires_at: DateTime<Utc>,
    /// 创建时间（UTC）。
    pub created_at: DateTime<Utc>,
    /// 最近一次通过鉴权的时刻（空闲超时依据；回源校验时原子续期）。
    pub last_seen_at: DateTime<Utc>,
    /// 主认证完成时刻（登录/MFA）。
    pub authenticated_at: DateTime<Utc>,
    /// 最近一次敏感操作二次验证时刻。
    pub stepped_up_at: Option<DateTime<Utc>>,
    /// 是否必须先修改密码。
    pub must_change_password: bool,
}

#[derive(Debug, sqlx::FromRow)]
pub(super) struct SessionRow {
    id: Uuid,
    tenant_id: Uuid,
    user_id: Uuid,
    dept_id: Option<Uuid>,
    ip: Option<String>,
    user_agent: Option<String>,
    data_scope: String,
    username: String,
    permissions: serde_json::Value,
    created_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
    must_change_password: bool,
    last_seen_at: DateTime<Utc>,
    authenticated_at: DateTime<Utc>,
    stepped_up_at: Option<DateTime<Utc>>,
}

impl From<SessionRow> for Session {
    fn from(r: SessionRow) -> Self {
        Self {
            id: r.id,
            user_id: r.user_id,
            tenant_id: r.tenant_id,
            dept_id: r.dept_id,
            ip: r.ip,
            user_agent: r.user_agent,
            data_scope: r.data_scope,
            username: r.username,
            permissions: serde_json::from_value(r.permissions).unwrap_or_default(),
            expires_at: r.expires_at,
            created_at: r.created_at,
            must_change_password: r.must_change_password,
            last_seen_at: r.last_seen_at,
            authenticated_at: r.authenticated_at,
            stepped_up_at: r.stepped_up_at,
        }
    }
}
