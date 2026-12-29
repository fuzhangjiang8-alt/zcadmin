-- 单租户预估和生成可回退实时用量；批量预估仅查平台可见快照，缺失项必须在各自租户上下文补查。
WITH targets AS (
    SELECT id, code, name, currency,
           coalesce($3::integer, price_per_user_month_cents) AS price_user,
           coalesce($4::integer, price_per_gb_month_cents) AS price_gb
    FROM sys.sys_tenant WHERE deleted_at IS NULL AND ($1::uuid IS NULL OR id=$1)
    ORDER BY code LIMIT 20001
), usage_data AS (
    SELECT t.*,s.snapshot_days,
        coalesce(s.users, CASE WHEN $1 IS NOT NULL THEN
            (SELECT count(*) FROM sys.sys_user WHERE tenant_id=$1 AND deleted_at IS NULL) END, 0) AS users,
        coalesce(s.storage, CASE WHEN $1 IS NOT NULL THEN
            (SELECT sum(size_bytes) FROM sys.sys_file WHERE tenant_id=$1 AND deleted_at IS NULL) END, 0) AS storage,
        CASE WHEN s.users IS NOT NULL THEN 'snapshot' WHEN $1 IS NOT NULL THEN 'live' ELSE 'missing' END AS source
    FROM targets t CROSS JOIN LATERAL (
        SELECT count(*)::int AS snapshot_days,avg(user_count) AS users, avg(storage_used) AS storage
        FROM sys.sys_tenant_usage_snapshot
        WHERE tenant_id=t.id AND snapshot_date >= $2::date AND snapshot_date < $2::date + interval '1 month'
    ) s
), cost AS (
    SELECT *, ceil(users*price_user)::bigint AS user_amount,
              ceil(storage*price_gb/1073741824)::bigint AS storage_amount FROM usage_data
)
SELECT id, code, name, currency, price_user, price_gb, snapshot_days, users::float8, storage::float8,
       source, user_amount, storage_amount, user_amount + storage_amount AS total
FROM cost ORDER BY code
