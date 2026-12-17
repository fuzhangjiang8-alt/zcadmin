//! 应用凭据的数据范围授权校验（从 `app_credentials` 拆出，控制单文件行数，P0-1）：
//! 调用者数据范围不得窄于绑定用户，防止借凭据绑定他人账号获得更宽数据范围。

use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::tenant::TenantTx;

/// 调用者的数据范围是否覆盖目标用户的数据范围（逗号分隔旗标；`all` 覆盖一切）。
fn scope_covers(caller: &str, target: &str) -> bool {
    let caller_flags: Vec<&str> = caller.split(',').map(str::trim).collect();
    if caller_flags.contains(&"all") {
        return true;
    }
    target
        .split(',')
        .map(str::trim)
        .all(|flag| flag.is_empty() || caller_flags.contains(&flag))
}

/// 校验调用者数据范围不窄于目标绑定用户（P0-1：防借凭据绑定他人账号获得更宽数据范围）。
pub(crate) async fn ensure_target_scope_allowed(
    tx: &mut TenantTx,
    user: &CurrentUser,
    target_user_id: Uuid,
) -> Result<(), AppError> {
    if user.is_super_admin() {
        return Ok(());
    }
    let target_scope = crate::auth_identity::load_data_scope(&mut *tx, target_user_id).await?;
    if !scope_covers(&user.data_scope, &target_scope) {
        return Err(AppError::Forbidden);
    }
    Ok(())
}
