-- 按最新承诺判定，关闭或已过期且已提醒的记录不重发。
SELECT id,promised_amount_cents FROM (
SELECT id,promised_amount_cents,promised_date,reminded_at,resolution
FROM sys.sys_tenant_bill_collection WHERE tenant_id=$1 AND bill_id=$2 AND promised_date IS NOT NULL
ORDER BY created_at DESC,id DESC LIMIT 1) c
WHERE resolution IS NULL AND promised_date<=current_date+$3::int
AND (reminded_at IS NULL OR (promised_date>=current_date AND reminded_at<now()-interval '7 days'))
