//! 租户导出脱敏（从 `tenant_export` 拆出，控制单文件行数）：精确列名 + 后缀/关键词规则双重兜底。

use serde_json::{Map, Value};
use uuid::Uuid;

/// 需要精确脱除的敏感列名（不区分表），配合后缀/关键词规则形成双重兜底。
const REDACT_COLUMNS: &[&str] = &[
    "password_hash",
    "token_hash",
    "secret_hash",
    "secret_enc",
    "config_enc",
    "mfa_secret_enc",
    "client_secret_enc",
    "code_verifier_enc",
    "code_hash",
    "salt",
];

/// 判断列名是否属于禁止明文导出的凭据/密文/摘要列。
pub(crate) fn should_redact_column(col: &str) -> bool {
    let lower = col.to_ascii_lowercase();
    REDACT_COLUMNS.contains(&lower.as_str())
        || lower.ends_with("_enc")
        || lower.ends_with("_hash")
        || lower.contains("secret")
        || lower.contains("verifier")
        || lower.contains("recovery_code")
}

pub(crate) fn redact_row(
    table: &str,
    row: &mut Map<String, Value>,
    tenant_id: Uuid,
    crypto: &crate::crypto::Crypto,
) {
    // CRM 手机号/邮箱：先将业务密文解密还原为明文导出，并剔除 enc/blind 内部列。
    if table == "crm.customer" || table == "crm.contact" {
        let id = row["id"].as_str().and_then(|s| Uuid::parse_str(s).ok());
        let entity = if table == "crm.customer" {
            "customer"
        } else {
            "contact"
        };
        let plain_phone = row.get("phone").cloned().unwrap_or(Value::Null);
        let plain_email = row.get("email").cloned().unwrap_or(Value::Null);
        let dec_phone = decrypt_field(crypto, tenant_id, entity, id, "phone_enc", row);
        let dec_email = decrypt_field(crypto, tenant_id, entity, id, "email_enc", row);
        row.insert("phone".to_string(), dec_or_plain(dec_phone, plain_phone));
        row.insert(
            "email".to_string(),
            dec_email_or_plain(dec_email, plain_email),
        );
        for col in ["phone_enc", "email_enc", "phone_blind", "email_blind"] {
            row.remove(col);
        }
    }
    for (col, v) in row.iter_mut() {
        if should_redact_column(col) {
            *v = Value::String("***".to_string());
        }
    }
}

fn dec_or_plain(dec: Option<String>, plain: Value) -> Value {
    match dec {
        Some(v) if !v.is_empty() => Value::String(v),
        _ => plain,
    }
}
fn dec_email_or_plain(dec: Option<String>, plain: Value) -> Value {
    dec_or_plain(dec, plain)
}

fn decrypt_field(
    crypto: &crate::crypto::Crypto,
    tenant_id: Uuid,
    entity: &str,
    id: Option<Uuid>,
    column: &str,
    row: &Map<String, Value>,
) -> Option<String> {
    let id = id?;
    let enc = row[column].as_str().filter(|s| !s.is_empty())?;
    crate::secret_field::open_value(
        crypto,
        enc,
        &crate::secret_field::aad(tenant_id, &format!("crm.{entity}.{column}"), id),
    )
    .ok()
    .filter(|s| !s.is_empty())
}
