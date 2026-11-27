-- =============================================================================
-- 0019_customer_source_industry.sql —— 客户补「来源 / 行业」两个字典字段
--
-- 背景：字典 customer_source / industry 已在 kernel 的 system_dict_seed 里种好，
--       但 customer 表没有承载字段，字典等于没有落点。
--
-- 边界：
--   - 两个字段都可空，存量数据不受影响，代码里也不按 value 分支（纯展示与筛选）；
--   - 取值来自字典，因此**不加 CHECK 约束**：运营在字典里增删项后不应被约束卡住。
-- =============================================================================

ALTER TABLE customer ADD COLUMN IF NOT EXISTS source   varchar(64);
ALTER TABLE customer ADD COLUMN IF NOT EXISTS industry varchar(64);

COMMENT ON COLUMN customer.source   IS '客户来源，取值来自字典 customer_source';
COMMENT ON COLUMN customer.industry IS '所属行业，取值来自字典 industry';

-- 来源/行业将来会用于分析筛选，先建组合索引
CREATE INDEX IF NOT EXISTS idx_customer_source
    ON customer (tenant_id, source)
    WHERE deleted_at IS NULL;
