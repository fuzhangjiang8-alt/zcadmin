//! CRM 导入公共工具：单元格文本解析。
//!
//! 具体实体的导入在 `import_contracts` / `import_payments` / `import_contacts` / `import_opportunities`。

use calamine::{open_workbook_from_rs, Data, Range, Reader, Xlsx};
use kernel::error::AppError;
use sqlx::PgConnection;
use std::io::Cursor;
use uuid::Uuid;

/// 在受控池中读取首个工作表，超出行数上限时拒绝整份文件。
///
/// 行数上限取租户参数 `crm.import.max_rows`（默认 2000）。
pub(crate) async fn read_sheet(
    bytes: &[u8],
    conn: &mut PgConnection,
    tenant_id: Uuid,
) -> Result<Range<Data>, AppError> {
    let max_rows =
        kernel::config_catalog::get_i64(conn, tenant_id, "crm.import.max_rows", 2000, 1, 20_000)
            .await? as usize;
    let input = bytes.to_vec();
    kernel::blocking::run(move || {
        let mut workbook: Xlsx<_> = open_workbook_from_rs(Cursor::new(input))
            .map_err(|_| AppError::Validation("无法读取 Excel 文件".into()))?;
        let range = workbook
            .worksheet_range_at(0)
            .ok_or_else(|| AppError::Validation("Excel 没有工作表".into()))?
            .map_err(|_| AppError::Validation("无法读取 Excel 工作表".into()))?;
        if range.height().saturating_sub(1) > max_rows {
            return Err(AppError::Validation(format!("单次最多导入 {max_rows} 行")));
        }
        Ok(range)
    })
    .await?
}

pub(crate) fn cell_text(cell: &Data) -> String {
    match cell {
        Data::String(s) => s.trim().to_string(),
        Data::Float(f) => {
            if f.fract() == 0.0 {
                format!("{}", *f as i64)
            } else {
                f.to_string()
            }
        }
        Data::Int(i) => i.to_string(),
        _ => String::new(),
    }
}
