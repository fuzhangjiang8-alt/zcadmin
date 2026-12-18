//! 后台文档：只对平台超管返回当前构建内置的文档快照，不暴露静态目录或文件读取接口。
use axum::http::{header, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use serde::Serialize;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::response::ApiResponse;
use crate::state::AppState;
use crate::system::require_platform;

/// 注册文档读取路由，复用系统管理的两个 API 前缀。
pub(crate) fn router() -> Router<AppState> {
    Router::new().route("/documents", get(system_documents))
}

/// 一份可在后台检索的 Markdown 文档；不包含服务器绝对路径。
#[derive(Serialize, utoipa::ToSchema)]
pub struct SystemDocument {
    /// 相对 docs 根目录的唯一文档路径。
    path: &'static str,
    /// Markdown 正文，客户端不得作为原始 HTML 执行。
    content: &'static str,
}

static DOCUMENTS: &[SystemDocument] = include!(concat!(env!("OUT_DIR"), "/documents.rs"));

/// 系统文档库：平台超级管理员一次读取当前版本，供浏览器本地全文检索。
#[utoipa::path(
    get, path = "/api/system/documents", tag = "system",
    responses(
        (status = 200, description = "当前版本的文档清单与正文", body = ApiResponse<Vec<SystemDocument>>),
        (status = 403, description = "仅平台超级管理员可见")
    )
)]
async fn system_documents(user: CurrentUser) -> Result<Response, AppError> {
    require_platform(&user)?;
    let mut response = ApiResponse::new(DOCUMENTS).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 普通审计权限不能读取部署资料；超管响应只包含内置文档，并禁止代理缓存。
    #[tokio::test]
    async fn documents_are_platform_only() {
        let mut user = CurrentUser {
            user_id: uuid::Uuid::nil(),
            tenant_id: uuid::Uuid::nil(),
            dept_id: None,
            data_scope: "all".into(),
            username: "reader".into(),
            permissions: vec![crate::perms::AUDIT_LIST.into()],
            session_id: None,
            must_change_password: false,
            authenticated_at: chrono::Utc::now(),
            stepped_up_at: None,
            ip: None,
            user_agent: None,
        };
        assert!(matches!(
            system_documents(user.clone()).await,
            Err(AppError::Forbidden)
        ));
        user.permissions = vec!["*".into()];
        let response = system_documents(user).await.unwrap();
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        for name in ["数据库表文档.md", "接口文档.md", "文档目录.md"] {
            assert!(DOCUMENTS
                .iter()
                .any(|d| d.path == name && !d.content.is_empty()));
        }
    }
}
