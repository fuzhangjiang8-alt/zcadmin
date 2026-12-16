//! 实体 Rust 代码渲染：字段拼装 + 模板填充。
//!
//! 大模板正文放在 entity_template.txt（生成代码的数据，不是手写源码），
//! 本文件只负责计算各替换片段并组装，避免单文件超限且便于审阅模板。

use std::fmt::Write as _;

use super::{pascal, rust_type, Field, SchemaFile};
pub(super) fn render_rust(s: &SchemaFile) -> Result<(String, String), String> {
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

    writeln!(
        update_fields,
        "    /// 乐观锁期望版本（可选，传入且失配返回 409）。
    pub expected_version: Option<i64>,"
    )
    .unwrap();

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

    // ---- 数据权限（P2-2：生成代码统一调用内核 scope 实现，不再复制条件块） ----
    let has_scope = e.owner_field.is_some() && e.dept_field.is_some();
    let scope_helper_body = if has_scope {
        format!(
            "kernel::scope::condition_with_owner(\"t.{}\", \"t.{}\", scope, user, dept)",
            e.owner_field.as_deref().unwrap_or("owner_id"),
            e.dept_field.as_deref().unwrap_or("dept_id")
        )
    } else {
        "String::new()".to_string()
    };
    let scope_binds = if has_scope {
        "        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
"
    } else {
        ""
    };
    let scope_update_call = format!(
        "scope_sql(\"${}\", \"${}\", \"${}\")",
        uidx,
        uidx + 1,
        uidx + 2
    );
    let expected_idx = if has_scope { uidx + 3 } else { uidx };
    let expected_clause =
        format!("AND (${expected_idx}::bigint IS NULL OR t.version = ${expected_idx})");
    let expected_bind = "        .bind(req.expected_version)
";

    // 列表 count 需要额外的 scope 绑定（$3..$5）
    let count_scope_binds = if has_scope {
        "    .bind(&user.data_scope)
    .bind(user.user_id)
    .bind(user.dept_id)
"
    } else {
        ""
    };

    let full = format!(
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
        scope_helper_body = scope_helper_body,
        scope_update_call = scope_update_call,
        expected_clause = expected_clause,
        expected_bind = expected_bind,
        scope_binds = scope_binds,
        scope_binds_4 = scope_binds,
        count_scope_binds = count_scope_binds,
        insert_cols = insert_cols.join(", "),
        insert_vals = insert_vals.join(", "),
        insert_binds = insert_binds,
        update_sets = update_sets,
        update_binds = update_binds,
        return_cols = return_cols,
    );
    // P2-2 双文件拆分：模板以 __TYPES_SPLIT__ 分为「头部(权限/作用域)」与「类型+处理器」，
    // 类型部分再按首个 handler 文档切出单独成文件，保证两文件均可控制在 300 行内。
    let full = full.replace("\r\n", "\n");
    let types_module = format!("{}_types", e.table);
    let (head, rest) = full
        .split_once(
            "// __TYPES_SPLIT__
",
        )
        .ok_or_else(|| "模板缺少 __TYPES_SPLIT__ 标记".to_string())?;
    let split_at = rest
        .find(
            "
/// 路由。",
        )
        .ok_or_else(|| "模板缺少列表 handler 标记".to_string())?;
    let (types_part, handlers_part) = rest.split_at(split_at + 1);
    let types_header = format!(
        "//! {} 请求/视图类型（由 `cargo xtask gen` 生成）。

#![allow(unused_imports)]

use chrono::{{DateTime, Utc}};
use kernel::prelude::*;
use kernel::response::PageQuery;
use serde::{{Deserialize, Serialize}};
use sqlx::FromRow;
use utoipa::ToSchema;

",
        e.name
    );

    let types_code = format!("{types_header}{types_part}");
    let main_code = format!(
        "{head}use crate::{types_module}::*;
pub use crate::{types_module}::*;

{handlers_part}"
    );
    Ok((main_code, types_code))
}
