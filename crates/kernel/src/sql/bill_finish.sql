-- 按当前领取版本更新进度，取消后的迟到结果不推进账期。
UPDATE sys.sys_bill_backfill SET version=version+1,updated_at=now(),
next_month=CASE WHEN $3::bigint IS NULL THEN next_month ELSE (next_month+interval '1 month')::date END,
attempts=CASE WHEN $3 IS NULL THEN attempts ELSE 0 END,generated=generated+coalesce($3,0),
status=CASE WHEN $3 IS NULL AND attempts>=3 THEN 'failed'
    WHEN $3 IS NOT NULL AND next_month=end_month THEN 'succeeded' ELSE 'pending' END
WHERE id=$1 AND version=$2 AND status='running'
