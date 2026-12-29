//! CRM 联系人导出（从 export.rs 拆出，控制单文件 ≤ 300 行）。
//!
//! 边界：只负责联系人导出；其余导出在 `export`。
//! 关键约束：手机号/邮箱与联系人列表同一口径——没有 `crm:customer:view_sensitive`
//! 时打码，避免异步导出成为脱敏旁路（见 `sensitive`）。

use crate::api::scope_filter;
use kernel::exports::{ExportContext, ExportFile, ExportFuture};
use rust_xlsxwriter::Workbook;
use sqlx::PgConnection;

/// 联系人导出。
pub fn contacts<'a>(conn: &'a mut PgConnection, ctx: &'a ExportContext) -> ExportFuture<'a> {
    Box::pin(async move {
        // 与联系人列表同一口径：无敏感字段权限时电话/邮箱打码，避免异步导出成为脱敏旁路。
        let can_view = crate::sensitive::can_view_for_export(&mut *conn, ctx.user_id).await;
        let sql = format!(
            r#"
            SELECT c.id, c.name, cu.code, c.phone, c.phone_enc, c.email, c.email_enc,
                   CASE WHEN c.is_primary THEN '是' ELSE '否' END,
                   to_char(c.created_at, 'YYYY-MM-DD HH24:MI:SS')
            FROM crm.contact c
            JOIN crm.customer cu ON cu.id = c.customer_id
            WHERE c.deleted_at IS NULL AND c.tenant_id = $1
              {}
            ORDER BY c.created_at DESC, c.id DESC
            LIMIT 20001
            "#,
            scope_filter("$2", "$3", "$4")
        );
        type EncRow = (
            uuid::Uuid,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            String,
            String,
        );
        let enc_rows: Vec<EncRow> = sqlx::query_as(&sql)
            .bind(ctx.tenant_id)
            .bind(&ctx.data_scope)
            .bind(ctx.user_id)
            .bind(ctx.dept_id)
            .fetch_all(&mut *conn)
            .await?;
        crate::export::check_size(enc_rows.len())?;
        // 先解密（密文优先，遗留明文兼容），再按同一口径打码。
        let rows: Vec<(String, String, String, String, String, String)> = enc_rows
            .into_iter()
            .map(
                |(id, name, code, phone, phone_enc, email, email_enc, primary, created)| {
                    let (phone, email) = crate::sensitive::open_pair_global(
                        ctx.tenant_id,
                        "contact",
                        id,
                        phone_enc.as_deref(),
                        email_enc.as_deref(),
                        phone.as_deref(),
                        email.as_deref(),
                    )?;
                    Ok::<_, anyhow::Error>((
                        name,
                        code,
                        phone.unwrap_or_default(),
                        email.unwrap_or_default(),
                        primary,
                        created,
                    ))
                },
            )
            .collect::<Result<_, _>>()?;
        let rows: Vec<(String, String, String, String, String, String)> = if can_view {
            rows
        } else {
            rows.into_iter()
                .map(|(name, code, phone, email, primary, created)| {
                    let phone = if phone.is_empty() {
                        phone
                    } else {
                        kernel::mask::phone(&phone)
                    };
                    let email = if email.is_empty() {
                        email
                    } else {
                        kernel::mask::email(&email)
                    };
                    (name, code, phone, email, primary, created)
                })
                .collect()
        };

        let row_count = rows.len();
        let bytes = kernel::xlsx::run_anyhow(move || {
            let mut wb = Workbook::new();
            let sheet = wb.add_worksheet();
            for (i, h) in ["姓名", "客户编码", "电话", "邮箱", "主要联系人", "创建时间"]
                .iter()
                .enumerate()
            {
                sheet.write_string(0, i as u16, *h)?;
            }
            for (r, row) in rows.iter().enumerate() {
                let i = (r + 1) as u32;
                sheet.write_string(i, 0, &row.0)?;
                sheet.write_string(i, 1, &row.1)?;
                sheet.write_string(i, 2, &row.2)?;
                sheet.write_string(i, 3, &row.3)?;
                sheet.write_string(i, 4, &row.4)?;
                sheet.write_string(i, 5, &row.5)?;
            }
            Ok(wb.save_to_buffer()?)
        })
        .await?;
        let name = format!(
            "contacts-{}.xlsx",
            chrono::Utc::now().format("%Y%m%d%H%M%S")
        );
        Ok(ExportFile {
            bytes,
            file_name: name,
            rows: row_count,
        })
    })
}

inventory::submit! {
    kernel::exports::ExportRegistration {
        kind: "crm.contacts",
        permission: "crm:contact:list",
        run: contacts,
    }
}
