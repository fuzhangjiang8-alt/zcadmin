//! CRM 导入公共工具：单元格文本解析。
//!
//! 具体实体的导入在 `import_contracts` / `import_payments` / `import_contacts` / `import_opportunities`。

use calamine::{open_workbook_from_rs, Data, Range, Reader, Xlsx};
use kernel::error::AppError;
use std::io::Cursor;

const MAX_ENTITY_IMPORT_ROWS: usize = 2_000;

/// 在受控池中读取首个工作表，超出行数上限时拒绝整份文件。
pub(crate) async fn read_sheet(bytes: &[u8]) -> Result<Range<Data>, AppError> {
    let input = bytes.to_vec();
    kernel::blocking::run(move || {
        let mut workbook: Xlsx<_> = open_workbook_from_rs(Cursor::new(input))
            .map_err(|_| AppError::Validation("无法读取 Excel 文件".into()))?;
        let range = workbook
            .worksheet_range_at(0)
            .ok_or_else(|| AppError::Validation("Excel 没有工作表".into()))?
            .map_err(|_| AppError::Validation("无法读取 Excel 工作表".into()))?;
        if range.height().saturating_sub(1) > MAX_ENTITY_IMPORT_ROWS {
            return Err(AppError::Validation(format!(
                "单次最多导入 {MAX_ENTITY_IMPORT_ROWS} 行"
            )));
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
