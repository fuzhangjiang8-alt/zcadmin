-- 同一租户的提示行重算串行化；仅持有事务锁，不等待外部投递。应用使用默认 READ COMMITTED。
-- 先取锁，再用独立语句读最新已提交状态；两个渠道共用租户锁，避免交叉锁序。
CREATE OR REPLACE FUNCTION sys.refresh_worker_wakeup(p_tenant uuid, p_kind text)
RETURNS void LANGUAGE plpgsql VOLATILE SET search_path = sys, pg_temp AS $$
DECLARE v_due timestamptz;
BEGIN
    IF current_setting('app.tenant_id', true) IS DISTINCT FROM p_tenant::text THEN
        RAISE EXCEPTION 'missing tenant context for wakeup';
    END IF;
    PERFORM pg_advisory_xact_lock(hashtextextended('worker-wakeup:' || p_tenant::text, 0));
    IF p_kind = 'outbox' THEN
        SELECT min(COALESCE(next_attempt_at, now())) INTO v_due FROM sys.sys_outbox_event
        WHERE tenant_id = p_tenant AND deleted_at IS NULL AND status IN ('pending', 'processing');
    ELSIF p_kind = 'notify' THEN
        SELECT min(COALESCE(next_attempt_at, now())) INTO v_due FROM sys.sys_notification
        WHERE tenant_id = p_tenant AND deleted_at IS NULL AND status IN ('pending', 'processing');
    ELSE
        RAISE EXCEPTION 'invalid worker kind';
    END IF;
    IF v_due IS NULL THEN
        DELETE FROM sys.sys_worker_wakeup WHERE kind = p_kind AND target_tenant_id = p_tenant;
    ELSE
        INSERT INTO sys.sys_worker_wakeup(kind, target_tenant_id, next_run_at, updated_at)
        VALUES (p_kind, p_tenant, v_due, now())
        ON CONFLICT (kind, target_tenant_id) DO UPDATE SET next_run_at = excluded.next_run_at, updated_at = now();
    END IF;
END;
$$;

CREATE OR REPLACE FUNCTION sys.fn_touch_worker_wakeup()
RETURNS trigger LANGUAGE plpgsql SET search_path = sys, pg_temp AS $$
BEGIN
    PERFORM sys.refresh_worker_wakeup(NEW.tenant_id, TG_ARGV[0]);
    RETURN NEW;
END;
$$;

-- 按租户回填，避免 FORCE RLS 下迁移角色扫描不到历史积压。使用事务局部设置。
DO $$
DECLARE t uuid; prev text := current_setting('app.tenant_id', true);
BEGIN
    FOR t IN SELECT id FROM sys.sys_tenant ORDER BY id LOOP
        PERFORM set_config('app.tenant_id', t::text, true);
        PERFORM sys.refresh_worker_wakeup(t, 'outbox');
        PERFORM sys.refresh_worker_wakeup(t, 'notify');
    END LOOP;
    PERFORM set_config('app.tenant_id', prev, true);
END;
$$;
