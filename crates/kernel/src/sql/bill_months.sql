-- 从已登记的最早周期查找空洞，首次部署仅出上月。
WITH known AS (
SELECT period_key,status FROM sys.sys_job_schedule WHERE job_key='tenant_bill_monthly' AND period_key<=$1
AND period_key ~ '^[0-9]{4}-(0[1-9]|1[0-2])$'),
months AS (SELECT to_char(m,'YYYY-MM') AS period FROM generate_series(
    (coalesce((SELECT min(period_key) FROM known),$1)||'-01')::date::timestamp,
    ($1||'-01')::date::timestamp,interval '1 month') m)
SELECT period FROM months WHERE NOT EXISTS(SELECT 1 FROM known WHERE period_key=period AND status='succeeded')
ORDER BY period LIMIT 3
