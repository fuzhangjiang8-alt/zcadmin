-- 在平台选主锁内认领一个月份，三次中断进入人工恢复。
UPDATE sys.sys_bill_backfill
SET status=CASE WHEN attempts>=3 THEN 'failed' ELSE 'running' END,
attempts=least(attempts+1,3),updated_at=now(),version=version+1
WHERE status IN ('pending','running') RETURNING *
