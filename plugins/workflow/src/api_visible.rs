//! 审批可见性谓词（从 `api` 拆出，控制单文件行数，P0-3）：
//! 发起数据范围 ∪ 流程参与人 ∪ 历史经办人，并提供四类视图过滤。

/// 步骤参与人谓词（`s` 为步骤行）：指派人、user 型审批人、role 成员或会签/或签持有人。
fn participant_sql(user_idx: &str) -> String {
    format!(
        "(s.assignee_id = {u} \
         OR (s.assignee_id IS NULL AND s.approver_kind = 'user' AND s.approver_ref = {u}) \
         OR (s.approver_kind = 'role' AND EXISTS (SELECT 1 FROM sys.sys_user_role ur \
             JOIN sys.sys_role r ON r.id = ur.role_id \
             WHERE ur.user_id = {u} AND ur.role_id = s.approver_ref \
               AND r.tenant_id = w.tenant_id AND r.deleted_at IS NULL)) \
         OR EXISTS (SELECT 1 FROM workflow.workflow_request_step_approval a \
             WHERE a.step_id = s.id AND a.user_id = {u} AND a.deleted_at IS NULL))",
        u = user_idx
    )
}

/// 可见性谓词：发起数据范围 ∪ 流程参与人 ∪ 历史经办人（P0-3 跨部门死锁修复）。
/// 复用既有 `$scope/$user/$dept` 绑定，无新增参数；无任何关系返回不命中即 404。
pub(crate) fn visible_sql(scope: &str, user_idx: &str, dept_idx: &str) -> String {
    let base = scope_sql(scope, user_idx, dept_idx);
    let inner = base
        .trim()
        .strip_prefix("AND")
        .unwrap_or(base.trim())
        .trim();
    format!(
        "AND ( {inner} \
         OR EXISTS (SELECT 1 FROM workflow.workflow_request_step s \
             WHERE s.request_id = w.id AND s.tenant_id = w.tenant_id AND s.deleted_at IS NULL \
               AND {part}) \
         OR EXISTS (SELECT 1 FROM workflow.workflow_request_decision d \
             WHERE d.request_id = w.id AND d.tenant_id = w.tenant_id AND d.created_by = {u}))",
        part = participant_sql(user_idx),
        u = user_idx
    )
}

/// 待处理不同于历史参与：会签只看未表态行；单签转交后不再匹配原角色。
fn assigned_sql(u: &str) -> String {
    format!(
        r#"EXISTS (SELECT 1 FROM workflow.workflow_request_step s
        WHERE s.request_id = w.id AND s.tenant_id = w.tenant_id AND s.deleted_at IS NULL
          AND s.step_no = w.current_step_no AND s.status = 'pending'
          AND CASE WHEN s.sign_mode IN ('any','all') THEN EXISTS (
              SELECT 1 FROM workflow.workflow_request_step_approval a
              WHERE a.tenant_id = w.tenant_id AND a.step_id = s.id AND a.user_id = {u}
                AND a.deleted_at IS NULL AND a.status = 'pending')
            WHEN s.assignee_id IS NOT NULL THEN s.assignee_id = {u}
            WHEN s.approver_kind = 'user' THEN s.approver_ref = {u}
            ELSE s.approver_kind = 'role' AND EXISTS (
                SELECT 1 FROM sys.sys_user_role ur JOIN sys.sys_role r ON r.id = ur.role_id
                WHERE ur.user_id = {u} AND r.id = s.approver_ref AND r.tenant_id = w.tenant_id
                  AND r.deleted_at IS NULL) END)"#
    )
}

/// 返回列表/详情的动作投影，参数位置只由内部调用者指定。单级沿用原决议范围。
pub(crate) fn actions_sql(u: &str, user: &CurrentUser) -> String {
    if !user.has_permission(perm::REQUEST_APPROVE) {
        return "ARRAY[]::text[]".into();
    }
    let admin = user.is_super_admin();
    let assigned = assigned_sql(u);
    format!(
        r#"CASE WHEN w.status <> 'pending' THEN ARRAY[]::text[]
        WHEN w.total_steps = 0 THEN ARRAY['approve','reject','cancel']
        WHEN w.created_by = {u} AND NOT {admin} THEN ARRAY['cancel','addSign']
        WHEN {admin} THEN ARRAY['approve','reject','cancel','transfer','addSign']
        WHEN {assigned} THEN ARRAY['approve','reject','transfer','addSign']
        ELSE ARRAY[]::text[] END"#
    )
}

/// 按视图生成追加过滤（todo/initiated/handled/all；未知值按 all）。
pub(crate) fn view_sql(view: Option<&str>, user_idx: &str, user: &CurrentUser) -> String {
    match view {
        Some("todo") if !user.has_permission(perm::REQUEST_APPROVE) => "AND FALSE".into(),
        Some("todo") => format!(
            "AND w.status = 'pending' AND (w.created_by <> {user_idx} OR {}) AND {}",
            user.is_super_admin(),
            assigned_sql(user_idx)
        ),
        Some("initiated") => format!("AND w.owner_id = {user_idx}"),
        Some("handled") => format!(
            "AND EXISTS (SELECT 1 FROM workflow.workflow_request_decision d \
             WHERE d.request_id = w.id AND d.tenant_id = w.tenant_id AND d.created_by = {user_idx})"
        ),
        _ => String::new(),
    }
}

/// 数据权限 SQL 片段（复用内核统一实现，按 `w.owner_id`/`w.dept_id` 过滤）。
pub(crate) fn scope_sql(scope: &str, user_idx: &str, dept_idx: &str) -> String {
    kernel::scope::condition("w", scope, user_idx, dept_idx)
}

use axum::extract::State;
use kernel::prelude::*;

use crate::model::WorkflowStatsVo;
use crate::perm;

/// 统计当前用户可见范围内的审批单各状态数量。
#[utoipa::path(
    get,
    path = "/api/workflow/requests/stats",
    tag = "workflow",
    responses((status = 200, description = "审批单状态统计", body = ApiResponse<WorkflowStatsVo>))
)]
pub(crate) async fn request_stats(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
) -> ApiResult<WorkflowStatsVo> {
    perm::require(&user, perm::REQUEST_LIST)?;
    let sql = format!(
        r#"
        SELECT count(*)::bigint AS total,
               count(*) FILTER (WHERE w.status = 'pending')::bigint AS pending,
               count(*) FILTER (WHERE w.status = 'approved')::bigint AS approved,
               count(*) FILTER (WHERE w.status = 'rejected')::bigint AS rejected,
               count(*) FILTER (WHERE w.status = 'cancelled')::bigint AS cancelled
        FROM workflow.workflow_request w
        WHERE w.tenant_id = $1 AND w.deleted_at IS NULL
          {}
        "#,
        visible_sql("$2", "$3", "$4")
    );
    let stats = sqlx::query_as::<_, WorkflowStatsVo>(&sql)
        .bind(user.tenant_id)
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(ApiResponse::new(stats))
}
