//! CRM 行投影与解封转换（从 `sensitive_enc` 拆出，控制单文件 ≤ 300 行）。

use chrono::{DateTime, Utc};
use kernel::crypto::Crypto;
use kernel::error::AppError;
use kernel::prelude::CurrentUser;
use sqlx::FromRow;
use uuid::Uuid;

use crate::contact_types::ContactVo;
use crate::model::CustomerVo;
use crate::sensitive::{contact, customer};
use crate::sensitive_enc::open_pair;

/// 客户数据库行（内部投影，含密文/明文双列）。
#[derive(Debug, FromRow)]
#[allow(dead_code)]
pub struct CustomerRow {
    /// 客户 id。
    pub id: Uuid,
    /// 编码。
    pub code: String,
    /// 名称。
    pub name: String,
    /// 等级。
    pub level: String,
    /// 状态。
    pub status: String,
    /// 来源。
    pub source: Option<String>,
    /// 行业。
    pub industry: Option<String>,
    /// 负责人。
    pub owner_id: Uuid,
    /// 部门。
    pub dept_id: Option<Uuid>,
    /// 明文电话遗留列。
    pub phone: Option<String>,
    /// 电话密文。
    pub phone_enc: Option<String>,
    /// 电话盲索引。
    pub phone_blind: Option<String>,
    /// 明文邮箱遗留列。
    pub email: Option<String>,
    /// 邮箱密文。
    pub email_enc: Option<String>,
    /// 邮箱盲索引。
    pub email_blind: Option<String>,
    /// 备注。
    pub remark: Option<String>,
    /// 创建时间。
    pub created_at: DateTime<Utc>,
    /// 更新时间。
    pub updated_at: Option<DateTime<Utc>>,
}

/// 联系人数据库行（内部投影，含密文/明文双列）。
#[derive(Debug, FromRow)]
#[allow(dead_code)]
pub struct ContactRow {
    /// 主键。
    pub id: Uuid,
    /// 客户 id。
    pub customer_id: Uuid,
    /// 列表中的关联名称；无目标查看权限、不可见或非列表响应时为空。
    #[sqlx(default)]
    pub customer_name: Option<String>,
    /// 姓名。
    pub name: String,
    /// 明文电话遗留列。
    pub phone: Option<String>,
    /// 电话密文。
    pub phone_enc: Option<String>,
    /// 电话盲索引。
    pub phone_blind: Option<String>,
    /// 明文邮箱遗留列。
    pub email: Option<String>,
    /// 邮箱密文。
    pub email_enc: Option<String>,
    /// 邮箱盲索引。
    pub email_blind: Option<String>,
    /// 是否主要联系人。
    pub is_primary: bool,
    /// 负责人。
    pub owner_id: Uuid,
    /// 部门。
    pub dept_id: Option<Uuid>,
    /// 创建时间。
    pub created_at: DateTime<Utc>,
    /// 更新时间。
    pub updated_at: Option<DateTime<Utc>>,
}

/// 客户行 → VO（解密后按权限脱敏）。
pub fn customer_from_row(
    crypto: &Crypto,
    user: &CurrentUser,
    row: CustomerRow,
) -> Result<CustomerVo, AppError> {
    let (phone, email) = open_pair(
        crypto,
        user.tenant_id,
        "customer",
        row.id,
        row.phone_enc.as_deref(),
        row.email_enc.as_deref(),
        row.phone.as_deref(),
        row.email.as_deref(),
    )?;
    Ok(customer(
        user,
        CustomerVo {
            id: row.id,
            code: row.code,
            name: row.name,
            level: row.level,
            status: row.status,
            source: row.source,
            industry: row.industry,
            owner_id: row.owner_id,
            dept_id: row.dept_id,
            phone,
            email,
            remark: row.remark,
            created_at: row.created_at,
            updated_at: row.updated_at,
        },
    ))
}

/// 联系人行 → VO（解密后按权限脱敏）。
pub fn contact_from_row(
    crypto: &Crypto,
    user: &CurrentUser,
    row: ContactRow,
) -> Result<ContactVo, AppError> {
    let (phone, email) = open_pair(
        crypto,
        user.tenant_id,
        "contact",
        row.id,
        row.phone_enc.as_deref(),
        row.email_enc.as_deref(),
        row.phone.as_deref(),
        row.email.as_deref(),
    )?;
    Ok(contact(
        user,
        ContactVo {
            id: row.id,
            customer_id: row.customer_id,
            customer_name: row.customer_name,
            name: row.name,
            phone,
            email,
            is_primary: row.is_primary,
            owner_id: row.owner_id,
            dept_id: row.dept_id,
            created_at: row.created_at,
            updated_at: row.updated_at,
        },
    ))
}
