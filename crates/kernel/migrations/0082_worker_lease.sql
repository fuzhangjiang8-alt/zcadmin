-- 0082_worker_lease.sql —— 后台投递任务领取租约
--
-- processing 状态避免慢速外部调用在 60 秒租约内被另一实例重复领取；
-- 租约到期后允许恢复任务重新进入 pending。迁移只扩展状态，不改变历史记录。

ALTER TABLE sys.sys_outbox_event
    DROP CONSTRAINT IF EXISTS sys_outbox_event_status_check;
ALTER TABLE sys.sys_outbox_event
    ADD CONSTRAINT sys_outbox_event_status_check
    CHECK (status IN ('pending', 'processing', 'published', 'dead'));
ALTER TABLE sys.sys_outbox_event ADD COLUMN IF NOT EXISTS lease_token uuid;

ALTER TABLE sys.sys_notification
    DROP CONSTRAINT IF EXISTS sys_notification_status_check;
ALTER TABLE sys.sys_notification
    ADD CONSTRAINT sys_notification_status_check
    CHECK (status IN ('pending', 'processing', 'sent', 'dead'));
ALTER TABLE sys.sys_notification ADD COLUMN IF NOT EXISTS lease_token uuid;

CREATE INDEX IF NOT EXISTS idx_sys_outbox_processing_lease
    ON sys.sys_outbox_event (next_attempt_at)
    WHERE status = 'processing' AND deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_sys_notification_processing_lease
    ON sys.sys_notification (next_attempt_at)
    WHERE status = 'processing' AND deleted_at IS NULL;
