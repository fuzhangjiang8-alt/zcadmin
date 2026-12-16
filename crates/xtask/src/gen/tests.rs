//! 生成器单元测试：迁移/Rust 生成内容与配置校验拒绝逻辑。

use super::*;

fn sample() -> SchemaFile {
    SchemaFile {
        entity: Entity {
            plugin: "crm".into(),
            table: "contact".into(),
            name: "联系人".into(),
            route: "/contacts".into(),
            owner_field: Some("owner_id".into()),
            dept_field: Some("dept_id".into()),
        },
        field: vec![
            Field {
                name: "name".into(),
                ty: "string".into(),
                length: Some(64),
                required: true,
                list: true,
                search: Some("ct".into()),
                auto: false,
            },
            Field {
                name: "owner_id".into(),
                ty: "uuid".into(),
                length: None,
                required: true,
                list: false,
                search: None,
                auto: true,
            },
            Field {
                name: "dept_id".into(),
                ty: "uuid".into(),
                length: None,
                required: false,
                list: false,
                search: None,
                auto: true,
            },
        ],
    }
}

/// 迁移里必须有表名与所有业务列。
#[test]
fn migration_contains_columns() {
    let sql = render_migration(&sample());
    assert!(sql.contains("CREATE TABLE IF NOT EXISTS contact"));
    assert!(sql.contains("name varchar(64) NOT NULL"));
    assert!(sql.contains("owner_id uuid NOT NULL"));
    // 生成即安全：新表必须自带 RLS，不能依赖人工补策略
    assert!(sql.contains("FORCE ROW LEVEL SECURITY"));
    assert!(sql.contains("CREATE POLICY tenant_isolation ON contact"));
}

/// 生成的 Rust 必须包含实体、CRUD 路由与数据权限片段。
#[test]
fn rust_contains_crud_and_scope() {
    let (code, types_code) = render_rust(&sample()).expect("render");
    assert!(
        types_code.contains("pub struct ContactVo"),
        "视图类型应落在 _types 文件"
    );
    assert!(code.contains("pub fn router()"));
    assert!(code.contains("#[utoipa::path("));
    assert!(code.contains("mut tx: TenantTx"));
    assert!(code.contains("tx.commit()"));
    assert!(code.contains("path = \"/api/crm/contacts\""));
    assert!(
        code.contains("kernel::scope::condition_with_owner"),
        "生成代码应复用内核数据权限实现"
    );
    assert!(
        code.contains("fn scope_sql("),
        "数据权限应收敛为单一 helper"
    );
    assert!(code.contains("expected_version"), "更新应内置乐观锁字段");
    assert!(code.contains("/contacts/{id}"));
    // 生成即安全：权限点 + 审计缺一不可
    assert!(code.contains("pub mod perm"));
    assert!(code.contains("require(&user, perm::ADD)"));
    assert!(code.contains("crm.contact.create"));
}

/// 非法类型必须被拒绝，避免生成不可编译的代码。
#[test]
fn validate_rejects_unknown_type() {
    let mut s = sample();
    s.field[0].ty = "money".into();
    assert!(validate(&s).is_err());
}
