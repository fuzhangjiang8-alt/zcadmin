//! 请求级租户事务（`TenantTx`）。
//!
//! # 解决什么问题
//!
//! 多租户隔离目前靠每条 SQL 手写 `tenant_id = $1`。一旦某个查询漏写，
//! 就会跨租户泄漏数据。数据库层的 RLS（行级安全）可以兜底，但前提是
//! 每个请求都能告诉数据库「我是哪个租户」。
//!
//! `TenantTx` 的做法：
//!
//! ```text
//! BEGIN;
//! SELECT set_config('app.tenant_id', '<uuid>', true);   -- true = 随事务失效
//! ... 业务 SQL（RLS 策略自动生效）...
//! COMMIT;
//! ```
//!
//! 使用 `true`（local）而不是 `false` 是关键：
//! 连接回池后设置自动失效，不会串租户。
//!
//! # 用法
//!
//! ```ignore
//! async fn handler(state: State<AppState>, mut tx: TenantTx) -> ApiResult<...> {
//!     let rows = sqlx::query_as(...).fetch_all(&mut *tx).await?;
//!     tx.commit().await?;
//!     Ok(ApiResponse::new(rows))
//! }
//! ```
//!
//! # 使用范围
//!
//! 除登录/健康检查等没有租户上下文的入口外，业务 handler 一律使用 `TenantTx`。
//! 平台超管（`is_super`）会额外得到 `app.platform = 'on'`，
//! 用于跨租户读取账单/用量等平台级数据；普通租户永远拿不到该标记。
//! 表的 `FORCE ROW LEVEL SECURITY` 已由迁移启用（见 `docs/03-数据架构.md` 第 9 节）。

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::state::AppState;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use sqlx::{PgConnection, Postgres, Transaction};
use std::ops::{Deref, DerefMut};
use uuid::Uuid;

/// 带租户上下文的请求级事务。
///
/// 由 `TenantTx::begin` / `TenantTx::begin_tenant` 或 Axum 提取器构造；
/// 通过 `Deref` / `DerefMut` 透传底层连接，未调用 `commit` / `rollback` 而在作用域结束时丢弃
/// 会由 `sqlx::Transaction` 自动回滚，无需手写 `Drop` 或 `Option` 包装。
pub struct TenantTx {
    tx: Transaction<'static, Postgres>,
}

impl TenantTx {
    /// 开启事务并注入租户上下文（登录等还不知道用户的场景）。
    pub async fn begin_tenant(pool: &sqlx::PgPool, tenant_id: Uuid) -> Result<Self, AppError> {
        let mut tx = pool.begin().await?;
        // set_config(..., true) = 事务级设置，COMMIT/ROLLBACK 后自动清除。
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(tenant_id.to_string())
            .execute(&mut *tx)
            .await?;
        Ok(Self { tx })
    }

    /// 为导出创建指定租户的只读快照；必须先设隔离级别再执行任何查询。
    /// 返回的事务在表读取完成后提交，连接或上下文初始化失败则返回数据库错误。
    pub(crate) async fn export_snapshot(
        pool: &sqlx::PgPool,
        tenant_id: Uuid,
    ) -> Result<Self, AppError> {
        let mut tx = pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .execute(&mut *tx)
            .await?;
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(tenant_id.to_string())
            .execute(&mut *tx)
            .await?;
        Ok(Self { tx })
    }

    /// 开启事务并注入租户 + 用户上下文。
    pub async fn begin(
        pool: &sqlx::PgPool,
        tenant_id: Uuid,
        user_id: Uuid,
    ) -> Result<Self, AppError> {
        let mut this = Self::begin_tenant(pool, tenant_id).await?;
        sqlx::query("SELECT set_config('app.user_id', $1, true)")
            .bind(user_id.to_string())
            .execute(&mut *this)
            .await?;
        Ok(this)
    }

    /// 为已鉴权平台用户开启一致性只读快照，避免三张对账表跨越同一笔收退款。
    /// 非平台身份或连接失败返回错误；平台标记仅在当前事务有效。
    pub(crate) async fn platform_snapshot(
        pool: &sqlx::PgPool,
        user: &CurrentUser,
    ) -> Result<Self, AppError> {
        if !user.is_super_admin() {
            return Err(AppError::Forbidden);
        }
        let mut tx = Self::export_snapshot(pool, user.tenant_id).await?;
        sqlx::query(
            "SELECT set_config('app.platform','on',true),set_config('app.user_id',$1,true)",
        )
        .bind(user.user_id.to_string())
        .execute(&mut *tx)
        .await?;
        Ok(tx)
    }

    /// 提交事务。未调用则 Drop 时自动回滚。
    pub async fn commit(self) -> Result<(), AppError> {
        self.tx.commit().await?;
        Ok(())
    }

    /// 显式回滚事务（避免触发未显式提交的诊断日志）。
    pub async fn rollback(self) -> Result<(), AppError> {
        self.tx.rollback().await?;
        Ok(())
    }
}

impl Deref for TenantTx {
    type Target = PgConnection;

    fn deref(&self) -> &Self::Target {
        self.tx.deref()
    }
}

impl DerefMut for TenantTx {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.tx.deref_mut()
    }
}

impl FromRequestParts<AppState> for TenantTx {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        // 先从会话里拿到用户（未登录直接 401）
        let user =
            <CurrentUser as FromRequestParts<AppState>>::from_request_parts(parts, state).await?;
        let mut this = Self::begin(&state.db, user.tenant_id, user.user_id).await?;
        // 平台超管需要跨租户访问平台级数据（租户账单/用量/汇总）。
        // 标记为事务级 GUC，策略里用它放行；普通租户永远拿不到这个标记。
        if user.is_super_admin() {
            sqlx::query("SELECT set_config('app.platform', 'on', true)")
                .execute(&mut *this)
                .await?;
        }
        Ok(this)
    }
}
