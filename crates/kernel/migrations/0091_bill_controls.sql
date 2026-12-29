-- 账单确认与催收。只追加字段，旧记录的快照覆盖率和告警金额保持未知。
-- 低峰执行，ALTER 需要短暂排他锁，索引扫描催收表。回退保留列和索引、停新扫描器。
ALTER TABLE sys.sys_tenant_bill
    ADD COLUMN version bigint NOT NULL DEFAULT 1,
    ADD COLUMN snapshot_days integer CHECK (snapshot_days BETWEEN 0 AND 31);
COMMENT ON COLUMN sys.sys_tenant_bill.version IS '账单确认版本，重算、收退款和状态变化时递增';
COMMENT ON COLUMN sys.sys_tenant_bill.snapshot_days IS '生成时月内实际快照天数，历史未记录为空';

ALTER TABLE sys.sys_tenant_bill_collection
    ADD COLUMN resolution text CHECK (resolution IN ('fulfilled','closed','superseded'));
COMMENT ON COLUMN sys.sys_tenant_bill_collection.resolution IS '承诺终止原因，fulfilled 已结清，closed 已关闭，superseded 已替代，空值需核对账单和承诺日期';
CREATE INDEX idx_bill_collection_due ON sys.sys_tenant_bill_collection(tenant_id,promised_date,bill_id)
    WHERE resolution IS NULL AND promised_date IS NOT NULL;

ALTER TABLE sys.sys_audit_alert
    ADD COLUMN bill_id uuid,
    ADD COLUMN collection_id uuid,
    ADD COLUMN amount_cents bigint CHECK (amount_cents >= 0),
    ADD COLUMN currency text;
COMMENT ON COLUMN sys.sys_audit_alert.bill_id IS '触发本次财务提醒的账单标识';
COMMENT ON COLUMN sys.sys_audit_alert.collection_id IS '催收承诺记录标识，逾期提醒为空';
COMMENT ON COLUMN sys.sys_audit_alert.amount_cents IS '本次提醒金额，单位分，不与通用次数混用';
COMMENT ON COLUMN sys.sys_audit_alert.currency IS '发生提醒时冻结的账单币种';
