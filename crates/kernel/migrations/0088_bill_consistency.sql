-- 账单串行收退款：旧客户端的流水不要求补填操作编号。新增可空列需短时排他锁，
-- 唯一索引需扫描流水表；大表安排低峰，回退应用保留列与历史去重记录。
ALTER TABLE sys.sys_tenant_bill_payment ADD COLUMN request_id uuid;
COMMENT ON COLUMN sys.sys_tenant_bill_payment.request_id IS '同一账单内收退款请求的幂等编号，旧客户端可空';
CREATE UNIQUE INDEX uq_bill_payment_request ON sys.sys_tenant_bill_payment (bill_id, request_id)
    WHERE request_id IS NOT NULL;
ALTER TABLE sys.sys_tenant_bill ADD COLUMN usage_source text NOT NULL DEFAULT 'legacy',
    ADD COLUMN user_price_cents integer, ADD COLUMN gb_price_cents integer;
COMMENT ON COLUMN sys.sys_tenant_bill.usage_source IS '用量依据：legacy 历史未标记，snapshot 月内快照，live 实时估算';
COMMENT ON COLUMN sys.sys_tenant_bill.user_price_cents IS '初次生成时冻结的每用户月单价（分），历史未记录可空';
COMMENT ON COLUMN sys.sys_tenant_bill.gb_price_cents IS '初次生成时冻结的每 GB 月单价（分），历史未记录可空';
