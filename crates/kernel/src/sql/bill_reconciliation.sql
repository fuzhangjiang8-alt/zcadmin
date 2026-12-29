-- 对账先分别合并正式账单和对应流水，避免重复计本金或按每张账单建中间分组。
WITH official AS NOT MATERIALIZED (
    SELECT id,tenant_id,currency,total_cents FROM sys.sys_tenant_bill
    WHERE status IN ('issued','paid') AND ($1::date IS NULL OR bill_month=$1)
), billed AS (
    SELECT tenant_id,currency,count(*) AS bill_count,sum(total_cents)::bigint AS total_cents
    FROM official GROUP BY tenant_id,currency
), payments AS (
    SELECT b.tenant_id,b.currency,
           sum(p.amount_cents) FILTER (WHERE p.kind='payment') AS paid,
           sum(p.amount_cents) FILTER (WHERE p.kind='refund') AS refunded
    FROM official b JOIN sys.sys_tenant_bill_payment p ON p.bill_id=b.id
    GROUP BY b.tenant_id,b.currency
), combined AS (
    SELECT b.*,coalesce(p.paid,0) AS paid,coalesce(p.refunded,0) AS refunded
    FROM billed b LEFT JOIN payments p USING (tenant_id,currency)
)
SELECT t.id AS tenant_id,t.code AS tenant_code,t.name AS tenant_name,b.currency,
       b.bill_count,b.total_cents,b.paid::bigint AS paid_cents,b.refunded::bigint AS refunded_cents,
       (b.paid-b.refunded)::bigint AS net_cents,
       (b.total_cents-b.paid+b.refunded)::bigint AS outstanding_cents
FROM combined b JOIN sys.sys_tenant t ON t.id=b.tenant_id
ORDER BY t.code,b.currency LIMIT $2
