-- =============================================================================
-- 0085_worker_due_discovery.sql —— 后台投递到期租户发现（P1-1）
--
-- SECURITY DEFINER 函数仅返回存在到期 pending/processing 工作的去重 tenant_id，
-- 不暴露任何业务列；受限 search_path 防劫持。配合 0084 的 wakeup 提示表，
-- 使 dispatch_pending 免全租户空扫且不受 FORCE RLS 对跨租户枚举的限制。
-- =============================================================================

CREATE OR REPLACE FUNCTION sys.fn_due_tenant_ids(p_kind text)
RETURNS TABLE (tenant_id uuid)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = sys, pg_temp
AS $$
BEGIN
    IF p_kind = 'outbox' THEN
        RETURN QUERY
        SELECT DISTINCT e.tenant_id
        FROM sys.sys_outbox_event e
        WHERE e.deleted_at IS NULL
          AND ((e.status = 'pending' AND (e.next_attempt_at IS NULL OR e.next_attempt_at <= now()))
               OR (e.status = 'processing' AND e.next_attempt_at <= now()));
    ELSIF p_kind = 'notify' THEN
        RETURN QUERY
        SELECT DISTINCT n.tenant_id
        FROM sys.sys_notification n
        WHERE n.deleted_at IS NULL
          AND ((n.status = 'pending' AND (n.next_attempt_at IS NULL OR n.next_attempt_at <= now()))
               OR (n.status = 'processing' AND n.next_attempt_at <= now()));
    END IF;
    RETURN;
END;
$$;

REVOKE ALL ON FUNCTION sys.fn_due_tenant_ids(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION sys.fn_due_tenant_ids(text) TO PUBLIC;

COMMENT ON FUNCTION sys.fn_due_tenant_ids(text) IS '后台投递到期租户发现：仅返回有到期工作的 tenant_id（P1-1）';
