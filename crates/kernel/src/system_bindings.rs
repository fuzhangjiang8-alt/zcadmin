//! 全量绑定写入服务：同一主体在事务中串行，比较原集合后批量写入；提交和审计由调用方负责。
use crate::{auth::CurrentUser, error::AppError, tenant::TenantTx};
use uuid::Uuid;

/// 固定绑定类型；不接受客户端提供的表名、列名或 SQL。
#[derive(Clone, Copy)]
pub(crate) enum Binding {
    /// 用户角色。
    Roles,
    /// 用户岗位。
    Posts,
    /// 角色权限点。
    Permissions,
    /// 角色自定义部门。
    Departments,
}

/// 快照按集合比较，忽略顺序与重复；兼容未提供快照的旧客户端。
fn compare(current: &[Uuid], expected: Option<Vec<Uuid>>) -> Result<(), AppError> {
    if let Some(mut ids) = expected {
        ids.sort_unstable();
        ids.dedup();
        if ids != current {
            return Err(AppError::Conflict(
                "绑定已被其他管理员修改，请重新加载后核对".into(),
            ));
        }
    }
    Ok(())
}

impl Binding {
    /// 对租户内有效主体加行锁，之后用新的语句快照读取绑定，即使当前绑定为空也能互斥。
    async fn lock(self, tx: &mut TenantTx, tenant: Uuid, id: Uuid) -> Result<(), AppError> {
        let sql = match self {
            Self::Roles|Self::Posts=>"SELECT id FROM sys.sys_user WHERE tenant_id=$1 AND id=$2 AND deleted_at IS NULL FOR UPDATE",
            Self::Permissions|Self::Departments=>"SELECT id FROM sys.sys_role WHERE tenant_id=$1 AND id=$2 AND deleted_at IS NULL FOR UPDATE",
        };
        sqlx::query(sql)
            .bind(tenant)
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or(AppError::NotFound)?;
        Ok(())
    }

    /// 在已验证主体归属后读取完整有序集合。部门关联还须显式限定租户。
    async fn current(
        self,
        tx: &mut TenantTx,
        tenant: Uuid,
        id: Uuid,
    ) -> Result<Vec<Uuid>, AppError> {
        let sql = match self {
            Self::Roles => "SELECT role_id FROM sys.sys_user_role WHERE user_id=$1 ORDER BY role_id",
            Self::Posts => "SELECT post_id FROM sys.sys_user_post WHERE user_id=$1 ORDER BY post_id",
            Self::Permissions => "SELECT permission_id FROM sys.sys_role_permission WHERE role_id=$1 ORDER BY permission_id",
            Self::Departments => "SELECT dept_id FROM sys.sys_role_dept WHERE role_id=$1 AND tenant_id=$2 ORDER BY dept_id",
        };
        let mut query = sqlx::query_scalar(sql).bind(id);
        if matches!(self, Self::Departments) {
            query = query.bind(tenant);
        }
        Ok(query.fetch_all(&mut **tx).await?)
    }

    /// 批量核对目标归属和授权范围，不因引入新快照字段扩大可授予的权限。
    async fn validate(
        self,
        tx: &mut TenantTx,
        user: &CurrentUser,
        wanted: &[Uuid],
    ) -> Result<(), AppError> {
        let sql = match self {
            Self::Roles => "SELECT count(*) FROM sys.sys_role WHERE id=ANY($1) AND tenant_id=$2 AND deleted_at IS NULL",
            Self::Posts => "SELECT count(*) FROM sys.sys_post WHERE id=ANY($1) AND tenant_id=$2 AND deleted_at IS NULL",
            Self::Departments => "SELECT count(*) FROM sys.sys_dept WHERE id=ANY($1) AND tenant_id=$2 AND deleted_at IS NULL",
            Self::Permissions => "SELECT count(*) FROM sys.sys_permission WHERE id=ANY($1) AND ($2::bool OR scope='tenant')",
        };
        let query = sqlx::query_scalar::<_, i64>(sql).bind(wanted);
        let count = if matches!(self, Self::Permissions) {
            query.bind(user.is_super_admin())
        } else {
            query.bind(user.tenant_id)
        }
        .fetch_one(&mut **tx)
        .await?;
        if count == wanted.len() as i64 {
            return Ok(());
        }
        if matches!(self, Self::Permissions) {
            return Err(AppError::Validation(
                "包含不存在或当前身份无权授予的权限点".into(),
            ));
        }
        Err(AppError::NotFound)
    }

    /// 参数化批量覆盖，消除按每个岗位、部门或权限点反复查询与写入的开销。
    async fn write(
        self,
        tx: &mut TenantTx,
        tenant: Uuid,
        id: Uuid,
        wanted: &[Uuid],
    ) -> Result<(), AppError> {
        let (remove, add) = match self {
            Self::Roles => (
                "DELETE FROM sys.sys_user_role WHERE user_id=$1",
                "INSERT INTO sys.sys_user_role(user_id,role_id) SELECT $1,unnest($2::uuid[]) ON CONFLICT DO NOTHING",
            ),
            Self::Posts => (
                "DELETE FROM sys.sys_user_post WHERE user_id=$1",
                "INSERT INTO sys.sys_user_post(user_id,post_id) SELECT $1,unnest($2::uuid[]) ON CONFLICT DO NOTHING",
            ),
            Self::Permissions => (
                "DELETE FROM sys.sys_role_permission WHERE role_id=$1",
                "INSERT INTO sys.sys_role_permission(role_id,permission_id) SELECT $1,unnest($2::uuid[]) ON CONFLICT DO NOTHING",
            ),
            Self::Departments => (
                "DELETE FROM sys.sys_role_dept WHERE role_id=$1 AND tenant_id=$2",
                "INSERT INTO sys.sys_role_dept(role_id,dept_id,tenant_id) SELECT $1,unnest($2::uuid[]),$3 ON CONFLICT DO NOTHING",
            ),
        };
        let mut delete = sqlx::query(remove).bind(id);
        let mut insert = sqlx::query(add).bind(id).bind(wanted);
        if matches!(self, Self::Departments) {
            delete = delete.bind(tenant);
            insert = insert.bind(tenant);
        }
        delete.execute(&mut **tx).await?;
        insert.execute(&mut **tx).await?;
        Ok(())
    }

    /// 对已授权调用方比较并替换指定主体的绑定，返回审计所需原集合；冲突时不写入。
    pub(crate) async fn replace(
        self,
        tx: &mut TenantTx,
        user: &CurrentUser,
        id: Uuid,
        expected: Option<Vec<Uuid>>,
        ids: &[Uuid],
    ) -> Result<Vec<Uuid>, AppError> {
        if ids.len() > 10000 || expected.as_ref().is_some_and(|v| v.len() > 10000) {
            return Err(AppError::Validation("单次绑定不能超过 10000 项".into()));
        }
        self.lock(tx, user.tenant_id, id).await?;
        let before = self.current(tx, user.tenant_id, id).await?;
        compare(&before, expected)?;
        let mut wanted = ids.to_vec();
        wanted.sort_unstable();
        wanted.dedup();
        self.validate(tx, user, &wanted).await?;
        self.write(tx, user.tenant_id, id, &wanted).await?;
        Ok(before)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 旧客户端、无序重复、空集合与并发新增的语义必须不同。
    #[test]
    fn snapshot_is_a_set_not_an_optional_empty_list() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        assert!(compare(&[a, b], None).is_ok());
        assert!(compare(&[a, b], Some(vec![b, a, b])).is_ok());
        assert!(matches!(
            compare(&[a], Some(vec![])),
            Err(AppError::Conflict(_))
        ));
        assert!(matches!(
            compare(&[], Some(vec![b])),
            Err(AppError::Conflict(_))
        ));
    }
}

#[cfg(test)]
#[path = "test_bindings_concurrency.rs"]
mod concurrency;
