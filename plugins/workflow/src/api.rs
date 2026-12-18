//! 审批流 HTTP 接口处理器（列表、统计、详情、发起、决议流转）。
//!
//! 边界：只做参数绑定、权限与数据范围校验、事务提交与审计记录；
//! 领域校验规则统一位于 [`crate::model`]。

use crate::model::{CreateWorkflowRequest, WorkflowQuery, WorkflowRequestVo};
use crate::perm;
use kernel::prelude::*;
use kernel::response::{Page, PageMeta};

pub(crate) use crate::api_visible::{
    __path_request_stats, request_stats, scope_sql, view_sql, visible_sql,
};

/// 分页查询审批单列表（带数据范围过滤）。
#[utoipa::path(
    get,
    path = "/api/workflow/requests",
    tag = "workflow",
    params(
        ("page" = Option<u64>, Query, description = "页码"),
        ("size" = Option<u64>, Query, description = "每页条数"),
        ("status" = Option<String>, Query, description = "状态"),
        ("bizType" = Option<String>, Query, description = "业务类型"),
        ("keyword" = Option<String>, Query, description = "关键字"),
        ("view" = Option<String>, Query, description = "视图: todo/initiated/handled/all")
    ),
    responses((status = 200, description = "审批单分页列表", body = ApiResponse<Page<WorkflowRequestVo>>))
)]
pub async fn list_requests(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Query(q): Query<WorkflowQuery>,
) -> ApiResult<Page<WorkflowRequestVo>> {
    perm::require(&user, perm::REQUEST_LIST)?;
    let scope = format!(
        "{}{}",
        visible_sql("$2", "$3", "$4"),
        view_sql(q.view.as_deref(), "$3", &user)
    );
    let kw = q
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{s}%"));
    let status = q.status.as_deref().filter(|s| !s.is_empty());
    let biz_type = q.biz_type.as_deref().filter(|s| !s.is_empty());

    let where_clause = format!(
        "WHERE w.tenant_id = $1 AND w.deleted_at IS NULL
           AND ($5::text IS NULL OR w.status = $5)
           AND ($6::text IS NULL OR w.biz_type = $6)
           AND ($7::text IS NULL OR w.code ILIKE $7 OR w.title ILIKE $7)
           {scope}"
    );
    let actions = crate::api_visible::actions_sql("$3", &user);
    let list_sql = format!(
        "SELECT w.id, w.code, w.title, w.biz_type, w.biz_id, w.status, w.amount_cents,
                w.remark, w.decision_note, w.decided_by, w.decided_at,
                w.created_by, w.created_at, w.version, w.flow_id, w.current_step_no, w.total_steps,
                (SELECT COALESCE(u.display_name, u.username) FROM sys.sys_user u WHERE u.id = w.created_by) AS created_by_name,
                (SELECT COALESCE(u.display_name, u.username) FROM sys.sys_user u WHERE u.id = w.decided_by) AS decided_by_name, {actions} AS available_actions
         FROM workflow.workflow_request w {where_clause}
         ORDER BY w.created_at DESC, w.id LIMIT $8 OFFSET $9"
    );
    let rows = sqlx::query_as::<_, WorkflowRequestVo>(&list_sql)
        .bind(user.tenant_id)
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .bind(status)
        .bind(biz_type)
        .bind(kw.as_deref())
        .bind(q.page.limit())
        .bind(q.page.offset())
        .fetch_all(&mut *tx)
        .await?;

    let count_sql = format!("SELECT count(*) FROM workflow.workflow_request w {where_clause}");
    let total: i64 = sqlx::query_scalar(&count_sql)
        .bind(user.tenant_id)
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .bind(status)
        .bind(biz_type)
        .bind(kw.as_deref())
        .fetch_one(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(ApiResponse::new(Page {
        data: rows,
        page: PageMeta::new(q.page.page(), q.page.size(), total as u64),
    }))
}

/// 查询审批单详情（越权或不存在统一返回 404）。
#[utoipa::path(
    get,
    path = "/api/workflow/requests/{id}",
    tag = "workflow",
    params(("id" = Uuid, Path, description = "审批单 ID")),
    responses((status = 200, description = "审批单详情", body = ApiResponse<WorkflowRequestVo>))
)]
pub async fn get_request(
    State(_state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> ApiResult<WorkflowRequestVo> {
    perm::require(&user, perm::REQUEST_GET)?;
    let actions = crate::api_visible::actions_sql("$4", &user);
    let sql = format!(
        r#"
        SELECT w.id, w.code, w.title, w.biz_type, w.biz_id, w.status, w.amount_cents,
               w.remark, w.decision_note, w.decided_by, w.decided_at,
               w.created_by, w.created_at, w.version, w.flow_id, w.current_step_no, w.total_steps,
               (SELECT COALESCE(u.display_name, u.username) FROM sys.sys_user u WHERE u.id = w.created_by) AS created_by_name,
               (SELECT COALESCE(u.display_name, u.username) FROM sys.sys_user u WHERE u.id = w.decided_by) AS decided_by_name, {actions} AS available_actions
        FROM workflow.workflow_request w
        WHERE w.id = $1 AND w.tenant_id = $2 AND w.deleted_at IS NULL
          {}
        "#,
        visible_sql("$3", "$4", "$5")
    );
    let item = sqlx::query_as::<_, WorkflowRequestVo>(&sql)
        .bind(id)
        .bind(user.tenant_id)
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(AppError::NotFound)?;

    tx.commit().await?;
    Ok(ApiResponse::new(item))
}

/// 发起审批单。
#[utoipa::path(
    post,
    path = "/api/workflow/requests",
    tag = "workflow",
    request_body = CreateWorkflowRequest,
    responses((status = 200, description = "创建成功", body = ApiResponse<WorkflowRequestVo>))
)]
pub async fn create_request(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Json(req): Json<CreateWorkflowRequest>,
) -> ApiResult<WorkflowRequestVo> {
    perm::require(&user, perm::REQUEST_ADD)?;
    req.validate()?;

    // 多级流程：同事务加载定义并快照步骤（定义后续变更不影响本单）。
    let (flow_id, total_steps, flow_steps) = match req.flow_id {
        Some(fid) => {
            let (flow, steps) =
                crate::flows::load_enabled_flow(&mut tx, user.tenant_id, fid, req.biz_type.trim())
                    .await?;
            (Some(flow.id), steps.len() as i32, steps)
        }
        None => (None, 0, Vec::new()),
    };
    // 条件分支：首个未被金额条件跳过的步骤为当前步；全跳过则建单即通过。
    let first_applicable = flow_steps
        .iter()
        .find(|s| !crate::flows::step_skipped_by_condition(s, req.amount_cents))
        .map(|s| s.step_no);
    let all_skipped = total_steps > 0 && first_applicable.is_none();
    let request_id = Uuid::now_v7();
    let item = sqlx::query_as::<_, WorkflowRequestVo>(
        r#"
        INSERT INTO workflow.workflow_request
            (id, tenant_id, code, title, biz_type, biz_id, status, amount_cents, remark,
             owner_id, dept_id, created_by, flow_id, current_step_no, total_steps)
        VALUES ($1, $2, $3, $4, $5, $6, 'pending', $7, $8, $9, $10, $9, $11, $12, $13)
        RETURNING id, code, title, biz_type, biz_id, status, amount_cents,
                  remark, decision_note, decided_by, decided_at, created_by, created_at, version,
                  flow_id, current_step_no, total_steps
        "#,
    )
    .bind(request_id)
    .bind(user.tenant_id)
    .bind(req.code.trim())
    .bind(req.title.trim())
    .bind(req.biz_type.trim())
    .bind(
        req.biz_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
    )
    .bind(req.amount_cents)
    .bind(
        req.remark
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
    )
    .bind(user.user_id)
    .bind(user.dept_id)
    .bind(flow_id)
    .bind(first_applicable)
    .bind(total_steps)
    .fetch_one(&mut *tx)
    .await?;

    if !flow_steps.is_empty() {
        crate::flows::insert_request_steps(
            &mut tx,
            user.tenant_id,
            request_id,
            user.user_id,
            &flow_steps,
            req.amount_cents,
        )
        .await?;
    }
    // 全条件跳过：无审批人，直接通过并留决议历史（版本号按建单版 1）。
    let mut item = item;
    if all_skipped {
        sqlx::query(
            "UPDATE workflow.workflow_request SET status = 'approved', decided_by = $2, \
             decided_at = now(), version = version + 1 WHERE id = $1",
        )
        .bind(request_id)
        .bind(user.user_id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO workflow.workflow_request_decision \
             (id, tenant_id, request_id, request_version, from_status, to_status, note, created_by) \
             VALUES ($1, $2, $3, $4, 'pending', 'approved', '全部步骤因金额条件跳过，自动通过', $5)",
        )
        .bind(Uuid::now_v7())
        .bind(user.tenant_id)
        .bind(request_id)
        .bind(item.version + 1)
        .bind(user.user_id)
        .execute(&mut *tx)
        .await?;
        item.status = "approved".to_string();
        item.version += 1;
    }
    kernel::outbox::record(
        &mut tx,
        user.tenant_id,
        user.user_id,
        "workflow.request.created",
        Some("workflow_request"),
        Some(&request_id.to_string()),
        serde_json::json!({ "code": item.code, "bizType": item.biz_type, "bizId": item.biz_id, "amountCents": item.amount_cents }),
    )
    .await?;
    tx.commit().await?;
    kernel::audit::record_user(
        &state.db,
        &user,
        "workflow.request.create",
        "workflow_request",
        Some(&item.id.to_string()),
        Some(serde_json::json!({ "code": item.code, "bizType": item.biz_type, "amountCents": item.amount_cents })),
    )
    .await;
    Ok(ApiResponse::new(item))
}
