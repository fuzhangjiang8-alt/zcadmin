-- 仅限已按 CI 建好两个非特权角色的独立测试库。由建库账号执行，所有样本都回滚。
BEGIN;
SELECT set_config('test.billing_org',gen_random_uuid()::text,true),
       set_config('test.billing_bill',gen_random_uuid()::text,true);
INSERT INTO sys.sys_tenant(id,code,name)
VALUES(current_setting('test.billing_org')::uuid,'bill_rls_test','Billing RLS fixture');
INSERT INTO sys.sys_tenant_bill(id,tenant_id,bill_month,total_cents,status,currency)
VALUES(current_setting('test.billing_bill')::uuid,current_setting('test.billing_org')::uuid,'2025-01-01',10000,'issued','CNY');
INSERT INTO sys.sys_tenant_bill_collection(id,tenant_id,bill_id,note,promised_date)
VALUES(gen_random_uuid(),current_setting('test.billing_org')::uuid,current_setting('test.billing_bill')::uuid,'sample',current_date);
INSERT INTO sys.sys_audit_alert(id,tenant_id,bill_id,action,window_start,window_end,count,threshold,amount_cents,currency)
VALUES(gen_random_uuid(),current_setting('test.billing_org')::uuid,current_setting('test.billing_bill')::uuid,
       'system.tenant.bill.overdue.90',now(),now(),1,90,10000,'CNY');
DO $$
DECLARE
    probe text;
    own_scope boolean;
    expected uuid := current_setting('test.billing_bill')::uuid;
    seen bigint;
BEGIN
    IF (SELECT tableowner FROM pg_tables WHERE schemaname='sys' AND tablename='sys_tenant_bill') IS DISTINCT FROM 'rls_owner'
        THEN RAISE EXCEPTION 'missing test table owner'; END IF;
    FOREACH probe IN ARRAY ARRAY['rls_owner','rls_probe'] LOOP
        IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname=probe AND NOT rolsuper AND NOT rolbypassrls)
            THEN RAISE EXCEPTION 'invalid test role'; END IF;
        EXECUTE format('SET LOCAL ROLE %I',probe);
        PERFORM set_config('app.platform','off',true);
        FOREACH own_scope IN ARRAY ARRAY[false,true] LOOP
            PERFORM set_config('app.tenant_id',CASE WHEN own_scope THEN current_setting('test.billing_org') ELSE gen_random_uuid()::text END,true);
            SELECT (SELECT count(*) FROM sys.sys_tenant_bill WHERE id=expected) +
                   (SELECT count(*) FROM sys.sys_tenant_bill_collection WHERE bill_id=expected) +
                   (SELECT count(*) FROM sys.sys_audit_alert WHERE bill_id=expected AND amount_cents=10000)
            INTO seen;
            IF seen <> (CASE WHEN own_scope THEN 3 ELSE 0 END) THEN RAISE EXCEPTION 'billing role assertion failed for %',probe; END IF;
        END LOOP;
        RESET ROLE;
    END LOOP;
END $$;
ROLLBACK;
