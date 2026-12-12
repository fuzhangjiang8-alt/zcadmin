//! CRM 敏感字段（手机号/邮箱）的统一脱敏与写入保护。
//!
//! # 为什么集中在这里
//!
//! 客户与联系人的列表、详情、导出、写回响应都带手机号/邮箱。分散在各 handler 里
//! 逐处判断极易漏一处；这里提供唯一入口，读路径与写路径共用同一权限判断。
//!
//! # 规则
//!
//! - 读：没有 `crm:customer:view_sensitive` 的用户拿到打码值（`138****5678`、`zh***@a.com`）；
//! - 写：请求里出现打码串（含 `*`）一律拒绝——前端编辑弹窗会把已打码的表单值原样回写，
//!   不拦截就会用打码串覆盖数据库里的真实号码（数据损坏，且不可恢复）；
//! - 超级管理员（`*`）天然拥有该权限。
//!
//! # 边界
//!
//! 只处理 phone/email 两个字段；数据范围过滤仍由各 handler 的 `scope_filter` 负责。

use axum::extract::State;
use axum::routing::post;
use axum::Router;
use kernel::error::AppError;
use kernel::mask;
use kernel::prelude::{ApiResponse, ApiResult, AppState, CurrentUser};
use serde::Serialize;

use crate::contact_types::ContactVo;
use crate::model::CustomerVo;

pub use crate::sensitive_enc::{
    backfill_plaintext, open_pair_global, seal_fields, seal_fields_global,
};
pub use crate::sensitive_rows::{contact_from_row, customer_from_row, ContactRow, CustomerRow};

/// 当前用户能否看到敏感字段明文。
pub fn can_view(user: &CurrentUser) -> bool {
    user.has_permission(crate::perm::CUSTOMER_VIEW_SENSITIVE)
}

/// 手机号/邮箱按权限脱敏。
fn mask_pair(phone: &mut Option<String>, email: &mut Option<String>) {
    *phone = phone.as_deref().map(mask::phone);
    *email = email.as_deref().map(mask::email);
}

/// 客户列表/详情脱敏（无权限时）。
pub fn customer(user: &CurrentUser, mut vo: CustomerVo) -> CustomerVo {
    if !can_view(user) {
        mask_pair(&mut vo.phone, &mut vo.email);
    }
    vo
}

/// 联系人列表/详情脱敏（无权限时）。
pub fn contact(user: &CurrentUser, mut vo: ContactVo) -> ContactVo {
    if !can_view(user) {
        mask_pair(&mut vo.phone, &mut vo.email);
    }
    vo
}

/// 异步导出场景（无 `CurrentUser`，只有 `user_id`）：从库中判断是否拥有敏感字段权限。
///
/// 与 `kernel::exports::export_users` 同一口径：超级管理员，或任一角色持有未废弃的
/// `crm:customer:view_sensitive`。查询失败按「无权限」处理（失败方向安全：多打码，不泄露）。
pub async fn can_view_for_export(conn: &mut sqlx::PgConnection, user_id: uuid::Uuid) -> bool {
    sqlx::query_scalar::<_, bool>(
        r#"
        SELECT COALESCE(u.is_super, false) OR EXISTS (
            SELECT 1
            FROM sys.sys_user_role ur
            JOIN sys.sys_role_permission rp ON rp.role_id = ur.role_id
            JOIN sys.sys_permission p ON p.id = rp.permission_id
            WHERE ur.user_id = u.id
              AND p.code = 'crm:customer:view_sensitive'
              AND p.deprecated = false
        )
        FROM sys.sys_user u
        WHERE u.id = $1
        "#,
    )
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await
    .ok()
    .flatten()
    .unwrap_or(false)
}

/// 写入前拒绝打码值，防止用脱敏串覆盖真实数据。
pub fn reject_masked(phone: Option<&str>, email: Option<&str>) -> Result<(), AppError> {
    if phone.is_some_and(mask::is_masked) || email.is_some_and(mask::is_masked) {
        return Err(AppError::Validation(
            "手机号/邮箱包含脱敏字符 *：您没有查看敏感字段的权限，请留空表示不修改".into(),
        ));
    }
    Ok(())
}

/// 回填路由（挂在 `/api/crm` 下）。
pub fn router() -> Router<AppState> {
    Router::new().route("/sensitive/backfill", post(backfill_handler))
}

/// 回填当前租户历史明文手机号/邮箱为密文（幂等，运维手动触发）。
#[utoipa::path(
    post,
    path = "/api/crm/sensitive/backfill",
    tag = "crm",
    responses((status = 200, description = "回填统计", body = ApiResponse<BackfillStats>))
)]
pub async fn backfill_handler(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<BackfillStats> {
    crate::perm::require(&user, crate::perm::CUSTOMER_EDIT)?;
    let stats = backfill_plaintext(&state.db, &state.crypto, user.tenant_id).await?;
    kernel::audit::record_user(
        &state.db,
        &user,
        "crm.sensitive.backfill",
        "customer",
        None,
        Some(serde_json::json!({ "encrypted": stats.encrypted, "failed": stats.failed })),
    )
    .await;
    Ok(ApiResponse::new(stats))
}

/// 回填统计。
#[derive(Debug, Default, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BackfillStats {
    /// 已加密行数。
    pub encrypted: u64,
    /// 已是密文跳过。
    pub skipped: u64,
    /// 失败行数。
    pub failed: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_open_roundtrip_and_blind_normalization() {
        use crate::sensitive_enc::{open_pair, SealedPair};
        use kernel::crypto::Crypto;
        use uuid::Uuid;
        let crypto = Crypto::from_config(None).expect("dev crypto");
        let tenant = Uuid::from_u128(1);
        let row = Uuid::from_u128(2);
        let sealed = seal_fields(
            &crypto,
            tenant,
            "customer",
            row,
            Some("+86 138-1234-5678"),
            Some("Boss@Example.COM"),
        )
        .expect("seal");
        assert!(sealed.phone_enc.as_ref().is_none_or(|s| s.starts_with('v')));
        assert!(!sealed
            .phone_enc
            .as_deref()
            .unwrap_or_default()
            .contains("138"));
        let blind = crypto.blind_index("crm.customer.phone", "13812345678");
        assert_eq!(sealed.phone_blind.as_deref(), Some(blind.as_str()));
        let (phone, email) = open_pair(
            &crypto,
            tenant,
            "customer",
            row,
            sealed.phone_enc.as_deref(),
            sealed.email_enc.as_deref(),
            None,
            None,
        )
        .expect("open");
        assert_eq!(phone.as_deref(), Some("+86 138-1234-5678"));
        assert_eq!(email.as_deref(), Some("Boss@Example.COM"));
        // 搬到别的行不可解
        assert!(open_pair(
            &crypto,
            tenant,
            "customer",
            Uuid::from_u128(3),
            sealed.phone_enc.as_deref(),
            None,
            None,
            None,
        )
        .is_err());
        // 空值不密封
        let empty = seal_fields(&crypto, tenant, "contact", row, Some("  "), None).expect("empty");
        assert_eq!(empty, SealedPair::default());
    }

    #[test]
    fn masked_input_is_rejected_real_input_passes() {
        assert!(reject_masked(Some("138****5678"), None).is_err());
        assert!(reject_masked(None, Some("zh***@a.com")).is_err());
        assert!(reject_masked(Some("13812345678"), Some("a@b.com")).is_ok());
        assert!(reject_masked(None, None).is_ok());
    }
}
