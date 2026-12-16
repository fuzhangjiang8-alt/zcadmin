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

/// 客户生命周期状态流转矩阵（P1-5）：已签约不可回退为潜在/跟进中。
pub(crate) fn validate_customer_transition(from: &str, to: &str) -> Result<(), AppError> {
    if from == to {
        return Ok(());
    }
    let allowed: &[&str] = match from {
        "potential" => &["following", "signed", "lost"],
        "following" => &["potential", "signed", "lost"],
        "signed" => &["lost"],
        "lost" => &["potential"],
        _ => &[],
    };
    if allowed.contains(&to) {
        Ok(())
    } else {
        Err(AppError::Validation(format!(
            "客户状态不允许从 {from} 流转到 {to}"
        )))
    }
}

/// 合同状态流转矩阵（P1-5）：草稿→执行中/作废，执行中→完成/作废，终态不可逆。
pub(crate) fn validate_contract_transition(from: &str, to: &str) -> Result<(), AppError> {
    if from == to {
        return Ok(());
    }
    let allowed: &[&str] = match from {
        "draft" => &["active", "void"],
        "active" => &["completed", "void"],
        _ => &[],
    };
    if allowed.contains(&to) {
        Ok(())
    } else {
        Err(AppError::Validation(format!(
            "合同状态不允许从 {from} 流转到 {to}"
        )))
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
