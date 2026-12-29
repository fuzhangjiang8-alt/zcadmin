-- 导出队列沿用原租户任务表与 RLS；全局提示只用于调度，不存业务参数。
ALTER TABLE sys.sys_worker_wakeup DROP CONSTRAINT sys_worker_wakeup_kind_check,
    ADD CONSTRAINT sys_worker_wakeup_kind_check CHECK (kind IN ('outbox','notify','export')),
    ADD COLUMN export_lease_token uuid;
COMMENT ON COLUMN sys.sys_worker_wakeup.export_lease_token IS '导出占用的租户槽位标识；到期时间沿用 next_run_at';
ALTER TABLE sys.sys_export_task
    ADD COLUMN request_scope text,
    ADD COLUMN request_dept_id uuid,
    ADD COLUMN request_sensitive boolean NOT NULL DEFAULT false,
    ADD COLUMN lease_token uuid,
    ADD COLUMN lease_until timestamptz,
    ADD COLUMN attempts integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    ADD COLUMN truncated boolean NOT NULL DEFAULT false;
COMMENT ON COLUMN sys.sys_export_task.request_scope IS '提交时的数据范围；空表示历史任务，不自动重放';
COMMENT ON COLUMN sys.sys_export_task.request_dept_id IS '提交时所属部门，执行时校验';
COMMENT ON COLUMN sys.sys_export_task.request_sensitive IS '提交时允许导出敏感字段，执行时仍须复核';
COMMENT ON COLUMN sys.sys_export_task.lease_token IS '当前执行者唯一标识，防止过期执行者发布';
COMMENT ON COLUMN sys.sys_export_task.lease_until IS '执行租约截止时间';
COMMENT ON COLUMN sys.sys_export_task.attempts IS '已认领次数（含中断重领）';
COMMENT ON COLUMN sys.sys_export_task.truncated IS '内置导出实际命中行数超过文件上限';
CREATE INDEX idx_export_queue_due ON sys.sys_export_task(tenant_id,created_at,id)
    WHERE status IN ('pending','running') AND request_scope IS NOT NULL;
