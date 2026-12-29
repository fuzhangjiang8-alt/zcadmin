// 在临时 PostgreSQL 单用户实例重放正式 SQL，用固定数据检查账务和补账。禁止连接业务库。
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { migrations, measurements } from './reference/postgres.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const files = migrations(root).filter(item => item.schema === 'sys');
const sql = name => readFileSync(new URL('../crates/kernel/src/sql/bill_' + name + '.sql', import.meta.url), 'utf8');
const uuid = n => "'00000000-0000-0000-0000-" + String(n).padStart(12, '0') + "'";
const org = uuid(1), a = uuid(2), b = uuid(3), job = uuid(4);
const cases = {
  status: 'uuid,text,bigint', alert: 'uuid,uuid,text,integer,uuid,bigint,uuid',
  due: 'uuid,integer', promise: 'uuid,uuid,integer', months: 'text', finish: 'uuid,bigint,bigint',
};
const prepare = Object.entries(cases).map(([name, types]) =>
  'PREPARE q_' + name + '(' + types + ') AS\n' + sql(name) + ';').join('\n');
const seed = `
${prepare}
INSERT INTO sys.sys_tenant(id,code,name) VALUES(${org},'regression','Fixture');
INSERT INTO sys.sys_tenant_bill(id,tenant_id,bill_month,total_cents,status,currency,version)
VALUES(${a},${org},'2025-01-01',10000,'draft','CNY',2),
      (${b},${org},'2025-02-01',20000,'issued','CNY',1),
      (gen_random_uuid(),${org},'2025-03-01',100,'paid','CNY',1),
      (gen_random_uuid(),${org},'2025-04-01',100,'void','CNY',1);
EXECUTE q_status(${a},'issued',1);
DO $$ BEGIN IF (SELECT status FROM sys.sys_tenant_bill WHERE id=${a})<>'draft' THEN RAISE EXCEPTION 'stale version'; END IF; END $$;
EXECUTE q_status(${a},'issued',2);
EXECUTE q_alert(gen_random_uuid(),${org},'system.tenant.bill.overdue.90',90,NULL,10000,${a});
EXECUTE q_alert(gen_random_uuid(),${org},'system.tenant.bill.overdue.90',90,NULL,20000,${b});
INSERT INTO sys.sys_tenant_bill_collection(id,tenant_id,bill_id,note,promised_date)
SELECT gen_random_uuid(),tenant_id,id,'sample',current_date FROM sys.sys_tenant_bill;
CREATE TEMP TABLE due AS EXECUTE q_due(${org},3);
UPDATE sys.sys_tenant_bill_collection SET promised_date=current_date-30,reminded_at=now()-interval '10 days' WHERE bill_id=${a};
CREATE TEMP TABLE expired AS EXECUTE q_promise(${org},${a},3);
CREATE TEMP TABLE fresh AS EXECUTE q_promise(${org},${b},3);
INSERT INTO sys.sys_job_schedule(job_key,period_key,status)
VALUES('tenant_bill_monthly','2025-01','succeeded'),('tenant_bill_monthly','2025-03','failed'),('tenant_bill_monthly','2025-04','succeeded');
CREATE TEMP TABLE due_months AS EXECUTE q_months('2025-05');
INSERT INTO sys.sys_bill_backfill(id,created_by,start_month,end_month,next_month)
VALUES(${job},${org},'2025-01-01','2025-02-01','2025-01-01');
${sql('claim')};
${sql('claim')};
EXECUTE q_finish(${job},2,999);
EXECUTE q_finish(${job},3,7);
${sql('claim')};
EXECUTE q_finish(${job},5,8);
DO $$ BEGIN
 IF (SELECT count(*) FROM sys.sys_audit_alert WHERE count=1 AND currency='CNY')<>2 OR
    (SELECT sum(amount_cents) FROM sys.sys_audit_alert)<>30000 OR
    (SELECT count(DISTINCT bill_id) FROM sys.sys_audit_alert)<>2 OR
    (SELECT count(*) FROM due)<>2 OR EXISTS(SELECT 1 FROM expired) OR (SELECT count(*) FROM fresh)<>1 OR
    (SELECT array_agg(period ORDER BY period) FROM due_months) IS DISTINCT FROM ARRAY['2025-02','2025-03','2025-05'] OR
    NOT EXISTS(SELECT 1 FROM sys.sys_bill_backfill WHERE generated=15 AND status='succeeded' AND next_month='2025-03-01')
 THEN RAISE EXCEPTION 'billing regression'; END IF;
END $$;
SELECT 'ZC_PERF:billing:1:0:0:0';`;
const results = measurements([...files, { schema: 'sys', file: 'billing-regression', sql: seed }]);
assert.equal(results[0]?.rows, 1);
console.log('账单乐观锁、金额独立、催收、跨月水位及补账接管 SQL 通过');
