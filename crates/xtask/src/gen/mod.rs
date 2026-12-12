//! `cargo xtask gen` —— 从 schema.toml 生成一套 CRUD。
//!
//! 生成三样东西：
//! 1. `plugins/{plugin}/migrations/{seq}_create_{table}.sql`
//! 2. `plugins/{plugin}/src/{table}.rs`（模型 + 5 个接口 + router）
//! 3. 控制台打印挂载步骤（不自动改 lib.rs，避免破坏手写代码）
//!
//! 设计取舍：**只生成骨架，不生成业务规则**。
//! 新实体的生成器，保护已有源码及其建表迁移。

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use serde::Deserialize;

mod render;

use render::render_rust;

/// schema 文件根结构。
#[derive(Debug, Deserialize)]
pub struct SchemaFile {
    /// 实体元信息。
    pub entity: Entity,
    /// 字段列表。
    #[serde(default)]
    pub field: Vec<Field>,
}

/// 实体元信息。
#[derive(Debug, Deserialize)]
pub struct Entity {
    /// 所属插件（决定目录与 schema 名）。
    pub plugin: String,
    /// 表名（snake_case）。
    pub table: String,
    /// 中文名称。
    pub name: String,
    /// 路由片段，例如 `/contacts`。
    pub route: String,
    /// 负责人字段（数据权限 self 依据，可选）。
    #[serde(default)]
    pub owner_field: Option<String>,
    /// 部门字段（数据权限 dept 依据，可选）。
    #[serde(default)]
    pub dept_field: Option<String>,
}

/// 字段定义。
#[derive(Debug, Deserialize)]
pub struct Field {
    /// 列名（snake_case）。
    pub name: String,
    /// 类型：uuid / string / text / int / bool / datetime。
    #[serde(rename = "type")]
    pub ty: String,
    /// string 长度。
    #[serde(default)]
    pub length: Option<usize>,
    /// 是否必填。
    #[serde(default)]
    pub required: bool,
    /// 是否在列表展示（仅注释用途）。
    #[serde(default)]
    pub list: bool,
    /// 搜索方式：ct（模糊）。
    #[serde(default)]
    pub search: Option<String>,
    /// 系统托管字段（owner_id / dept_id），不出现在请求体。
    #[serde(default)]
    pub auto: bool,
}

/// 生成入口。
pub fn generate(schema_path: &str, root: &Path) -> Result<(), String> {
    let raw = fs::read_to_string(schema_path)
        .map_err(|e| format!("读取 schema 失败 {schema_path}: {e}"))?;
    let schema: SchemaFile = toml::from_str(&raw).map_err(|e| format!("解析 schema 失败: {e}"))?;
    validate(&schema)?;

    let plugin_dir = root.join("plugins").join(&schema.entity.plugin);
    if !plugin_dir.exists() {
        return Err(format!(
            "插件目录不存在: {}（先执行 cargo xtask new-plugin {}）",
            plugin_dir.display(),
            schema.entity.plugin
        ));
    }

    let migration = render_migration(&schema);
    let code = render_rust(&schema)?;

    let seq = next_migration_seq(&plugin_dir)?;
    let sql_path = plugin_dir
        .join("migrations")
        .join(format!("{seq}_create_{}.sql", schema.entity.table));
    let rs_path = plugin_dir
        .join("src")
        .join(format!("{}.rs", schema.entity.table));

    let suffix = format!("_create_{}.sql", schema.entity.table);
    let migrations = fs::read_dir(plugin_dir.join("migrations")).map_err(|e| e.to_string())?;
    for entry in migrations {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_name().to_string_lossy().ends_with(&suffix) {
            return Err(format!("实体 `{}` 已有建表迁移", schema.entity.table));
        }
    }
    write_new(&rs_path, &code)?;
    if let Err(error) = write_new(&sql_path, &migration) {
        fs::remove_file(&rs_path)
            .map_err(|cleanup| format!("{error}，清理新建代码失败: {cleanup}"))?;
        return Err(error);
    }

    println!("✅ 迁移: {}", sql_path.display());
    println!("✅ 代码: {}", rs_path.display());
    println!(
        "\n还需要两步（在 plugins/{}/src/lib.rs）：",
        schema.entity.plugin
    );
    println!("  1) 顶部加: mod {};", schema.entity.table);
    println!(
        "  2) router() 里加: .merge({}::router())",
        schema.entity.table
    );
    println!(
        "  3) 把 {}::list/detail/create/update/delete 加进插件的 OpenAPI paths",
        schema.entity.table
    );
    println!(
        "  4) 在插件 permissions() 里声明：{}:{}:list / add / edit / delete",
        schema.entity.plugin, schema.entity.table
    );
    Ok(())
}

fn validate(s: &SchemaFile) -> Result<(), String> {
    if s.field.is_empty() {
        return Err("schema 至少要有一个字段".into());
    }
    for f in &s.field {
        match f.ty.as_str() {
            "uuid" | "string" | "text" | "int" | "bool" | "datetime" => {}
            other => return Err(format!("不支持的字段类型: {other}（字段 {}）", f.name)),
        }
        if f.auto && f.ty != "uuid" {
            return Err(format!("auto 字段必须是 uuid: {}", f.name));
        }
    }
    let has_search = s
        .field
        .iter()
        .any(|f| f.search.is_some() && matches!(f.ty.as_str(), "string" | "text"));
    if !has_search {
        return Err("至少需要一个 search = \"ct\" 的 string/text 字段".into());
    }
    for (label, name) in [
        ("owner_field", &s.entity.owner_field),
        ("dept_field", &s.entity.dept_field),
    ] {
        if let Some(n) = name {
            if !s.field.iter().any(|f| &f.name == n) {
                return Err(format!("{label} `{n}` 不在字段列表中"));
            }
        }
    }
    Ok(())
}

fn pascal(name: &str) -> String {
    name.split('_')
        .map(|p| {
            let mut c = p.chars();
            match c.next() {
                Some(first) => first.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

fn sql_type(f: &Field) -> String {
    match f.ty.as_str() {
        "uuid" => "uuid".into(),
        "string" => format!("varchar({})", f.length.unwrap_or(64)),
        "text" => "text".into(),
        "int" => "int".into(),
        "bool" => "boolean".into(),
        "datetime" => "timestamptz".into(),
        _ => "text".into(),
    }
}

fn rust_type(f: &Field, force_optional: bool) -> String {
    let base = match f.ty.as_str() {
        "uuid" => "Uuid",
        "string" | "text" => "String",
        "int" => "i32",
        "bool" => "bool",
        "datetime" => "DateTime<Utc>",
        _ => "String",
    };
    if force_optional || !f.required {
        format!("Option<{base}>")
    } else {
        base.to_string()
    }
}

fn render_migration(s: &SchemaFile) -> String {
    let e = &s.entity;
    let mut cols = String::new();
    for f in &s.field {
        let nullability = if f.required { "NOT NULL " } else { "" };
        writeln!(cols, "    {} {} {},", f.name, sql_type(f), nullability).unwrap();
    }

    format!(
        r#"-- =============================================================================
-- {name}（由 cargo xtask gen 生成）
--
-- 注意：本文件生成后即可自由修改；已发布后只能追加新迁移。
-- =============================================================================

CREATE TABLE IF NOT EXISTS {table} (
    id          uuid        PRIMARY KEY,
    tenant_id   uuid        NOT NULL,
{cols}    version     bigint      NOT NULL DEFAULT 0,
    created_at  timestamptz NOT NULL DEFAULT now(),
    created_by  uuid,
    updated_at  timestamptz,
    updated_by  uuid,
    deleted_at  timestamptz
);

COMMENT ON TABLE {table} IS '{name}';

CREATE INDEX IF NOT EXISTS idx_{table}_list
    ON {table} (tenant_id, created_at DESC, id)
    WHERE deleted_at IS NULL;

-- 行级安全：默认强制隔离，避免“生成的新表忘了加策略”
ALTER TABLE {table} ENABLE ROW LEVEL SECURITY;
ALTER TABLE {table} FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON {table};
CREATE POLICY tenant_isolation ON {table}
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

COMMENT ON POLICY tenant_isolation ON {table} IS '租户隔离：tenant_id 必须等于当前租户';
"#,
        name = e.name,
        table = e.table,
        cols = cols,
    )
}

/// 以排他方式创建新文件，避免覆盖已有源码或迁移。
fn write_new(path: &Path, content: &str) -> Result<(), String> {
    use std::io::Write;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("新建 {} 失败: {error}", path.display()))?;
    if let Err(error) = file.write_all(content.as_bytes()) {
        drop(file);
        fs::remove_file(path)
            .map_err(|cleanup| format!("写入失败: {error}，清理失败: {cleanup}"))?;
        return Err(format!("写入 {} 失败: {error}", path.display()));
    }
    Ok(())
}

fn next_migration_seq(plugin_dir: &Path) -> Result<String, String> {
    let dir = plugin_dir.join("migrations");
    let mut max = 0u32;
    if let Ok(entries) = fs::read_dir(&dir) {
        for e in entries.flatten() {
            if let Some(prefix) = e.file_name().to_string_lossy().split('_').next() {
                if let Ok(n) = prefix.parse::<u32>() {
                    max = max.max(n);
                }
            }
        }
    }
    Ok(format!("{:04}", max + 1))
}

#[cfg(test)]
mod tests;
