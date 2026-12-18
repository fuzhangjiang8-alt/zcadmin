//! 菜单窄字段更新。所有管理操作按租户串行，排序以用户实际看到的同级顺序作并发条件。
use crate::prelude::*;
use crate::system::require_perm;
use serde::Deserialize;
use std::collections::HashSet;

/// 锁定当前租户的菜单写操作；事务结束时释放，失败返回数据库错误。
pub(crate) async fn lock_menu(tx: &mut TenantTx, tenant: Uuid) -> Result<(), AppError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('menu:' || $1::text,0))")
        .bind(tenant.to_string())
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// 同级排序，根菜单的 parentId 为 null。
#[derive(Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Reorder {
    /// 同级菜单的父节点。
    parent_id: Option<Uuid>,
    /// 客户端打开页面时的顺序，避免覆盖并行修改。
    expected_ids: Vec<Uuid>,
    /// 调整后的完整顺序。
    ordered_ids: Vec<Uuid>,
}

/// 仅切换菜单显示状态，不提交名称、排序或权限字段。
#[derive(Deserialize, utoipa::ToSchema)]
pub(crate) struct Visibility {
    /// 是否可见。
    visible: bool,
}

// 拒绝重复、遗漏、额外成员和过大的批量请求。
fn validate_order(req: &Reorder) -> Result<(), AppError> {
    let n = req.expected_ids.len();
    let expected: HashSet<_> = req.expected_ids.iter().collect();
    if !(2..=1000).contains(&n)
        || req.ordered_ids.len() != n
        || expected.len() != n
        || expected != req.ordered_ids.iter().collect()
    {
        return Err(AppError::Validation(
            "请提交 2 至 1000 个不重复的同级菜单".into(),
        ));
    }
    Ok(())
}

/// 在单个事务校验同级成员并只改排序；并发变化返回冲突，成功返回更新数量。
async fn save_order(tx: &mut TenantTx, tenant: Uuid, req: &Reorder) -> Result<u64, AppError> {
    validate_order(req)?;
    lock_menu(tx, tenant).await?;
    let current: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM sys.sys_menu WHERE tenant_id=$1 AND parent_id IS NOT DISTINCT FROM $2 ORDER BY sort,id FOR UPDATE")
        .bind(tenant).bind(req.parent_id).fetch_all(&mut **tx).await?;
    if current != req.expected_ids {
        return Err(AppError::Conflict("同级菜单已变化，请刷新后重试".into()));
    }
    let changed = sqlx::query("UPDATE sys.sys_menu m SET sort=(v.pos*10)::int FROM unnest($2::uuid[]) WITH ORDINALITY AS v(id,pos) WHERE m.tenant_id=$1 AND m.id=v.id AND m.sort IS DISTINCT FROM v.pos*10")
        .bind(tenant).bind(&req.ordered_ids).execute(&mut **tx).await?;
    Ok(changed.rows_affected())
}

/// 提交当前用户所属租户的完整同级顺序；成功记一条审计，返回更新数量。
#[utoipa::path(put, path="/api/system/menus/reorder",tag="system",request_body=Reorder,
 responses((status=200,description="更新数量",body=ApiResponse<u64>),(status=409,description="顺序已变化")))]
pub(crate) async fn reorder(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Json(req): Json<Reorder>,
) -> ApiResult<u64> {
    require_perm(&user, crate::perms::MENU_EDIT)?;
    let n = save_order(&mut tx, user.tenant_id, &req).await?;
    tx.commit().await?;
    crate::audit::record_user(&state.db,&user,"system.menu.reorder","sys_menu",None,
        Some(serde_json::json!({"parentId":req.parent_id,"before":req.expected_ids,"after":req.ordered_ids}))).await;
    Ok(ApiResponse::new(n))
}

/// 按租户和菜单 ID 更新显隐，找不到返回 404，成功审计并返回最终状态。
#[utoipa::path(put, path="/api/system/menus/{id}/visibility",tag="system",params(("id"=Uuid,Path,description="菜单 ID")),request_body=Visibility,
 responses((status=200,description="当前显隐",body=ApiResponse<bool>)))]
pub(crate) async fn visibility(
    State(state): State<AppState>,
    user: CurrentUser,
    mut tx: TenantTx,
    Path(id): Path<Uuid>,
    Json(req): Json<Visibility>,
) -> ApiResult<bool> {
    require_perm(&user, crate::perms::MENU_EDIT)?;
    lock_menu(&mut tx, user.tenant_id).await?;
    let visible: bool = sqlx::query_scalar(
        "UPDATE sys.sys_menu SET visible=$3 WHERE tenant_id=$1 AND id=$2 RETURNING visible",
    )
    .bind(user.tenant_id)
    .bind(id)
    .bind(req.visible)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;
    tx.commit().await?;
    crate::audit::record_user(
        &state.db,
        &user,
        "system.menu.visibility",
        "sys_menu",
        Some(&id.to_string()),
        Some(serde_json::json!({"visible":visible})),
    )
    .await;
    Ok(ApiResponse::new(visible))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 仅允许相同成员的排列。
    #[test]
    fn complete_permutation_only() {
        let a = Uuid::now_v7();
        let b = Uuid::now_v7();
        let mut req = Reorder {
            parent_id: None,
            expected_ids: vec![a, b],
            ordered_ids: vec![b, a],
        };
        assert!(validate_order(&req).is_ok());
        for ids in [vec![a], vec![a, a], vec![a, Uuid::now_v7()]] {
            req.ordered_ids = ids;
            assert!(validate_order(&req).is_err());
        }
    }

    /// 在隔离库重排同级，旧顺序应返回冲突且不得影响子级、标题或显隐。
    #[sqlx::test(migrations = false)]
    #[ignore = "需要可建库的测试 DATABASE_URL"]
    async fn stale_order_is_atomic(pool: sqlx::PgPool) -> anyhow::Result<()> {
        let tenant = Uuid::now_v7();
        let a = Uuid::now_v7();
        let b = Uuid::now_v7();
        let child = Uuid::now_v7();
        sqlx::raw_sql("CREATE SCHEMA sys; CREATE TABLE sys.sys_menu(id uuid PRIMARY KEY, tenant_id uuid, parent_id uuid, title text, visible boolean, sort integer);").execute(&pool).await?;
        let mut tx = TenantTx::begin_tenant(&pool, tenant).await?;
        sqlx::query("INSERT INTO sys.sys_menu VALUES($1,$4,NULL,'a',false,1),($2,$4,NULL,'b',true,2),($3,$4,$1,'child',true,3)")
            .bind(a).bind(b).bind(child).bind(tenant).execute(&mut *tx).await?;
        let request = Reorder {
            parent_id: None,
            expected_ids: vec![a, b],
            ordered_ids: vec![b, a],
        };
        assert_eq!(save_order(&mut tx, tenant, &request).await?, 2);
        tx.commit().await?;
        let mut stale = TenantTx::begin_tenant(&pool, tenant).await?;
        assert!(matches!(
            save_order(&mut stale, tenant, &request).await,
            Err(AppError::Conflict(_))
        ));
        stale.rollback().await?;
        let result: Vec<(String, bool, i32)> =
            sqlx::query_as("SELECT title,visible,sort FROM sys.sys_menu ORDER BY sort")
                .fetch_all(&pool)
                .await?;
        assert_eq!(
            result,
            vec![
                ("child".into(), true, 3),
                ("b".into(), true, 10),
                ("a".into(), false, 20)
            ]
        );
        Ok(())
    }
}
