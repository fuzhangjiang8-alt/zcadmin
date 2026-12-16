-- =============================================================================
-- 0005_todo_indexes.sql —— 待办检索索引（P0-3）
--
-- 待办视图按 (tenant_id, assignee_id, status) 与 (tenant_id, user_id, status)
-- 过滤步骤/逐人审批行；均为新增部分索引，不改历史数据，锁风险极低。
-- 回滚：DROP INDEX IF EXISTS workflow.idx_workflow_request_step_todo;
--       DROP INDEX IF EXISTS workflow.idx_workflow_step_approval_todo;
-- =============================================================================

CREATE INDEX IF NOT EXISTS idx_workflow_request_step_todo
    ON workflow_request_step (tenant_id, assignee_id, status, step_no)
    WHERE deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_workflow_step_approval_todo
    ON workflow_request_step_approval (tenant_id, user_id, status)
    WHERE deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_workflow_request_decision_handler
    ON workflow_request_decision (tenant_id, created_by, request_id)
    WHERE deleted_at IS NULL;
