-- =============================================================================
-- 0086_worker_wakeup_recompute.sql —— 活跃租户提示表精确维护（P1-1 修正）
--
-- 背景：0084 的触发器只做 LEAST 更新且从不删除行；outbox 投递后的清理 DELETE
-- 又在「到期任务为空但存在延后重试」时删掉了提示行，导致延后重试到期时缺少发现入口。
-- 在 FORCE RLS 下 `fn_due_tenant_ids`（SECURITY DEFINER 以表 owner 执行、owner 受
-- FORCE 约束）跨租户枚举会被策略过滤为 0 行，使问题进一步放大。
--
-- 修正：
--   1) 触发器按租户重算所有 pending/processing 事件的最小 next_attempt_at，
--      无待处理事件则删除提示行（提示表成为准确的数据源，不再依赖跨租户枚举）；
--   2) `fn_due_tenant_ids` 改为读取非 RLS 的 `sys_worker_wakeup`，消除 RLS 过滤问题；
--   3) 回填当前所有待处理事件对应的提示行（受 RLS 约束时仅覆盖可见租户，其余由触发器补）。
-- 回滚：重建 0084 中定义的函数体即可；本迁移不改表结构。
-- =============================================================================

CREATE OR REPLACE FUNCTION sys.fn_touch_worker_wakeup()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = sys, pg_temp
AS $$
DECLARE
    v_kind text := TG_ARGV[0];
    v_due  timestamptz;
BEGIN
    IF v_kind = 'outbox' THEN
        SELECT min(COALESCE(next_attempt_at, now())) INTO v_due
        FROM sys.sys_outbox_event
        WHERE tenant_id = NEW.tenant_id AND deleted_at IS NULL
          AND status IN ('pending', 'processing');
    ELSE
        SELECT min(COALESCE(next_attempt_at, now())) INTO v_due
        FROM sys.sys_notification
        WHERE tenant_id = NEW.tenant_id AND deleted_at IS NULL
          AND status IN ('pending', 'processing');
    END IF;
    IF v_due IS NULL THEN
        DELETE FROM sys.sys_worker_wakeup
        WHERE kind = v_kind AND target_tenant_id = NEW.tenant_id;
    ELSE
        INSERT INTO sys.sys_worker_wakeup (kind, target_tenant_id, next_run_at, updated_at)
        VALUES (v_kind, NEW.tenant_id, v_due, now())
        ON CONFLICT (kind, target_tenant_id) DO UPDATE
            SET next_run_at = EXCLUDED.next_run_at, updated_at = now();
    END IF;
    RETURN NEW;
END;
$$;

CREATE OR REPLACE FUNCTION sys.fn_due_tenant_ids(p_kind text)
RETURNS TABLE (tenant_id uuid)
LANGUAGE sql
SECURITY DEFINER
SET search_path = sys, pg_temp
AS $$
    SELECT w.target_tenant_id AS tenant_id
    FROM sys.sys_worker_wakeup w
    WHERE w.kind = p_kind AND w.next_run_at <= now();
$$;

REVOKE ALL ON FUNCTION sys.fn_due_tenant_ids(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION sys.fn_due_tenant_ids(text) TO PUBLIC;

-- 回填现有待处理事件（幂等）
INSERT INTO sys.sys_worker_wakeup (kind, target_tenant_id, next_run_at, updated_at)
SELECT 'outbox', tenant_id, min(COALESCE(next_attempt_at, now())), now()
FROM sys.sys_outbox_event
WHERE deleted_at IS NULL AND status IN ('pending', 'processing')
GROUP BY tenant_id
ON CONFLICT (kind, target_tenant_id) DO UPDATE
    SET next_run_at = EXCLUDED.next_run_at, updated_at = now();

INSERT INTO sys.sys_worker_wakeup (kind, target_tenant_id, next_run_at, updated_at)
SELECT 'notify', tenant_id, min(COALESCE(next_attempt_at, now())), now()
FROM sys.sys_notification
WHERE deleted_at IS NULL AND status IN ('pending', 'processing')
GROUP BY tenant_id
ON CONFLICT (kind, target_tenant_id) DO UPDATE
    SET next_run_at = EXCLUDED.next_run_at, updated_at = now();
