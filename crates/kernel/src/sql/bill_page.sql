-- 账单先分页，再合并本页流水；容量回归与运行时共用。
SELECT b.id,b.tenant_id,b.tenant_code,b.tenant_name,b.bill_month,b.currency,b.usage_source,b.version,b.snapshot_days,
       ((b.bill_month + interval '1 month')::date - b.bill_month) AS month_days,
       b.avg_users::float8 AS avg_users,b.avg_storage_bytes,b.user_amount_cents,b.storage_amount_cents,b.total_cents,
       COALESCE((SELECT sum(CASE WHEN p.kind='refund' THEN -p.amount_cents ELSE p.amount_cents END)
                 FROM sys.sys_tenant_bill_payment p WHERE p.bill_id=b.id),0)::bigint AS paid_cents,
       b.status,b.created_at
FROM (SELECT b.*,t.code AS tenant_code,t.name AS tenant_name FROM sys.sys_tenant_bill b
      JOIN sys.sys_tenant t ON t.id=b.tenant_id
      WHERE ($1::date IS NULL OR b.bill_month=$1) AND ($2::text IS NULL OR b.status=$2)
      ORDER BY b.bill_month DESC,t.code,b.id LIMIT $3 OFFSET $4) b
ORDER BY b.bill_month DESC,b.tenant_code,b.id
