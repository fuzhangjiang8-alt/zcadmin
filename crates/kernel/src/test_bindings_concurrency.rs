//! 同一用户同时从空集合开始绑定不同角色：只有一笔应成功，另一笔须明确冲突。
use super::*;
use sqlx::PgPool;

/// 初始化独立测试库；模拟操作人无需真实凭据。
async fn prepare(pool: &PgPool) -> (CurrentUser, Uuid, Uuid, Uuid) {
    crate::db::ensure_schema(pool, "sys").await.unwrap();
    crate::db::run_migrations(pool, "sys", &sqlx::migrate!("./migrations"))
        .await
        .unwrap();
    let (t, u, a, b) = (
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
    );
    sqlx::query("INSERT INTO sys.sys_tenant(id,code,name) VALUES($1,'binding-fixture','Fixture')")
        .bind(t)
        .execute(pool)
        .await
        .unwrap();
    let mut tx = TenantTx::begin_tenant(pool, t).await.unwrap();
    sqlx::query(
        "INSERT INTO sys.sys_user(id,tenant_id,username,display_name,password_hash,status)
        VALUES($1,$2,'test','test','','disabled')",
    )
    .bind(u)
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sys.sys_role(id,tenant_id,code,name) VALUES($1,$3,'a','A'),($2,$3,'b','B')",
    )
    .bind(a)
    .bind(b)
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let actor = CurrentUser {
        user_id: Uuid::now_v7(),
        tenant_id: t,
        dept_id: None,
        data_scope: "all".into(),
        username: "operator".into(),
        permissions: vec![crate::perms::USER_EDIT.into()],
        session_id: None,
        must_change_password: false,
        authenticated_at: chrono::Utc::now(),
        stepped_up_at: None,
        ip: None,
        user_agent: None,
    };
    (actor, u, a, b)
}

/// 两连接各自用完整快照替换；失败直接回滚。
async fn save(
    pool: &PgPool,
    actor: &CurrentUser,
    target: Uuid,
    role: Uuid,
) -> Result<(), AppError> {
    let mut tx = TenantTx::begin(pool, actor.tenant_id, actor.user_id).await?;
    Binding::Roles
        .replace(&mut tx, actor, target, Some(vec![]), &[role])
        .await?;
    tx.commit().await
}

#[sqlx::test(migrations = false)]
#[ignore = "需要可建库的独立 PostgreSQL 测试环境"]
async fn only_one_writer_can_replace_empty_snapshot(pool: PgPool) {
    let (actor, target, a, b) = prepare(&pool).await;
    let (one, two) = tokio::join!(
        save(&pool, &actor, target, a),
        save(&pool, &actor, target, b)
    );
    let winner = match (one, two) {
        (Ok(()), Err(AppError::Conflict(_))) => a,
        (Err(AppError::Conflict(_)), Ok(())) => b,
        result => panic!("绑定并发结果异常: {result:?}"),
    };
    let mut tx = TenantTx::begin_tenant(&pool, actor.tenant_id)
        .await
        .unwrap();
    assert_eq!(
        Binding::Roles
            .current(&mut tx, actor.tenant_id, target)
            .await
            .unwrap(),
        vec![winner]
    );
}
