//! 数据库会话存储（`sys.sys_session`）与进程内短 TTL 缓存。
//!
//! 边界：登录/登出/当前用户在 `auth`；本模块只负责会话读写与缓存。
//! 关键约束：令牌只存 SHA-256；写操作清空本实例缓存，旧查询不得重新回填失效条目。
//! 单端登录由数据库事务锁串行化；跨实例撤销经 PG NOTIFY 即时广播（ADR-0014），30 秒 TTL 仅为兜底上界。

mod cache;
mod create;
mod notify;
mod types;

pub use types::Session;

use types::SessionRow;

use std::sync::Arc;

use chrono::{DateTime, Utc};
use uuid::Uuid;

/// 数据库会话存储（`sys.sys_session`）。
///
/// 令牌不落库：只存 SHA-256 摘要，数据库泄露也无法直接复用会话。
/// 多实例共享同一张表，天然支持水平扩展；过期行由后台任务清理。
const SESSION_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(30);

/// 数据库会话存储（带进程内短 TTL 缓存）。
#[derive(Clone)]
pub struct SessionStore {
    pool: sqlx::PgPool,
    /// 空闲超时（秒）；0 表示仅绝对过期。由 AppState 按配置注入，手工构造默认 0。
    idle_timeout_secs: i64,
    /// 本实例缓存由代次保护，防止失效与数据库回填交错时复活旧会话。
    cache: Arc<cache::SessionCache>,
}

impl SessionStore {
    /// 使用连接池构造。
    pub fn new(pool: sqlx::PgPool) -> Self {
        Self {
            pool,
            idle_timeout_secs: 0,
            cache: Arc::new(cache::SessionCache::default()),
        }
    }

    /// 按配置构造（空闲超时秒数；<=0 表示关闭）。
    pub fn with_idle_timeout(pool: sqlx::PgPool, idle_timeout_secs: i64) -> Self {
        Self {
            pool,
            idle_timeout_secs: idle_timeout_secs.max(0),
            cache: Arc::new(cache::SessionCache::default()),
        }
    }

    /// 会话是否已超过空闲上限。
    pub fn is_idle_expired(&self, session: &Session, now: DateTime<Utc>) -> bool {
        self.idle_timeout_secs > 0
            && now
                .signed_duration_since(session.last_seen_at)
                .num_seconds()
                > self.idle_timeout_secs
    }

    /// 清空本实例缓存；跨实例撤销经 PG NOTIFY 即时广播（ADR-0014），TTL 为兜底上界。
    fn invalidate_cache(&self) {
        self.cache.invalidate();
    }

    /// 启动跨实例失效监听（由 jobs 装配时调用一次；重复调用会多开连接，勿重复）。
    pub fn spawn_listener(&self) {
        if tokio::runtime::Handle::try_current().is_ok() {
            notify::spawn(self.cache.clone(), self.pool.clone());
        }
    }

    /// 本地失效 + 跨实例广播（撤销路径统一入口）。
    async fn invalidate_and_broadcast(&self, payload: &str) {
        self.cache.invalidate_payload(payload);
        notify::broadcast(&self.pool, payload).await;
    }

    /// 仅返回令牌摘要，缓存键和数据库均不持有客户端原始令牌。
    fn hash_token(token: &str) -> String {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(token.as_bytes());
        hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// 按令牌取会话；过期视为不存在。命中缓存时跳过数据库。
    pub async fn get(&self, token: &str) -> Result<Option<Session>, sqlx::Error> {
        let key = Self::hash_token(token);
        let (generation, cached) = self.cache.get(&key);
        if let Some(session) = cached {
            if !self.is_idle_expired(&session, Utc::now()) {
                metrics::counter!("session_cache_hits_total").increment(1);
                return Ok(Some(session));
            }
            // 缓存里的 last_seen 最多滞后一个缓存 TTL；已判定空闲过期直接回源确认（大概率无行）。
        }

        metrics::counter!("session_cache_misses_total").increment(1);
        // 原子「校验 + 续期」：空闲已超限时更新 0 行返回 None，正常时把 last_seen 推到现在。
        let row: Option<SessionRow> = sqlx::query_as(
            r#"
            UPDATE sys.sys_session SET last_seen_at = now()
            WHERE token_hash = $1 AND expires_at > now()
              AND ($2 <= 0 OR last_seen_at > now() - make_interval(secs => $2::int))
            RETURNING id, tenant_id, user_id, dept_id, data_scope, username, permissions,
                      created_at, expires_at, host(ip) AS ip, user_agent, must_change_password,
                      last_seen_at, authenticated_at, stepped_up_at
            "#,
        )
        .bind(&key)
        .bind(self.idle_timeout_secs)
        .fetch_optional(&self.pool)
        .await?;
        let session: Option<Session> = row.map(Into::into);
        if let Some(s) = &session {
            self.cache.insert(key, s.clone(), generation);
        }
        Ok(session)
    }

    /// 列出某租户的全部有效会话（按创建时间倒序）。
    pub async fn list(&self, tenant_id: Uuid) -> Result<Vec<Session>, sqlx::Error> {
        let rows: Vec<SessionRow> = sqlx::query_as(
            r#"
            SELECT id, tenant_id, user_id, dept_id, data_scope, username, permissions,
                   created_at, expires_at, host(ip) AS ip, user_agent, must_change_password,
                   last_seen_at, authenticated_at, stepped_up_at
            FROM sys.sys_session
            WHERE tenant_id = $1 AND expires_at > now()
              AND ($2 <= 0 OR last_seen_at > now() - make_interval(secs => $2::int))
            ORDER BY created_at DESC
            "#,
        )
        .bind(tenant_id)
        .bind(self.idle_timeout_secs)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// 按会话 id 强制下线；返回是否命中。
    /// 撤销某用户的会话，可保留一个当前会话。
    pub async fn revoke_user_sessions(
        &self,
        tenant_id: Uuid,
        user_id: Uuid,
        keep: Option<Uuid>,
    ) -> Result<u64, sqlx::Error> {
        let result = sqlx::query(
            "DELETE FROM sys.sys_session
             WHERE tenant_id = $1 AND user_id = $2
               AND ($3::uuid IS NULL OR id <> $3)",
        )
        .bind(tenant_id)
        .bind(user_id)
        .bind(keep)
        .execute(&self.pool)
        .await?;
        self.invalidate_and_broadcast(&format!("user:{tenant_id}:{user_id}"))
            .await;
        Ok(result.rows_affected())
    }

    /// 撤销拥有某角色的全部用户会话。
    ///
    /// 角色权限变更后必须调用：会话里缓存了登录时的权限快照，
    /// 不吊销的话被收回的权限最长会继续有效一个 TTL（默认 8 小时）。
    pub async fn revoke_role_sessions(
        &self,
        tenant_id: Uuid,
        role_id: Uuid,
    ) -> Result<u64, sqlx::Error> {
        let result = sqlx::query(
            "DELETE FROM sys.sys_session AS s
             USING sys.sys_user_role AS ur
             WHERE s.tenant_id = $1 AND s.user_id = ur.user_id AND ur.role_id = $2",
        )
        .bind(tenant_id)
        .bind(role_id)
        .execute(&self.pool)
        .await?;
        self.invalidate_and_broadcast(&format!("role:{tenant_id}:{role_id}"))
            .await;
        Ok(result.rows_affected())
    }

    /// 撤销某租户的全部会话（停用租户时调用）。
    pub async fn revoke_tenant_sessions(&self, tenant_id: Uuid) -> Result<u64, sqlx::Error> {
        let result = sqlx::query("DELETE FROM sys.sys_session WHERE tenant_id = $1")
            .bind(tenant_id)
            .execute(&self.pool)
            .await?;
        self.invalidate_and_broadcast(&format!("tenant:{tenant_id}"))
            .await;
        Ok(result.rows_affected())
    }

    /// 撤销指定会话。
    pub async fn revoke(&self, tenant_id: Uuid, session_id: Uuid) -> Result<bool, sqlx::Error> {
        let result = sqlx::query("DELETE FROM sys.sys_session WHERE tenant_id = $1 AND id = $2")
            .bind(tenant_id)
            .bind(session_id)
            .execute(&self.pool)
            .await?;
        // 必须清缓存并广播：否则其他实例内存里的旧会话最长还能用 30 秒。
        self.invalidate_and_broadcast(&format!("session:{tenant_id}:{session_id}"))
            .await;
        Ok(result.rows_affected() > 0)
    }

    /// 删除会话（退出登录）。
    pub async fn remove(&self, token: &str) -> Result<(), sqlx::Error> {
        let removed: Option<(Uuid, Uuid)> = sqlx::query_as(
            "DELETE FROM sys.sys_session WHERE token_hash=$1 RETURNING tenant_id,id",
        )
        .bind(Self::hash_token(token))
        .fetch_optional(&self.pool)
        .await?;
        if let Some((tenant, id)) = removed {
            self.invalidate_and_broadcast(&format!("session:{tenant}:{id}"))
                .await;
        } else {
            // 其他实例可能已删除并丢失通知，在无法定位旧缓存时保守全清。
            self.invalidate_and_broadcast("logout").await;
        }
        Ok(())
    }

    /// 记录敏感操作二次验证：更新 stepped_up_at 与 last_seen_at，返回新的验证时刻。
    pub async fn step_up(
        &self,
        tenant_id: Uuid,
        session_id: Uuid,
    ) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
        let stepped: Option<DateTime<Utc>> = sqlx::query_scalar(
            "UPDATE sys.sys_session SET stepped_up_at = now(), last_seen_at = now() \
             WHERE tenant_id = $1 AND id = $2 AND expires_at > now() RETURNING stepped_up_at",
        )
        .bind(tenant_id)
        .bind(session_id)
        .fetch_optional(&self.pool)
        .await?;
        if stepped.is_some() {
            self.invalidate_and_broadcast(&format!("step-up:{tenant_id}:{session_id}"))
                .await;
        }
        Ok(stepped)
    }

    /// 清理已过期（含空闲超时）会话；返回删除行数。
    pub async fn purge_expired(&self) -> Result<u64, sqlx::Error> {
        let result = sqlx::query(
            "DELETE FROM sys.sys_session WHERE expires_at <= now() \
             OR ($1 > 0 AND last_seen_at <= now() - make_interval(secs => $1::int))",
        )
        .bind(self.idle_timeout_secs)
        .execute(&self.pool)
        .await?;
        if result.rows_affected() > 0 {
            self.invalidate_cache();
        }
        Ok(result.rows_affected())
    }
}
