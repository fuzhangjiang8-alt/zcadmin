// 只在无网络的临时 PostgreSQL 中加载合成数据。运行生产 SQL，检查结果与计划，不读取 DATABASE_URL。
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import { migrations, measurements } from './reference/postgres.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const sql = name => readFileSync(new URL('../crates/kernel/src/sql/bill_' + name + '.sql', import.meta.url), 'utf8');
const files = migrations(root).filter(item => item.schema === 'sys');
const seed = `
INSERT INTO sys.sys_tenant(id,code,name,price_per_user_month_cents,price_per_gb_month_cents)
SELECT gen_random_uuid(),'fixture-' || n,'Fixture',100,9 FROM generate_series(1,1000) n;
INSERT INTO sys.sys_tenant_usage_snapshot(id,tenant_id,snapshot_date,user_count,storage_used)
SELECT gen_random_uuid(),id,'2026-01-01'::date + d,4,1073741824 FROM sys.sys_tenant CROSS JOIN generate_series(0,30) d;
INSERT INTO sys.sys_tenant_bill(id,tenant_id,bill_month,total_cents,status,currency)
SELECT gen_random_uuid(),id,'2026-01-01'::date - m * interval '1 month',409,
  CASE WHEN m=22 THEN 'draft' WHEN m=23 THEN 'void' ELSE 'issued' END,
  CASE WHEN m%2=0 THEN 'CNY' ELSE 'USD' END FROM sys.sys_tenant CROSS JOIN generate_series(0,23) m;
INSERT INTO sys.sys_tenant_bill_payment(id,bill_id,tenant_id,amount_cents,kind,request_id)
SELECT gen_random_uuid(),id,tenant_id,amount,kind,gen_random_uuid() FROM sys.sys_tenant_bill
  CROSS JOIN (VALUES(100,'payment'),(20,'refund')) v(amount,kind) WHERE status='issued';
ANALYZE sys.sys_tenant; ANALYZE sys.sys_tenant_bill; ANALYZE sys.sys_tenant_bill_payment;
ANALYZE sys.sys_tenant_usage_snapshot;
PREPARE page_q(date,text,bigint,bigint) AS \n${sql('page')};
PREPARE recon_q(date,bigint) AS \n${sql('reconciliation')};
PREPARE quote_q(uuid,date,integer,integer) AS \n${sql('quote')};
CREATE TEMP TABLE page_result AS EXECUTE page_q('2026-01-01','issued',20,980);
CREATE TEMP TABLE recon_result AS EXECUTE recon_q(NULL,20001);
CREATE TEMP TABLE quote_result AS EXECUTE quote_q(NULL,'2026-01-01',NULL,NULL);
DO $$ BEGIN
 IF (SELECT count(*) FROM page_result WHERE paid_cents=80 AND bill_month='2026-01-01')<>20 OR
    (SELECT count(*) FROM recon_result WHERE bill_count=11 AND net_cents=880 AND outstanding_cents=3619)<>2000 OR
    (SELECT count(*) FROM quote_result WHERE total=409 AND source='snapshot')<>1000
 THEN RAISE EXCEPTION 'platform result mismatch'; END IF;
END $$;`;

// 只测固定查询，禁止传入用户提供的 SQL；单次热缓存时间不是 HTTP 吞吐或 P95。
const probes = [
  ['page', "page_q('2026-01-01','issued',20,980)", 20],
  ['reconciliation', 'recon_q(NULL,20001)', 2000],
  ['quote', "quote_q(NULL,'2026-01-01',NULL,NULL)", 1000],
];
const plan = probes.map(([name, query]) => `
DO $$ DECLARE p json; BEGIN
  EXECUTE $q$EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) EXECUTE ${query}$q$ INTO p;
  PERFORM set_config('probe.${name}', (p->0)::text, true);
END $$;
WITH plan AS (SELECT current_setting('probe.${name}')::json AS p)
SELECT concat('ZC_PERF:${name}:',(p->'Plan'->>'Actual Rows')::numeric::bigint,':',p->>'Execution Time',':',
    (p->'Plan'->>'Shared Hit Blocks')::int + (p->'Plan'->>'Shared Read Blocks')::int,':',
    p->'Plan'->>'Temp Written Blocks') FROM plan;`).join('\n');
const results = measurements([...files, { schema: 'sys', file: 'platform-capacity', sql: seed + plan }]);
assert.deepEqual(results.map(r => [r.query, r.rows]), probes.map(([name,,rows]) => [name, rows]));
console.table(results);
const budget = Number(process.env.PLATFORM_SQL_MAX_MS ?? 0);
assert.ok(Number.isFinite(budget) && budget >= 0, 'PLATFORM_SQL_MAX_MS 必须为非负数');
for (const result of results) {
  if (budget) assert.ok(result.ms <= budget, `${result.query} 超过 ${budget}ms`);
}
