-- 调用方持有账单行锁，按业务单据写入独立金额。
INSERT INTO sys.sys_audit_alert
(id,tenant_id,action,window_start,window_end,count,threshold,bill_id,collection_id,amount_cents,currency)
SELECT $1,$2,$3,clock_timestamp(),clock_timestamp(),1,$4,b.id,$5,$6,b.currency
FROM sys.sys_tenant_bill b WHERE b.tenant_id=$2 AND b.id=$7
ON CONFLICT(tenant_id,action,window_start) DO NOTHING
