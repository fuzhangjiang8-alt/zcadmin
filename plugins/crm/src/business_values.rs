//! CRM 合同状态和商机阶段，供在线写入及 Excel 导入统一校验。

use kernel::error::AppError;

pub(crate) const CONTRACT_STATUSES: &[&str] = &["draft", "active", "completed", "void"];
pub(crate) const OPPORTUNITY_STAGES: &[&str] =
    &["initial", "proposal", "negotiation", "won", "lost"];

/// 拒绝线上表单和导入规则之外的合同状态。
pub(crate) fn validate_contract_status(status: &str) -> Result<(), AppError> {
    if CONTRACT_STATUSES.contains(&status) {
        Ok(())
    } else {
        Err(AppError::Validation("合同状态不受支持".into()))
    }
}

/// 拒绝线上表单和导入规则之外的商机阶段。
pub(crate) fn validate_opportunity_stage(stage: &str) -> Result<(), AppError> {
    if OPPORTUNITY_STAGES.contains(&stage) {
        Ok(())
    } else {
        Err(AppError::Validation("商机阶段不受支持".into()))
    }
}
