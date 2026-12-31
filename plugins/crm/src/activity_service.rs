//! CRM 跟进记录业务服务，负责校验、幂等和审计前的领域操作。

use crate::activity_repository;
use crate::activity_types::{ActivityVo, CreateActivityRequest, ACTIVITY_TYPES};
use kernel::prelude::*;
use sqlx::PgConnection;

/// 校验创建跟进记录的业务字段。
pub fn validate_create(req: &CreateActivityRequest) -> Result<(), AppError> {
    if !ACTIVITY_TYPES.contains(&req.activity_type.trim()) {
        return Err(AppError::Validation("非法的跟进类型".into()));
    }
    if req.subject.trim().is_empty() || req.subject.chars().count() > 128 {
        return Err(AppError::Validation(
            "跟进标题长度必须为 1~128 个字符".into(),
        ));
    }
    if req.content.chars().count() > 4000 {
        return Err(AppError::Validation("跟进内容最长 4000 个字符".into()));
    }
    if req.idempotency_key.trim().is_empty() || req.idempotency_key.chars().count() > 128 {
        return Err(AppError::Validation("幂等键长度必须为 1~128 个字符".into()));
    }
    Ok(())
}

/// 创建跟进记录，重复幂等键返回首次创建的记录。
///
/// 失败语义：客户不可见返回 404；幂等键已用于其他客户返回 409，
/// 避免把另一客户的记录当作本次创建结果返回。
pub async fn create(
    conn: &mut PgConnection,
    user: &CurrentUser,
    req: &CreateActivityRequest,
) -> Result<ActivityVo, AppError> {
    validate_create(req)?;
    crate::api::ensure_customer_visible(conn, user, req.customer_id).await?;
    let id = Uuid::now_v7();
    if activity_repository::insert(conn, user, req, id)
        .await?
        .is_some()
    {
        return activity_repository::find_by_id(conn, user, id)
            .await?
            .ok_or(AppError::NotFound);
    }
    let existing = activity_repository::find_by_idempotency(conn, user, req.idempotency_key.trim())
        .await?
        .ok_or(AppError::NotFound)?;
    if existing.customer_id != req.customer_id {
        return Err(AppError::Conflict("幂等键已用于其他客户的跟进记录".into()));
    }
    Ok(existing)
}

/// 将下一次联系标记为已完成；已完成的记录重复调用直接返回当前状态。
///
/// 失败语义：记录不可见返回 404；`expectedVersion` 与当前版本不一致返回 409；
/// 记录本身没有待完成的下一次联系返回 400。
pub async fn complete(
    conn: &mut PgConnection,
    user: &CurrentUser,
    id: Uuid,
    expected_version: Option<i64>,
) -> Result<ActivityVo, AppError> {
    if activity_repository::complete(conn, user, id, expected_version)
        .await?
        .is_some()
    {
        return activity_repository::find_by_id(conn, user, id)
            .await?
            .ok_or(AppError::NotFound);
    }
    let current = activity_repository::find_by_id(conn, user, id)
        .await?
        .ok_or(AppError::NotFound)?;
    if expected_version.is_some_and(|expected| expected != current.version) {
        return Err(AppError::Conflict("跟进记录已变更，请刷新后重试".into()));
    }
    match current.next_action_status.as_str() {
        "completed" => Ok(current),
        "pending" => Err(AppError::Conflict("跟进记录已变更，请刷新后重试".into())),
        _ => Err(AppError::Validation(
            "该跟进记录没有待完成的下一次联系".into(),
        )),
    }
}
