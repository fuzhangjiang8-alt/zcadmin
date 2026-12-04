-- 审批决议随主表状态同事务提交。存量终态记录保留主表已有的处理人、意见和时间。
-- 应用回退时保留新表。确认历史已归档后才可在单独的恢复流程移除。
CREATE TABLE workflow_request_decision (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    request_id uuid NOT NULL REFERENCES workflow_request(id) ON DELETE CASCADE,
    request_version integer NOT NULL,
    from_status varchar(16) NOT NULL CHECK (from_status = 'pending'),
    to_status varchar(16) NOT NULL CHECK (to_status IN ('approved', 'rejected', 'cancelled')),
    note varchar(500),
    created_at timestamptz NOT NULL,
    created_by uuid NOT NULL,
    deleted_at timestamptz,
    version integer NOT NULL DEFAULT 1,
    UNIQUE (tenant_id, request_id, request_version)
);

CREATE INDEX idx_workflow_decision_request ON workflow_request_decision (request_id);
ALTER TABLE workflow_request_decision ENABLE ROW LEVEL SECURITY;
ALTER TABLE workflow_request_decision FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON workflow_request_decision
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

COMMENT ON TABLE workflow_request_decision IS '审批单状态变更历史';
COMMENT ON COLUMN workflow_request_decision.request_version IS '此次决议生成的审批单版本';
