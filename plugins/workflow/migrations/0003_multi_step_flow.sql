-- =============================================================================
-- 0003_multi_step_flow.sql —— 多级审批流（F3）
--
-- workflow_flow / workflow_flow_step：流程定义（按 biz_type 套用，步骤可按用户/角色审批）。
-- workflow_request_step：发起时快照的步骤实例（定义变更不影响在途单据）。
-- workflow_request 新增 flow_id / current_step_no / total_steps；无流程单据保持单级流转。
-- 决议历史放宽 to_status='pending'，记录中间步骤通过（request_version 仍唯一）。
-- =============================================================================

CREATE TABLE IF NOT EXISTS workflow_flow (
    id         uuid PRIMARY KEY,
    tenant_id  uuid NOT NULL,
    code       varchar(64) NOT NULL,
    name       varchar(128) NOT NULL,
    biz_type   varchar(32) NOT NULL DEFAULT 'general',
    enabled    boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    created_by uuid NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    deleted_at timestamptz,
    version    integer NOT NULL DEFAULT 1
);

CREATE UNIQUE INDEX IF NOT EXISTS uq_workflow_flow_tenant_code
    ON workflow_flow (tenant_id, code)
    WHERE deleted_at IS NULL;

CREATE TABLE IF NOT EXISTS workflow_flow_step (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL,
    flow_id       uuid NOT NULL REFERENCES workflow_flow (id) ON DELETE CASCADE,
    step_no       integer NOT NULL CHECK (step_no >= 1),
    name          varchar(128) NOT NULL,
    approver_kind varchar(16) NOT NULL CHECK (approver_kind IN ('user', 'role')),
    approver_ref  uuid NOT NULL,
    timeout_hours integer CHECK (timeout_hours IS NULL OR timeout_hours >= 1),
    created_at    timestamptz NOT NULL DEFAULT now(),
    created_by    uuid NOT NULL,
    updated_at    timestamptz NOT NULL DEFAULT now(),
    deleted_at    timestamptz,
    version       integer NOT NULL DEFAULT 1
);

CREATE UNIQUE INDEX IF NOT EXISTS uq_workflow_flow_step_no
    ON workflow_flow_step (flow_id, step_no)
    WHERE deleted_at IS NULL;

ALTER TABLE workflow_request
    ADD COLUMN IF NOT EXISTS flow_id uuid REFERENCES workflow_flow (id),
    ADD COLUMN IF NOT EXISTS current_step_no integer,
    ADD COLUMN IF NOT EXISTS total_steps integer NOT NULL DEFAULT 0;

CREATE TABLE IF NOT EXISTS workflow_request_step (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL,
    request_id    uuid NOT NULL REFERENCES workflow_request (id) ON DELETE CASCADE,
    step_no       integer NOT NULL CHECK (step_no >= 1),
    name          varchar(128) NOT NULL,
    approver_kind varchar(16) NOT NULL CHECK (approver_kind IN ('user', 'role')),
    approver_ref  uuid NOT NULL,
    assignee_id   uuid,
    status        varchar(16) NOT NULL DEFAULT 'pending'
                  CHECK (status IN ('pending', 'approved', 'rejected', 'skipped', 'cancelled')),
    note          varchar(500),
    decided_by    uuid,
    decided_at    timestamptz,
    due_at        timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now(),
    created_by    uuid NOT NULL,
    updated_at    timestamptz NOT NULL DEFAULT now(),
    deleted_at    timestamptz,
    version       integer NOT NULL DEFAULT 1
);

CREATE UNIQUE INDEX IF NOT EXISTS uq_workflow_request_step_no
    ON workflow_request_step (request_id, step_no)
    WHERE deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_workflow_request_step_tenant
    ON workflow_request_step (tenant_id, request_id, step_no)
    WHERE deleted_at IS NULL;

ALTER TABLE workflow_request_decision
    DROP CONSTRAINT IF EXISTS workflow_request_decision_to_status_check;
ALTER TABLE workflow_request_decision
    ADD CONSTRAINT workflow_request_decision_to_status_check
    CHECK (to_status IN ('pending', 'approved', 'rejected', 'cancelled'));

DO $$
DECLARE
    t text;
BEGIN
    FOREACH t IN ARRAY ARRAY[
        'workflow_flow', 'workflow_flow_step', 'workflow_request_step'
    ] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', t);
        EXECUTE format('DROP POLICY IF EXISTS tenant_isolation ON %I', t);
        EXECUTE format(
            'CREATE POLICY tenant_isolation ON %I USING (tenant_id = NULLIF(current_setting(''app.tenant_id'', true), '''')::uuid) WITH CHECK (tenant_id = NULLIF(current_setting(''app.tenant_id'', true), '''')::uuid)',
            t
        );
    END LOOP;
END $$;

COMMENT ON TABLE workflow_flow IS '审批流程定义';
COMMENT ON TABLE workflow_flow_step IS '审批流程步骤定义（用户/角色审批）';
COMMENT ON TABLE workflow_request_step IS '审批单步骤实例（发起时快照）';
