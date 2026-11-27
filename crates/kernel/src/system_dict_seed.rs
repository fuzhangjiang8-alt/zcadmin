//! 标准业务字典种子：启动时把缺省字典补齐到每个租户。
//!
//! 为什么不用迁移：`sys_dict_type` / `sys_dict_item` 在 0014 之后已启用 FORCE RLS，
//! 后置迁移里的多租户 INSERT 无法满足 `tenant_id = current_setting('app.tenant_id')`，
//! 会直接报 "row-level security policy" 而中止迁移。参考 `system_menu_sync`，
//! 这里按租户开事务并 `set_config(..., true)` 后再写。
//!
//! 边界：
//!   - 只种「业务可配的分类项」，value 不参与后端逻辑分支；
//!   - **不**把状态机做成字典（如 user.status / contract.status）：后端按 value 分支，
//!     运营改一个 value 就会让逻辑失效，这类必须留在代码与 CHECK 约束里；
//!   - 幂等：按 (tenant_id, code) 与 (tenant_id, type_code, value) 判重，
//!     不覆盖线上已经改过的文案与排序。

use uuid::Uuid;

/// 字典项：(label, value, sort)。
type ItemSeed = (&'static str, &'static str, i32);

/// 字典类型：(code, name, remark, items)。
type DictSeed = (
    &'static str,
    &'static str,
    &'static str,
    &'static [ItemSeed],
);

const DICT_SEEDS: &[DictSeed] = &[
    (
        "customer_level",
        "客户分级",
        "CRM 客户重要程度，纯展示与筛选用",
        &[
            ("普通客户", "normal", 10),
            ("重要客户", "important", 20),
            ("战略客户", "strategic", 30),
        ],
    ),
    (
        "customer_source",
        "客户来源",
        "客户进入渠道，用于来源分析",
        &[
            ("官网咨询", "website", 10),
            ("电话来电", "phone", 20),
            ("客户转介", "referral", 30),
            ("展会活动", "expo", 40),
            ("渠道代理", "partner", 50),
        ],
    ),
    (
        "industry",
        "所属行业",
        "客户所属行业分类",
        &[
            ("制造业", "manufacturing", 10),
            ("信息技术", "it", 20),
            ("金融保险", "finance", 30),
            ("教育培训", "education", 40),
            ("医疗健康", "healthcare", 50),
            ("批发零售", "retail", 60),
            ("其他", "other", 99),
        ],
    ),
    (
        "payment_method",
        "回款方式",
        "合同回款的收款方式",
        &[
            ("银行转账", "transfer", 10),
            ("承兑汇票", "acceptance", 20),
            ("现金", "cash", 30),
            ("在线支付", "online", 40),
            // 早期 CRM 前端硬编码过 other，保留以兼容存量数据
            ("其他", "other", 50),
        ],
    ),
    (
        "notice_level",
        "通知级别",
        "站内通知的展示级别，仅影响标签样式",
        &[
            ("普通", "info", 10),
            ("成功", "success", 20),
            ("警告", "warning", 30),
            ("错误", "error", 40),
        ],
    ),
    (
        "gender",
        "性别",
        "人员基础信息",
        &[("男", "male", 10), ("女", "female", 20)],
    ),
    (
        "id_type",
        "证件类型",
        "人员证件类型",
        &[
            ("身份证", "id_card", 10),
            ("护照", "passport", 20),
            ("港澳通行证", "hkm_pass", 30),
        ],
    ),
    (
        "education",
        "学历",
        "人员学历",
        &[
            ("大专", "college", 10),
            ("本科", "bachelor", 20),
            ("硕士", "master", 30),
            ("博士", "phd", 40),
        ],
    ),
];

/// 为所有未删除租户补齐标准字典（幂等）。
pub async fn ensure_default_dicts(pool: &sqlx::PgPool) -> anyhow::Result<()> {
    let tenants: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM sys.sys_tenant WHERE deleted_at IS NULL")
            .fetch_all(pool)
            .await?;

    for tenant_id in tenants {
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(tenant_id.to_string())
            .execute(&mut *tx)
            .await?;

        for (code, name, remark, items) in DICT_SEEDS {
            sqlx::query(
                r#"
                INSERT INTO sys.sys_dict_type (id, tenant_id, code, name, remark)
                SELECT gen_random_uuid(), $1, $2, $3, $4
                WHERE NOT EXISTS (
                    SELECT 1 FROM sys.sys_dict_type d
                    WHERE d.tenant_id = $1 AND d.code = $2 AND d.deleted_at IS NULL
                )
                "#,
            )
            .bind(tenant_id)
            .bind(code)
            .bind(name)
            .bind(remark)
            .execute(&mut *tx)
            .await?;

            for (label, value, sort) in items.iter() {
                sqlx::query(
                    r#"
                    INSERT INTO sys.sys_dict_item (id, tenant_id, type_code, label, value, sort)
                    SELECT gen_random_uuid(), $1, $2, $3, $4, $5
                    WHERE NOT EXISTS (
                        SELECT 1 FROM sys.sys_dict_item i
                        WHERE i.tenant_id = $1 AND i.type_code = $2 AND i.value = $4
                          AND i.deleted_at IS NULL
                    )
                    "#,
                )
                .bind(tenant_id)
                .bind(code)
                .bind(label)
                .bind(value)
                .bind(sort)
                .execute(&mut *tx)
                .await?;
            }
        }
        tx.commit().await?;
    }
    Ok(())
}
