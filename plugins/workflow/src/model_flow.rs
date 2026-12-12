//! 审批流程定义 DTO 与校验（从 `model` 拆出，控制单文件 ≤ 300 行）。

use kernel::error::AppError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::model::ALLOWED_BIZ_TYPES;

/// 流程步骤定义输入（创建/更新流程时提交）。
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FlowStepInput {
    /// 步骤序号，从 1 开始连续。
    pub step_no: i32,
    /// 步骤名称。
    pub name: String,
    /// 审批人类型：user（approver_ref=用户id）/ role（approver_ref=角色id）。
    pub approver_kind: String,
    /// 审批人引用（用户或角色 id）。
    pub approver_ref: Uuid,
    /// 期望完成时限（小时，可选）。
    pub timeout_hours: Option<i32>,
    /// 签名模式：single 单人 / any 或签（任一通过）/ all 会签（全部通过）。缺省 single。
    #[serde(default = "default_sign_mode")]
    pub sign_mode: String,
    /// 多审批人（user 型 any/all 必填其一：approver_ref 或本数组的并集去重）。
    #[serde(default)]
    pub approver_user_ids: Vec<Uuid>,
    /// 金额条件（分）：单据金额低于该值时本步跳过；None 表示无条件。
    pub condition_min_amount_cents: Option<i64>,
}

fn default_sign_mode() -> String {
    "single".to_string()
}

/// 流程步骤视图。
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FlowStepVo {
    /// 步骤 id。
    pub id: Uuid,
    /// 序号。
    pub step_no: i32,
    /// 名称。
    pub name: String,
    /// 审批人类型。
    pub approver_kind: String,
    /// 审批人引用。
    pub approver_ref: Uuid,
    /// 时限（小时）。
    pub timeout_hours: Option<i32>,
    /// 签名模式：single / any / all。
    pub sign_mode: String,
    /// 多审批人（user 型）。
    pub approver_user_ids: Vec<Uuid>,
    /// 金额条件（分）。
    pub condition_min_amount_cents: Option<i64>,
}

/// 流程定义视图（含步骤）。
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FlowVo {
    /// 流程 id。
    pub id: Uuid,
    /// 编码。
    pub code: String,
    /// 名称。
    pub name: String,
    /// 业务类型。
    pub biz_type: String,
    /// 是否启用。
    pub enabled: bool,
    /// 步骤（按序号）。
    pub steps: Vec<FlowStepVo>,
    /// 版本。
    pub version: i32,
}

/// 创建/更新流程请求。
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateFlowRequest {
    /// 编码（1~64）。
    pub code: String,
    /// 名称（1~128）。
    pub name: String,
    /// 业务类型（general 表示任意业务类型可用）。
    #[serde(default = "default_biz_type")]
    pub biz_type: String,
    /// 是否启用。
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 步骤（1~20 步，序号须从 1 连续）。
    pub steps: Vec<FlowStepInput>,
}

fn default_biz_type() -> String {
    "general".to_string()
}

fn default_true() -> bool {
    true
}

impl CreateFlowRequest {
    /// 校验流程定义。
    pub fn validate(&self) -> Result<(), AppError> {
        let code = self.code.trim();
        if code.is_empty() || code.chars().count() > 64 {
            return Err(AppError::Validation("流程编码长度需为 1~64 字符".into()));
        }
        let name = self.name.trim();
        if name.is_empty() || name.chars().count() > 128 {
            return Err(AppError::Validation("流程名称长度需为 1~128 字符".into()));
        }
        if !ALLOWED_BIZ_TYPES.contains(&self.biz_type.as_str()) {
            return Err(AppError::Validation("业务类型不合法".into()));
        }
        if self.steps.is_empty() || self.steps.len() > 20 {
            return Err(AppError::Validation("审批步骤数需为 1~20".into()));
        }
        let mut sorted: Vec<i32> = self.steps.iter().map(|s| s.step_no).collect();
        sorted.sort_unstable();
        for (i, no) in sorted.iter().enumerate() {
            if *no != i as i32 + 1 {
                return Err(AppError::Validation("步骤序号须从 1 开始连续".into()));
            }
        }
        for step in &self.steps {
            if step.name.trim().is_empty() || step.name.chars().count() > 128 {
                return Err(AppError::Validation("步骤名称非法".into()));
            }
            if !matches!(step.approver_kind.as_str(), "user" | "role") {
                return Err(AppError::Validation(
                    "approverKind 只支持 user / role".into(),
                ));
            }
            if step.approver_ref.is_nil() {
                return Err(AppError::Validation("审批人引用不能为空".into()));
            }
            if let Some(h) = step.timeout_hours {
                if !(1..=8760).contains(&h) {
                    return Err(AppError::Validation("步骤时限需为 1~8760 小时".into()));
                }
            }
            if !matches!(step.sign_mode.as_str(), "single" | "any" | "all") {
                return Err(AppError::Validation(
                    "signMode 只支持 single / any / all".into(),
                ));
            }
            if step.approver_user_ids.len() > 50
                || step.approver_user_ids.iter().any(|id| id.is_nil())
            {
                return Err(AppError::Validation(
                    "approverUserIds 非法（最多 50 人且不可为空 id）".into(),
                ));
            }
            if step.sign_mode != "single"
                && step.approver_kind == "user"
                && step.approver_user_ids.is_empty()
            {
                return Err(AppError::Validation(
                    "user 型会签/或签步骤必须填写 approverUserIds".into(),
                ));
            }
            if let Some(min) = step.condition_min_amount_cents {
                if min < 0 {
                    return Err(AppError::Validation("条件金额不能为负数".into()));
                }
            }
        }
        Ok(())
    }
}
