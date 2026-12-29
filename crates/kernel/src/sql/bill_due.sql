-- 先按主键锁定账单，再重新查询净额与最新承诺。
SELECT id,total_cents FROM sys.sys_tenant_bill b
WHERE tenant_id=$1 AND status='issued' AND EXISTS (
   SELECT 1 FROM sys.sys_tenant_bill_collection c WHERE c.tenant_id=b.tenant_id AND c.bill_id=b.id
   AND c.resolution IS NULL AND c.promised_date<=current_date+$2::int
   AND (c.reminded_at IS NULL OR (c.promised_date>=current_date AND c.reminded_at<now()-interval '7 days')))
ORDER BY id FOR UPDATE
