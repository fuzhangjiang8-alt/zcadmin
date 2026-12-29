//! 账单读模型：分页与旧列表共用字段和过滤，对账 API 与 Excel 共用正式应收口径。
use crate::error::AppError;
use crate::response::{Page, PageMeta, PageQuery};
use crate::tenant_bills::{ReconciliationRow, TenantBillRow};
use chrono::NaiveDate;
use sqlx::PgConnection;

/// 旧列表及同步工作簿最多返回的数据行数，额外取一行判断是否溢出。
pub(super) const MAX_ROWS: i64 = 20_000;

/// 拒绝超限，不能把截断的对账单作为完整结果交付。
pub(super) fn check_limit(rows: usize) -> Result<(), AppError> {
    if rows > MAX_ROWS as usize {
        return Err(AppError::Validation(
            "超过 20000 条，请按月份筛选或使用分页".into(),
        ));
    }
    Ok(())
}

/// 可选月份严格解析为月初；仅省略参数时允许使用默认值。
pub(super) fn month(value: Option<String>) -> Result<Option<NaiveDate>, AppError> {
    value
        .map(|s| {
            NaiveDate::parse_from_str(&format!("{s}-01"), "%Y-%m-%d")
                .ok()
                .filter(|date| {
                    date.format("%Y-%m").to_string() == s && s.len() == 7 && !s.starts_with("0000")
                })
                .ok_or_else(|| AppError::Validation("月份格式必须为 YYYY-MM".into()))
        })
        .transpose()
}

/// 参数化筛选，显式稳定排序；先分页再聚合当前页的流水。
pub(super) async fn rows(
    conn: &mut PgConnection,
    month: Option<NaiveDate>,
    status: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<Vec<TenantBillRow>, AppError> {
    Ok(sqlx::query_as(include_str!("sql/bill_page.sql"))
        .bind(month)
        .bind(status)
        .bind(limit)
        .bind(offset)
        .fetch_all(conn)
        .await?)
}

/// 使用平台事务的租户可见性和相同过滤条件返回分页统计。
pub(super) async fn page(
    conn: &mut PgConnection,
    month: Option<NaiveDate>,
    status: Option<&str>,
    page: PageQuery,
) -> Result<Page<TenantBillRow>, AppError> {
    if !matches!(status, None | Some("draft" | "issued" | "paid" | "void")) {
        return Err(AppError::Validation("账单状态无效".into()));
    }
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sys.sys_tenant_bill b JOIN sys.sys_tenant t ON t.id=b.tenant_id
        WHERE ($1::date IS NULL OR b.bill_month=$1) AND ($2::text IS NULL OR b.status=$2)",
    )
    .bind(month)
    .bind(status)
    .fetch_one(&mut *conn)
    .await?;
    let data = rows(conn, month, status, page.limit(), page.offset()).await?;
    Ok(Page {
        data,
        page: PageMeta::new(page.page(), page.size(), total as u64),
    })
}

/// 仅已出账和已收款计入正式应收；按租户和币种分别聚合本金及流水，避免多笔流水重复计入本金。
pub(super) async fn reconcile(
    conn: &mut PgConnection,
    month: Option<NaiveDate>,
) -> Result<Vec<ReconciliationRow>, AppError> {
    let rows = sqlx::query_as(include_str!("sql/bill_reconciliation.sql"))
        .bind(month)
        .bind(MAX_ROWS + 1)
        .fetch_all(conn)
        .await?;
    check_limit(rows.len())?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_month_never_widens_scope() {
        assert_eq!(month(None).unwrap(), None);
        assert!(month(Some("2026-02".into())).unwrap().is_some());
        for value in ["2026-00", "2026-13", "2026-1", "0000-01", ""] {
            assert!(month(Some(value.into())).is_err());
        }
        assert!(check_limit(20000).is_ok());
        assert!(check_limit(20001).is_err());
    }
}
