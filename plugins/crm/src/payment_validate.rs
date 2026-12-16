//! 回款可回款性校验（从 `payment` 拆出，控制单文件行数，P1-5）。

use kernel::prelude::*;

/// 锁定合同行并校验可回款性（P1-5）：仅 active 合同、累计不超总额。
pub(crate) async fn lock_payable_contract(
    tx: &mut TenantTx,
    tenant_id: Uuid,
    contract_id: Uuid,
    add_cents: i64,
    subtract_cents: i64,
) -> Result<(), AppError> {
    let row: Option<(String, i64, i64)> = sqlx::query_as(
        "SELECT status, amount_cents::bigint, paid_cents FROM crm.contract          WHERE id = $1 AND tenant_id = $2 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(contract_id)
    .bind(tenant_id)
    .fetch_optional(&mut **tx)
    .await?;
    let (status, total, paid) = row.ok_or(AppError::NotFound)?;
    if status != "active" {
        return Err(AppError::Validation(
            "仅执行中（active）合同可登记回款".into(),
        ));
    }
    if paid - subtract_cents + add_cents > total {
        return Err(AppError::Validation("回款金额超过合同总额".into()));
    }
    Ok(())
}
