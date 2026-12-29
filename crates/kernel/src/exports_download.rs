//! 导出文件下载。
//!
//! # 为什么单独成文件
//!
//! 任务创建/列表/删除是「任务管理」（JSON 接口），下载是「字节流 + 头部拼装」，
//! 两者的失败模型与关注点都不同；放在一起会让 `exports_api` 很快超过 300 行。
//!
//! # 安全边界
//!
//! 必须按 `tenant_id + user_id` 双条件取文件 key：导出文件里是完整业务数据，
//! 只校验租户会让同租户的其他用户拿到别人导出的内容。

use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::Response;
use uuid::Uuid;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::exports_api::ExportTaskVo;
use crate::response::ApiResponse;
use crate::state::AppState;
use crate::tenant::TenantTx;

/// 获取本人单个任务的状态。按创建时所需业务权限复核，避免翻页导致轮询错过目标。
#[utoipa::path(get,path="/api/system/export-tasks/{id}",tag="system",
    params(("id" = Uuid, Path, description="任务 id")),
    responses((status=200,description="本人任务",body=ApiResponse<ExportTaskVo>),(status=403,description="缺少对应业务权限"),(status=404,description="任务不存在")))]
pub(crate) async fn task(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
) -> Result<ApiResponse<ExportTaskVo>, AppError> {
    let row=sqlx::query_as::<_,ExportTaskVo>("SELECT id,kind,keyword,status,file_name,total_rows,error,created_at,finished_at,filters,attempts,truncated
        FROM sys.sys_export_task WHERE id=$1 AND tenant_id=$2 AND user_id=$3")
        .bind(id).bind(user.tenant_id).bind(user.user_id).fetch_optional(&mut *tx).await?.ok_or(AppError::NotFound)?;
    // 权限由启用的导出类型决定，下载和状态查询都按本次身份复核。
    let required =
        crate::exports_runner::required_permission(&state, &row.kind).ok_or(AppError::NotFound)?;
    crate::system::require_perm(&user, required)?;
    tx.commit().await?;
    Ok(ApiResponse::new(row))
}

#[derive(sqlx::FromRow)]
struct Download {
    status: String,
    file_key: Option<String>,
    file_name: Option<String>,
    kind: String,
    request_scope: Option<String>,
    request_dept_id: Option<Uuid>,
    request_sensitive: bool,
}

/// 下载本人导出文件，复核业务权限、创建时记录的数据范围、部门及用户敏感字段权限。
#[utoipa::path(
    get,
    path = "/api/system/export-tasks/{id}/download",
    tag = "system",
    params(("id" = Uuid, Path, description = "任务 id")),
    responses((status = 200, description = "xlsx 文件流"),
        (status = 403, description = "权限或数据范围变化"),
        (status = 404, description = "任务或文件不存在"),
        (status = 409, description = "任务未完成"))
)]
pub(crate) async fn download(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
    method: Method,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let file = sqlx::query_as::<_, Download>(
        "SELECT status,file_key,file_name,kind,request_scope,request_dept_id,request_sensitive FROM sys.sys_export_task WHERE id = $1 AND tenant_id = $2 AND user_id = $3",
    )
    .bind(id)
    .bind(user.tenant_id)
    .bind(user.user_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;
    tx.commit().await?;
    // 权限由启用的导出类型决定，下载和状态查询都按本次身份复核。
    let required =
        crate::exports_runner::required_permission(&state, &file.kind).ok_or(AppError::NotFound)?;
    crate::system::require_perm(&user, required)?;
    if file
        .request_scope
        .as_deref()
        .is_some_and(|scope| scope != user.data_scope || file.request_dept_id != user.dept_id)
        || (file.kind == "system.users"
            && file.request_sensitive
            && !user.has_permission(crate::perms::USER_VIEW_SENSITIVE))
    {
        return Err(AppError::Forbidden);
    }
    if file.status != "success" {
        return Err(AppError::Conflict("文件尚未生成完成".into()));
    }
    let key = file.file_key.ok_or(AppError::NotFound)?;
    let name = file.file_name.unwrap_or_else(|| "export.xlsx".to_string());
    let mut resp = state
        .storage
        .stream(&key, method, &headers)
        .await
        .map_err(AppError::Internal)?;
    if resp.status() == StatusCode::NOT_FOUND {
        return Err(AppError::NotFound);
    }
    if !resp.status().is_success() {
        return Ok(resp);
    }
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ),
    );
    if let Ok(v) = HeaderValue::from_str(&crate::files_read::content_disposition(&name)) {
        resp.headers_mut().insert(header::CONTENT_DISPOSITION, v);
    }
    Ok(resp)
}
