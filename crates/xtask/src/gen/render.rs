//! 实体 Rust 代码渲染：字段拼装 + 模板填充。
//!
//! 大模板正文放在 entity_template.txt（生成代码的数据，不是手写源码），
//! 本文件只负责计算各替换片段并组装，避免单文件超限且便于审阅模板。

use std::fmt::Write as _;

use super::{pascal, rust_type, Field, SchemaFile};
pub(super) fn render_rust(s: &SchemaFile) -> Result<String, String> {
    let e = &s.entity;
    let struct_name = pascal(&e.table);
    let business: Vec<&Field> = s.field.iter().filter(|f| !f.auto).collect();
    let autos: Vec<&Field> = s.field.iter().filter(|f| f.auto).collect();

    let mut vo_fields = String::new();
    // 主键与审计列不属于 schema 字段，但前端/接口都需要
    writeln!(vo_fields, "    /// 主键\n    pub id: Uuid,").unwrap();
    for f in &s.field {
        // list 字段在文档注释里标注，方便生成前端表格时识别
        let note = if f.list { "（列表展示）" } else { "" };
        writeln!(
            vo_fields,
            "    /// {}{}\n    pub {}: {},",
            f.name,
            note,
            f.name,
            rust_type(f, false)
        )
        .unwrap();
    }
    writeln!(
        vo_fields,
        "    /// 创建时间\n    pub created_at: DateTime<Utc>,"
    )
    .unwrap();
    writeln!(
        vo_fields,
        "    /// 更新时间\n    pub updated_at: Option<DateTime<Utc>>,"
    )
    .unwrap();

    let mut create_fields = String::new();
    for f in &business {
        writeln!(
            create_fields,
            "    /// {}\n    pub {}: {},",
            f.name,
            f.name,
            rust_type(f, false)
        )
        .unwrap();
    }

    let mut update_fields = String::new();
    for f in &business {
        writeln!(
            update_fields,
            "    /// {}\n    pub {}: {},",
            f.name,
            f.name,
            rust_type(f, true)
        )
        .unwrap();
    }

    let search_fields: Vec<&Field> = s
        .field
        .iter()
        .filter(|f| f.search.is_some() && matches!(f.ty.as_str(), "string" | "text"))
        .collect();
    let keyword_clause = search_fields
        .iter()
        .map(|f| format!("t.{} ILIKE $1", f.name))
        .collect::<Vec<_>>()
        .join(" OR ");

    let mut select_cols = vec!["t.id".to_string()];
    for f in &s.field {
        select_cols.push(format!("t.{}", f.name));
    }
    select_cols.push("t.created_at".into());
    select_cols.push("t.updated_at".into());
    let select_alias_cols = select_cols.join(", ");
    // RETURNING 里不能用表别名
    let return_cols = select_alias_cols.replace("t.", "");

    // ---- INSERT ----
    let mut insert_cols = vec!["id".to_string(), "tenant_id".to_string()];
    let mut insert_vals = vec!["$1".to_string(), "$2".to_string()];
    let mut insert_binds = String::new();
    let mut idx = 3usize;
    for f in &business {
        insert_cols.push(f.name.clone());
        insert_vals.push(format!("${idx}"));
        writeln!(insert_binds, "        .bind(req.{})", f.name).unwrap();
        idx += 1;
    }
    for f in &autos {
        insert_cols.push(f.name.clone());
        insert_vals.push(format!("${idx}"));
        if Some(&f.name) == e.owner_field.as_ref() {
            insert_binds.push_str("        .bind(user.user_id)\n");
        } else if Some(&f.name) == e.dept_field.as_ref() {
            insert_binds.push_str("        .bind(user.dept_id)\n");
        } else {
            return Err(format!("auto 字段 {} 未声明为 owner/dept", f.name));
        }
        idx += 1;
    }
    insert_cols.push("created_by".into());
    insert_vals.push(format!("${idx}"));
    insert_binds.push_str("        .bind(user.user_id)\n");

    // ---- UPDATE SET ----
    let mut update_sets = String::new();
    let mut update_binds = String::new();
    let mut uidx = 4usize; // $1 id, $2 tenant, $3 updated_by
    for f in &business {
        writeln!(
            update_sets,
            "            {} = COALESCE(${}, t.{}),",
            f.name, uidx, f.name
        )
        .unwrap();
        writeln!(update_binds, "        .bind(req.{})", f.name).unwrap();
        uidx += 1;
    }

    // ---- 数据权限 ----
    let has_scope = e.owner_field.is_some() && e.dept_field.is_some();
    let scope_sql = |a: usize, b: usize, c: usize| -> String {
        if !has_scope {
            return String::new();
        }
        format!(
            r#"
          AND (
                ${a} LIKE '%all%'
             OR (${a} LIKE '%self%' AND t.{owner} = ${b})
             OR (${a} LIKE '%dept%' AND t.{dept} = ${c})
             OR (${a} LIKE '%custom%' AND t.{dept} IN (
                    SELECT rd.dept_id
                    FROM sys.sys_role_dept rd
                    JOIN sys.sys_user_role ur ON ur.role_id = rd.role_id
                    WHERE ur.user_id = ${b}
                      AND rd.tenant_id = current_setting('app.tenant_id')::uuid
                ))
             OR (${a} LIKE '%child%' AND t.{dept} IN (
                    WITH RECURSIVE sub AS (
                        SELECT id FROM sys.sys_dept WHERE id = ${c}
                        UNION ALL
                        SELECT d.id FROM sys.sys_dept d JOIN sub ON d.parent_id = sub.id
                    )
                    SELECT id FROM sub
                ))
          )
"#,
            a = a,
            b = b,
            c = c,
            owner = e.owner_field.as_deref().unwrap_or("owner_id"),
            dept = e.dept_field.as_deref().unwrap_or("dept_id"),
        )
    };
    let scope_binds = if has_scope {
        "        .bind(&user.data_scope)\n        .bind(user.user_id)\n        .bind(user.dept_id)\n"
    } else {
        ""
    };

    let scope_list = scope_sql(5, 6, 7);
    let scope_count = scope_sql(3, 4, 5);
    let scope_get = scope_sql(3, 4, 5);
    let scope_update = scope_sql(uidx, uidx + 1, uidx + 2);
    let scope_delete = scope_sql(4, 5, 6);

    // 列表 count 需要额外的 scope 绑定（$3..$5）
    let count_scope_binds = if has_scope {
        "    .bind(&user.data_scope)\n    .bind(user.user_id)\n    .bind(user.dept_id)\n"
    } else {
        ""
    };

    Ok(format!(
        include_str!("entity_template.txt"),
        name = e.name,
        table = e.table,
        route = e.route,
        schema = e.plugin,
        api_path = format!("/api/{}{}", e.plugin, e.route),
        struct_name = struct_name,
        vo_fields = vo_fields,
        create_fields = create_fields,
        update_fields = update_fields,
        select_cols = select_alias_cols,
        keyword_clause = keyword_clause,
        scope_list = scope_list,
        scope_count = scope_count,
        scope_get = scope_get,
        scope_update = scope_update,
        scope_delete = scope_delete,
        scope_binds = scope_binds,
        scope_binds_4 = scope_binds,
        count_scope_binds = count_scope_binds,
        insert_cols = insert_cols.join(", "),
        insert_vals = insert_vals.join(", "),
        insert_binds = insert_binds,
        update_sets = update_sets,
        update_binds = update_binds,
        return_cols = return_cols,
    ))
}
