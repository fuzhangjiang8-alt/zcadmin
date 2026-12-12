//! 登录失败处理（从 `auth_login` 拆出，控制单文件 ≤ 300 行）。

use chrono::{Duration, Utc};

use uuid::Uuid;

use crate::auth_identity::UserRow;
use crate::auth_policy::load_login_policy;
use crate::error::AppError;
use crate::state::AppState;
use crate::tenant::TenantTx;

/// 密码校验失败：累加错误计数、按策略触发预警或锁定，提交事务后写审计日志。
pub(crate) async fn record_failed_login(
    state: &AppState,
    mut tx: TenantTx,
    row: &UserRow,
    tenant_id: Uuid,
    client_ip: Option<&str>,
    user_agent: Option<&str>,
) -> Result<(), AppError> {
    let attempts = row.failed_attempts + 1;
    let login_policy = load_login_policy(&mut tx, tenant_id).await?;
    let max = login_policy.max_failed_attempts.max(1);
    let locked = attempts >= max;
    let locked_until = Utc::now() + Duration::seconds(login_policy.lock_seconds.max(60));

    sqlx::query(
        "UPDATE sys.sys_user SET failed_attempts = $1, \
         locked_until = CASE WHEN $2 THEN $3 ELSE locked_until END WHERE id = $4",
    )
    .bind(attempts)
    .bind(locked)
    .bind(locked_until)
    .bind(row.id)
    .execute(&mut *tx)
    .await?;

    let warn_threshold = (max * login_policy.warning_percent.clamp(1, 99) / 100).clamp(1, max);
    let alert_action = if locked {
        Some("auth.login.locked")
    } else if attempts == warn_threshold {
        Some("auth.login.failed.warning")
    } else {
        None
    };
    if let Some(action) = alert_action {
        sqlx::query(
            "INSERT INTO sys.sys_audit_alert (id, tenant_id, user_id, action, window_start, window_end, count, threshold)
             VALUES (gen_random_uuid(), $1, $2, $3, date_trunc('minute', now()), now(), 1, 1)
             ON CONFLICT (tenant_id, action, window_start)
             DO UPDATE SET count = sys.sys_audit_alert.count + 1, window_end = now()",
        )
        .bind(row.tenant_id)
        .bind(row.id)
        .bind(action)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;

    let action = if locked {
        "auth.login.locked"
    } else {
        "auth.login.failed"
    };
    crate::audit::record_with_meta(
        &state.db,
        row.tenant_id,
        Some(row.id),
        action,
        "sys_user",
        Some(&row.id.to_string()),
        client_ip,
        user_agent,
        Some(serde_json::json!({ "attempts": attempts, "locked": locked, "ip": client_ip, "userAgent": user_agent })),
    )
    .await;
    tracing::warn!(username = %row.username, attempts, locked, "登录失败：密码错误");
    Ok(())
}
