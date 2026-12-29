//! 客户导出查询。限定当前租户及数据范围，多取一行判断是否超出单次上限。
use crate::api::scope_filter;
use kernel::prelude::*;

/// 导出密文行：(id, 编码, 名称, 等级, 状态, 明文电话遗留, 电话密文, 明文邮箱遗留, 邮箱密文)。
pub(crate) type EncRow = (
    uuid::Uuid,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// 与客户页面一致的导出筛选，不接受扩大数据范围的公海选项。
#[derive(Deserialize)]
pub(crate) struct ExportFilter {
    keyword: Option<String>,
    source: Option<String>,
    industry: Option<String>,
}

/// 仅返回授权范围内的原始行。调用方负责在解密和生成工作簿前释放事务并检查行数。
pub(crate) async fn rows(
    conn: &mut sqlx::PgConnection,
    user: &CurrentUser,
    filter: ExportFilter,
) -> Result<Vec<EncRow>, AppError> {
    let sql = format!(
        r#"
        SELECT c.id, c.code, c.name, c.level, c.status, c.phone, c.phone_enc, c.email, c.email_enc, c.source, c.industry
        FROM crm.customer c
        WHERE c.deleted_at IS NULL AND c.tenant_id = $1
          {}
          AND ($5::text IS NULL OR c.code ILIKE $5 OR c.name ILIKE $5)
          AND ($6::text IS NULL OR c.source = $6)
          AND ($7::text IS NULL OR c.industry = $7)
        ORDER BY c.created_at DESC,c.id
        LIMIT 5001
        "#,
        scope_filter("$2", "$3", "$4")
    );

    let rows: Vec<EncRow> = sqlx::query_as(&sql)
        .bind(user.tenant_id)
        .bind(&user.data_scope)
        .bind(user.user_id)
        .bind(user.dept_id)
        .bind(
            filter
                .keyword
                .map(|s| format!("%{}%", s.trim()))
                .filter(|s| s != "%%"),
        )
        .bind(filter.source)
        .bind(filter.industry)
        .fetch_all(conn)
        .await?;

    Ok(rows)
}
