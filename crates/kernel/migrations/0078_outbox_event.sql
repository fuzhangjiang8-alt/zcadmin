-- =============================================================================
-- 0078_outbox_event.sql —— 事务 Outbox 事件总线（F1，落实 ADR-0009）
--
-- 业务事务内写入本表（与业务数据同提交），后台 worker 按 topic 分发给插件注册的
-- handler：至少一次投递 + 失败指数退避 + 5 次后死信。事件只增不改业务状态，
-- handler 必须幂等（at-least-once 语义）。
-- =============================================================================

CREATE TABLE IF NOT EXISTS sys.sys_outbox_event (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES sys.sys_tenant (id) ON DELETE CASCADE,
    topic          text NOT NULL,
    aggregate_type text,
    aggregate_id   text,
    payload        jsonb NOT NULL DEFAULT '{}'::jsonb,
    status         text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'published', 'dead')),
    attempts       integer NOT NULL DEFAULT 0,
    next_attempt_at timestamptz,
    last_error     text,
    published_at   timestamptz,
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    created_by     uuid NOT NULL,
    deleted_at     timestamptz,
    version        integer NOT NULL DEFAULT 1
);

CREATE INDEX IF NOT EXISTS idx_sys_outbox_pending
    ON sys.sys_outbox_event (tenant_id, next_attempt_at, created_at)
    WHERE status = 'pending' AND deleted_at IS NULL;

ALTER TABLE sys.sys_outbox_event ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON sys.sys_outbox_event;
CREATE POLICY tenant_isolation ON sys.sys_outbox_event
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
ALTER TABLE sys.sys_outbox_event FORCE ROW LEVEL SECURITY;

COMMENT ON TABLE sys.sys_outbox_event IS '事务 Outbox：与业务同事务写入，后台至少一次投递';
