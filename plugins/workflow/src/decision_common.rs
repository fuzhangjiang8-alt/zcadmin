//! 转交/加签共用加载与权限 helper（从 `decision_transfer` 拆出）。

use kernel::prelude::*;
use sqlx::FromRow;
use uuid::Uuid;

use crate::api::visible_sql;
use crate::model::{RequestStepVo, WorkflowRequestVo};

#[derive(Debug, FromRow)]
pub(crate) struct RequestHead {
    pub(crate) code: String,
    pub(crate) status: String,
    pub(crate) current_step_no: Option<i32>,
    pub(crate) created_by: Uuid,
}

#[derive(Debug, FromRow)]
pub(crate) struct StepHead {
    pub(crate) id: Uuid,
    pub(crate) approver_kind: String,
    pub(crate) approver_ref: Uuid,
    pub(crate) assignee_id: Option<Uuid>,
    pub(crate) sign_mode: String,
}

pub(crate) const STEP_SELECT: &str =
    "SELECT s.id, s.step_no, s.name, s.approver_kind, s.approver_ref, s.assignee_id, \
     s.status, s.note, s.decided_by, s.decided_at, s.due_at, s.sign_mode, \
     (SELECT count(*) FROM workflow.workflow_request_step_approval a \
      WHERE a.step_id = s.id AND a.deleted_at IS NULL AND a.status = 'approved') AS approval_done, \
     (SELECT count(*) FROM workflow.workflow_request_step_approval a \
      WHERE a.step_id = s.id AND a.deleted_at IS NULL) AS approval_total \
     FROM workflow.workflow_request_step s";

pub(crate) async fn load_request_for_update(
    tx: &mut TenantTx,
    user: &CurrentUser,
    id: Uuid,
) -> Result<RequestHead, AppError> {
    let sql = format!(
        "SELECT w.code, w.status, w.current_step_no, w.created_by \
         FROM workflow.workflow_request w \
         WHERE w.id = $1 AND w.tenant_id = $2 AND w.deleted_at IS NULL {} FOR UPDATE",
        visible_sql("$3", "$4", "$5")
    );
    sqlx::query_as(&sql)
        .bind(id)
        .bind(user.tenant_id)
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(AppError::NotFound)
}

pub(crate) async fn load_current_step(
    tx: &mut TenantTx,
    user: &CurrentUser,
    request_id: Uuid,
    step_no: i32,
) -> Result<StepHead, AppError> {
    sqlx::query_as(
        "SELECT id, approver_kind, approver_ref, assignee_id, sign_mode \
         FROM workflow.workflow_request_step \
         WHERE tenant_id = $1 AND request_id = $2 AND step_no = $3 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(user.tenant_id)
    .bind(request_id)
    .bind(step_no)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| AppError::Validation("当前审批步骤缺失".into()))
}

pub(crate) async fn user_exists_active(
    tx: &mut TenantTx,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<bool, AppError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sys.sys_user WHERE id = $1 AND tenant_id = $2 \
         AND status = 'active' AND deleted_at IS NULL)",
    )
    .bind(user_id)
    .bind(tenant_id)
    .fetch_one(&mut **tx)
    .await?)
}

/// 当前用户是否为当前步审批人（single 指派/角色成员，或多签审批行持有人）。
pub(crate) async fn is_current_approver(
    tx: &mut TenantTx,
    user: &CurrentUser,
    step: &StepHead,
) -> Result<bool, AppError> {
    if user.is_super_admin() {
        return Ok(true);
    }
    if matches!(step.sign_mode.as_str(), "any" | "all") {
        return Ok(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM workflow.workflow_request_step_approval \
             WHERE step_id = $1 AND user_id = $2 AND status = 'pending' AND deleted_at IS NULL)",
        )
        .bind(step.id)
        .bind(user.user_id)
        .fetch_one(&mut **tx)
        .await?);
    }
    if let Some(assignee) = step.assignee_id {
        return Ok(assignee == user.user_id);
    }
    match step.approver_kind.as_str() {
        "user" => Ok(step.approver_ref == user.user_id),
        "role" => Ok(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM sys.sys_user_role ur \
             JOIN sys.sys_role r ON r.id = ur.role_id \
             WHERE ur.user_id = $1 AND ur.role_id = $2 AND r.tenant_id = $3 AND r.deleted_at IS NULL)",
        )
        .bind(user.user_id)
        .bind(step.approver_ref)
        .bind(user.tenant_id)
        .fetch_one(&mut **tx)
        .await?),
        _ => Ok(false),
    }
}

pub(crate) async fn fetch_step_vo(
    tx: &mut TenantTx,
    tenant_id: Uuid,
    step_id: Uuid,
) -> Result<RequestStepVo, AppError> {
    let sql =
        format!("{STEP_SELECT} WHERE s.tenant_id = $1 AND s.id = $2 AND s.deleted_at IS NULL");
    Ok(sqlx::query_as(&sql)
        .bind(tenant_id)
        .bind(step_id)
        .fetch_one(&mut **tx)
        .await?)
}

pub(crate) async fn record_history(
    tx: &mut TenantTx,
    user: &CurrentUser,
    item: &WorkflowRequestVo,
    to_status: &str,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO workflow.workflow_request_decision \
         (id, tenant_id, request_id, request_version, from_status, to_status, note, created_at, created_by) \
         VALUES ($1, $2, $3, $4, 'pending', $5, $6, COALESCE($7, now()), $8)",
    )
    .bind(Uuid::now_v7())
    .bind(user.tenant_id)
    .bind(item.id)
    .bind(item.version)
    .bind(to_status)
    .bind(&item.decision_note)
    .bind(item.decided_at)
    .bind(user.user_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
