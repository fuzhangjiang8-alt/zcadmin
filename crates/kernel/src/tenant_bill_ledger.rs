//! 账单领域服务：资金流水和状态共用主行锁；重放不重复记账或记录成功审计。
use crate::error::AppError;
use crate::tenant::TenantTx;
use crate::tenant_bill_payments::BillPaymentVo;
use crate::tenant_bill_repository as repo;
use uuid::Uuid;

/// 经入口校验的收退款指令（金额单位分）。
pub(super) struct Entry<'a> {
    /// 请求幂等编号，旧客户端可省略。
    pub request_id: Option<Uuid>,
    /// 收款或退款。
    pub kind: &'static str,
    /// 正数金额。
    pub amount: i64,
    /// 支付方式。
    pub method: &'a str,
    /// 外部凭证。
    pub reference: Option<&'a str>,
    /// 收款备注或退款原因。
    pub note: Option<&'a str>,
}

/// 校验锁内净额并推导写入后的状态；先减后比，避免大额相加溢出。
fn next_status(
    status: &str,
    total: i64,
    paid: i64,
    kind: &str,
    amount: i64,
) -> Result<&'static str, AppError> {
    if amount <= 0 || paid < 0 || paid > total {
        return Err(AppError::Conflict("账单余额异常，请先对账".into()));
    }
    match kind {
        "payment" if status != "issued" => {
            Err(AppError::Validation("只有已出账账单可以收款".into()))
        }
        "payment" if amount > total - paid => {
            Err(AppError::Validation("收款金额超过剩余应收".into()))
        }
        "payment" if amount == total - paid => Ok("paid"),
        "payment" => Ok("issued"),
        "refund" if !matches!(status, "issued" | "paid") => Err(AppError::Validation(
            "只有已出账或已收款账单可以退款".into(),
        )),
        "refund" if amount > paid => Err(AppError::Validation("退款金额超过已收余额".into())),
        "refund" => Ok("issued"),
        _ => Err(AppError::Validation("无效流水类型".into())),
    }
}

/// 记账并提交；返回原始流水及是否为新写入。重试先比对完整指令，再检查当前状态。
pub(super) async fn post(
    mut tx: TenantTx,
    id: Uuid,
    actor: Uuid,
    entry: Entry<'_>,
) -> Result<(BillPaymentVo, bool), AppError> {
    let (status, total, tenant, _) = repo::lock(&mut tx, id).await?;
    if let Some(key) = entry.request_id {
        if let Some(old) = repo::previous(&mut tx, id, key).await? {
            if old.kind != entry.kind
                || old.amount_cents != entry.amount
                || old.method != entry.method
                || old.reference.as_deref() != entry.reference
                || old.note.as_deref() != entry.note
            {
                return Err(AppError::Conflict(
                    "该请求编号已用于不同的收退款操作".into(),
                ));
            }
            tx.commit().await?;
            return Ok((old, false));
        }
    }
    let paid = repo::net(&mut tx, id).await?;
    let next = next_status(&status, total, paid, entry.kind, entry.amount)?;
    let row = repo::insert(&mut tx, id, tenant, actor, &entry).await?;
    // 部分收款也会改变确认页上的余额，必须递增版本。
    repo::set_status(&mut tx, id, next, None).await?;
    tx.commit().await?;
    Ok((row, true))
}

/// 状态变更与收退款互斥；不允许无流水收满或带净收款作废。返回审计所需原状态。
pub(super) async fn change(
    mut tx: TenantTx,
    id: Uuid,
    target: &str,
    expected: Option<i64>,
) -> Result<String, AppError> {
    let (current, total, _, version) = repo::lock(&mut tx, id).await?;
    if expected.is_some_and(|seen| seen != version) {
        return Err(AppError::Conflict("账单已变化，请刷新后重新确认".into()));
    }
    let paid = repo::net(&mut tx, id).await?;
    validate_transition(&current, target, total, paid)?;
    repo::set_status(&mut tx, id, target, expected).await?;
    tx.commit().await?;
    Ok(current)
}

/// 只有已足额（含零元）账单才可标为已收款。
fn validate_transition(current: &str, target: &str, total: i64, paid: i64) -> Result<(), AppError> {
    match (current, target) {
        ("draft", "issued") if paid == 0 => Ok(()),
        ("draft" | "issued", "void") if paid == 0 => Ok(()),
        ("issued", "paid") if paid == total => Ok(()),
        ("issued", "void") => Err(AppError::Conflict("账单仍有收款，请先退款再作废".into())),
        ("issued", "paid") => Err(AppError::Conflict("收款流水未足额，不能标记已收款".into())),
        _ => Err(AppError::Validation(format!(
            "账单状态不允许从 {current} 变更为 {target}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn balance_bounds_and_transitions() {
        assert_eq!(
            next_status("issued", 100, 20, "payment", 80).unwrap(),
            "paid"
        );
        assert_eq!(
            next_status("paid", 100, 100, "refund", 1).unwrap(),
            "issued"
        );
        assert!(next_status("issued", 100, 60, "refund", 61).is_err());
        assert!(next_status("issued", 100, 1, "payment", i64::MAX).is_err());
        assert!(next_status("void", 100, 0, "payment", 1).is_err());
        assert!(validate_transition("issued", "paid", 100, 0).is_err());
        assert!(validate_transition("issued", "void", 100, 1).is_err());
        assert!(validate_transition("issued", "void", 100, 0).is_ok());
        assert!(validate_transition("issued", "paid", 0, 0).is_ok());
    }
}

#[cfg(test)]
#[path = "test_bill_concurrency.rs"]
mod concurrency;
