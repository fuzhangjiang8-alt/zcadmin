//! MFA 第二段发会话（从 `auth_mfa_challenge` 拆出，控制单文件 ≤ 300 行）。

use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::auth_mfa::VerifiedIdentity;
use crate::error::AppError;
use crate::state::AppState;
use crate::tenant::TenantTx;

/// 为已验明身份签发正式会话（与密码登录尾段同逻辑）。
pub async fn issue_session(
    state: &AppState,
    id: &VerifiedIdentity,
    client_ip: Option<String>,
    user_agent: Option<String>,
) -> Result<(CurrentUser, String, DateTime<Utc>), AppError> {
    let mut tx = TenantTx::begin_tenant(&state.db, id.tenant_id).await?;
    let permissions = if id.is_super {
        vec!["*".to_string()]
    } else {
        crate::auth_identity::load_permissions(&mut tx, id.user_id).await?
    };
    let dept_id = crate::auth_identity::load_dept(&mut tx, id.user_id).await?;
    let data_scope = if id.is_super {
        "all".to_string()
    } else {
        crate::auth_identity::load_data_scope(&mut tx, id.user_id).await?
    };
    tx.commit().await?;

    let now = Utc::now();
    let expires = now + Duration::seconds(state.config.auth.session_ttl_secs);
    let session_id = Uuid::now_v7();
    let token = state
        .sessions
        .create(
            crate::session::Session {
                id: session_id,
                user_id: id.user_id,
                tenant_id: id.tenant_id,
                dept_id,
                ip: client_ip.clone(),
                user_agent: user_agent.clone(),
                data_scope: data_scope.clone(),
                username: id.username.clone(),
                permissions: permissions.clone(),
                expires_at: expires,
                created_at: now,
                last_seen_at: now,
                authenticated_at: now,
                stepped_up_at: None,
                must_change_password: id.must_change_password,
            },
            state.config.auth.single_session,
        )
        .await
        .map_err(AppError::Database)?;
    let user = CurrentUser {
        user_id: id.user_id,
        tenant_id: id.tenant_id,
        dept_id,
        data_scope,
        username: id.username.clone(),
        permissions,
        session_id: Some(session_id),
        must_change_password: id.must_change_password,
        authenticated_at: now,
        stepped_up_at: None,
        ip: client_ip,
        user_agent,
    };
    Ok((user, token, expires))
}
