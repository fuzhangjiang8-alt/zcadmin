-- =============================================================================
-- 0004_sign_mode_condition.sql —— 会签/或签、条件分支（F3 补全）
--
-- workflow_flow_step / workflow_request_step 新增：
--   sign_mode：single 单人 / any 或签（任一通过）/ all 会签（全部通过）；
--   approver_user_ids：user 型多审批人（定义侧）；role 型在发起时快照成员；
--   condition_min_amount_cents：金额条件，单据金额低于该值时该步跳过（skipped）。
-- workflow_request_step_approval：会签/或签的逐人审批行（发起快照，逐人表态）。
-- =============================================================================

ALTER TABLE workflow_flow_step
    ADD COLUMN IF NOT EXISTS sign_mode varchar(16) NOT NULL DEFAULT 'single'
        CHECK (sign_mode IN ('single', 'any', 'all')),
    ADD COLUMN IF NOT EXISTS approver_user_ids uuid[] NOT NULL DEFAULT '{}',
    ADD COLUMN IF NOT EXISTS condition_min_amount_cents bigint
        CHECK (condition_min_amount_cents IS NULL OR condition_min_amount_cents >= 0);

ALTER TABLE workflow_request_step
    ADD COLUMN IF NOT EXISTS sign_mode varchar(16) NOT NULL DEFAULT 'single'
        CHECK (sign_mode IN ('single', 'any', 'all'));

CREATE TABLE IF NOT EXISTS workflow_request_step_approval (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL,
    request_id  uuid NOT NULL REFERENCES workflow_request (id) ON DELETE CASCADE,
    step_id     uuid NOT NULL REFERENCES workflow_request_step (id) ON DELETE CASCADE,
    step_no     integer NOT NULL,
    user_id     uuid NOT NULL,
    status      varchar(16) NOT NULL DEFAULT 'pending'
                CHECK (status IN ('pending', 'approved', 'rejected')),
    note        varchar(500),
    decided_at  timestamptz,
    created_at  timestamptz NOT NULL DEFAULT now(),
    created_by  uuid NOT NULL,
    updated_at  timestamptz NOT NULL DEFAULT now(),
    deleted_at  timestamptz,
    version     integer NOT NULL DEFAULT 1
);

CREATE UNIQUE INDEX IF NOT EXISTS uq_workflow_step_approval_user
    ON workflow_request_step_approval (step_id, user_id)
    WHERE deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_workflow_step_approval_step
    ON workflow_request_step_approval (tenant_id, step_id)
    WHERE deleted_at IS NULL;

ALTER TABLE workflow_request_step_approval ENABLE ROW LEVEL SECURITY;
ALTER TABLE workflow_request_step_approval FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON workflow_request_step_approval;
CREATE POLICY tenant_isolation ON workflow_request_step_approval
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

COMMENT ON TABLE workflow_request_step_approval IS '会签/或签逐人审批行（发起时快照成员）';
