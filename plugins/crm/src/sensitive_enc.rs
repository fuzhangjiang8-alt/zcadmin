//! CRM 敏感字段静态加密（控制单文件 ≤ 300 行）：密封、解封、盲索引、明文回填与主密钥 KEK 轮换。

use kernel::crypto::Crypto;
use kernel::error::AppError;
use kernel::secret_rewrap::{needs_rewrap, RewrapFuture, RewrapStats, SecretRewrapRegistration};
use sqlx::FromRow;
use uuid::Uuid;

use crate::sensitive::BackfillStats;

/// 密封后的一对字段（写入 enc + blind 列；明文列由 SQL 置 NULL）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SealedPair {
    /// 手机号密文。
    pub phone_enc: Option<String>,
    /// 邮箱密文。
    pub email_enc: Option<String>,
    /// 手机号盲索引。
    pub phone_blind: Option<String>,
    /// 邮箱盲索引。
    pub email_blind: Option<String>,
}

fn normalize_phone_blind(value: &str) -> String {
    let digits: String = value.chars().filter(|c| c.is_ascii_digit()).collect();
    match digits.strip_prefix("86") {
        Some(rest) if rest.len() == 11 && rest.starts_with('1') => rest.to_string(),
        _ => digits,
    }
}

fn normalize_email_blind(value: &str) -> String {
    value.trim().to_ascii_lowercase()
}

/// 加密一对字段并计算盲索引；`None`/空串 → 对应列为空（更新语义不变）。
pub fn seal_fields(
    crypto: &Crypto,
    tenant_id: Uuid,
    entity: &str,
    row_id: Uuid,
    phone: Option<&str>,
    email: Option<&str>,
) -> Result<SealedPair, AppError> {
    let phone = phone.map(str::trim).filter(|s| !s.is_empty());
    let email = email.map(str::trim).filter(|s| !s.is_empty());
    let seal_one = |value: Option<&str>, column: &str| -> Result<Option<String>, AppError> {
        match value {
            Some(v) => Ok(Some(
                crypto
                    .seal_str(v, &kernel::secret_field::aad(tenant_id, column, row_id))
                    .map_err(|e| AppError::Internal(e.into()))?,
            )),
            None => Ok(None),
        }
    };
    Ok(SealedPair {
        phone_enc: seal_one(phone, &format!("crm.{entity}.phone_enc"))?,
        email_enc: seal_one(email, &format!("crm.{entity}.email_enc"))?,
        phone_blind: phone
            .map(|v| crypto.blind_index(&format!("crm.{entity}.phone"), &normalize_phone_blind(v))),
        email_blind: email
            .map(|v| crypto.blind_index(&format!("crm.{entity}.email"), &normalize_email_blind(v))),
    })
}

/// 用进程级加密句柄密封（导入框架上下文没有 AppState 时使用）。
pub fn seal_fields_global(
    tenant_id: Uuid,
    entity: &str,
    row_id: Uuid,
    phone: Option<&str>,
    email: Option<&str>,
) -> Result<SealedPair, AppError> {
    let crypto = kernel::crypto::global()
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("加密句柄未初始化")))?;
    seal_fields(crypto, tenant_id, entity, row_id, phone, email)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn open_pair(
    crypto: &Crypto,
    tenant_id: Uuid,
    entity: &str,
    row_id: Uuid,
    phone_enc: Option<&str>,
    email_enc: Option<&str>,
    phone_plain: Option<&str>,
    email_plain: Option<&str>,
) -> Result<(Option<String>, Option<String>), AppError> {
    let open_one = |enc: Option<&str>,
                    plain: Option<&str>,
                    column: &str|
     -> Result<Option<String>, AppError> {
        match enc.filter(|s| !s.is_empty()) {
            Some(stored) => Ok(Some(
                kernel::secret_field::open_value(
                    crypto,
                    stored,
                    &kernel::secret_field::aad(tenant_id, column, row_id),
                )
                .map_err(|e| AppError::Internal(e.into()))?,
            )),
            None => Ok(plain.map(str::to_string)),
        }
    };
    Ok((
        open_one(phone_enc, phone_plain, &format!("crm.{entity}.phone_enc"))?,
        open_one(email_enc, email_plain, &format!("crm.{entity}.email_enc"))?,
    ))
}

/// 读路径解封（导入/导出等只有进程句柄的场景）。
pub fn open_pair_global(
    tenant_id: Uuid,
    entity: &str,
    row_id: Uuid,
    phone_enc: Option<&str>,
    email_enc: Option<&str>,
    phone_plain: Option<&str>,
    email_plain: Option<&str>,
) -> Result<(Option<String>, Option<String>), AppError> {
    let crypto = kernel::crypto::global()
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("加密句柄未初始化")))?;
    open_pair(
        crypto,
        tenant_id,
        entity,
        row_id,
        phone_enc,
        email_enc,
        phone_plain,
        email_plain,
    )
}

/// 把当前租户历史明文行及旧版本 KEK 密文行就地加密/轮换（幂等）：明文列清空，enc/blind 刷新为当前主密钥。
pub async fn backfill_plaintext(
    pool: &sqlx::PgPool,
    crypto: &Crypto,
    tenant_id: Uuid,
) -> Result<BackfillStats, AppError> {
    let mut stats = BackfillStats::default();
    for entity in ["customer", "contact"] {
        let mut tx = kernel::tenant::TenantTx::begin_tenant(pool, tenant_id).await?;
        let sql = format!(
            "SELECT id, phone, email, phone_enc, email_enc FROM crm.{entity} \
             WHERE tenant_id = $1 AND deleted_at IS NULL \
               AND ((phone IS NOT NULL AND phone <> '') OR (email IS NOT NULL AND email <> '') \
                 OR (phone_enc IS NOT NULL AND phone_enc <> '') OR (email_enc IS NOT NULL AND email_enc <> ''))"
        );
        #[derive(FromRow)]
        struct BackfillRow {
            id: Uuid,
            phone: Option<String>,
            email: Option<String>,
            phone_enc: Option<String>,
            email_enc: Option<String>,
        }
        let rows: Vec<BackfillRow> = sqlx::query_as(&sql)
            .bind(tenant_id)
            .fetch_all(&mut *tx)
            .await?;
        for r in rows {
            let has_plain = r.phone.as_deref().is_some_and(|s| !s.is_empty())
                || r.email.as_deref().is_some_and(|s| !s.is_empty());
            let old_ver = r
                .phone_enc
                .as_deref()
                .is_some_and(|s| needs_rewrap(crypto, s))
                || r.email_enc
                    .as_deref()
                    .is_some_and(|s| needs_rewrap(crypto, s));
            let Ok((cur_phone, cur_email)) = open_pair(
                crypto,
                tenant_id,
                entity,
                r.id,
                r.phone_enc.as_deref(),
                r.email_enc.as_deref(),
                r.phone.as_deref(),
                r.email.as_deref(),
            ) else {
                stats.failed += 1;
                continue;
            };
            if !has_plain && !old_ver {
                stats.skipped += 1;
                continue;
            }
            let sealed = seal_fields(
                crypto,
                tenant_id,
                entity,
                r.id,
                cur_phone.as_deref(),
                cur_email.as_deref(),
            )?;
            let upd = format!(
                "UPDATE crm.{entity} SET phone_enc = $1, email_enc = $2, phone_blind = $3, \
                 email_blind = $4, phone = NULL, email = NULL \
                 WHERE tenant_id = $5 AND id = $6 AND deleted_at IS NULL"
            );
            let done = sqlx::query(&upd)
                .bind(&sealed.phone_enc)
                .bind(&sealed.email_enc)
                .bind(&sealed.phone_blind)
                .bind(&sealed.email_blind)
                .bind(tenant_id)
                .bind(r.id)
                .execute(&mut *tx)
                .await?
                .rows_affected();
            if done > 0 {
                stats.encrypted += 1;
            } else {
                stats.skipped += 1;
            }
        }
        tx.commit().await?;
    }
    Ok(stats)
}

fn rewrap_crm_tenant<'a>(
    pool: &'a sqlx::PgPool,
    crypto: &'a Crypto,
    tenant_id: Uuid,
) -> RewrapFuture<'a> {
    Box::pin(async move {
        let s = backfill_plaintext(pool, crypto, tenant_id)
            .await
            .map_err(|e| anyhow::anyhow!("CRM 机密列轮换失败: {e}"))?;
        Ok(RewrapStats {
            rewrapped: s.encrypted,
            skipped: s.skipped,
            failed: s.failed,
        })
    })
}

inventory::submit! {
    SecretRewrapRegistration {
        name: "crm.sensitive_fields",
        run_tenant: rewrap_crm_tenant,
    }
}
