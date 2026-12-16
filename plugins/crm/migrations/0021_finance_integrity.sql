-- =============================================================================
-- 0021_finance_integrity.sql —— CRM 财务完整性与公海池（P1-5）
--
-- 上线前巡检（任一查询有结果须先清理历史数据，否则唯一索引/CHECK 创建失败）：
--   SELECT tenant_id, contract_no, count(*) FROM crm.contract
--     WHERE deleted_at IS NULL GROUP BY 1,2 HAVING count(*) > 1;
--   SELECT tenant_id, payment_no, count(*) FROM crm.payment
--     WHERE deleted_at IS NULL GROUP BY 1,2 HAVING count(*) > 1;
--   SELECT count(*) FROM crm.payment WHERE amount_cents <= 0;
--   SELECT DISTINCT status FROM crm.contract;
--   SELECT DISTINCT stage FROM crm.opportunity;
-- =============================================================================

CREATE UNIQUE INDEX IF NOT EXISTS uq_contract_no_tenant
    ON contract (tenant_id, contract_no)
    WHERE deleted_at IS NULL;

CREATE UNIQUE INDEX IF NOT EXISTS uq_payment_no_tenant
    ON payment (tenant_id, payment_no)
    WHERE deleted_at IS NULL;

ALTER TABLE payment
    ADD CONSTRAINT ck_payment_amount_positive CHECK (amount_cents > 0);

ALTER TABLE contract
    ADD CONSTRAINT ck_contract_status CHECK (status IN ('draft', 'active', 'completed', 'void'));

ALTER TABLE opportunity
    ADD CONSTRAINT ck_opportunity_stage CHECK (stage IN ('initial', 'proposal', 'negotiation', 'won', 'lost'));

CREATE INDEX IF NOT EXISTS idx_customer_industry
    ON customer (tenant_id, industry)
    WHERE deleted_at IS NULL;

-- 公海池标记：owner_id 仍为原负责人（NOT NULL 约束不变），is_public 为真时全租户可见可认领。
ALTER TABLE customer
    ADD COLUMN IF NOT EXISTS is_public boolean NOT NULL DEFAULT false;

COMMENT ON COLUMN customer.is_public IS '公海池标记：true 时可被本租户成员认领（P1-5）';
