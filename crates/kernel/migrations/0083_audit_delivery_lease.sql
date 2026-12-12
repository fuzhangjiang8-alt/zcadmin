-- 0083_audit_delivery_lease.sql —— 审计告警 Webhook 投递租约
--
-- 一、订阅投递 sys_audit_alert_delivery：
-- 领取时进入 processing 并写入 lease_token，避免慢速 Webhook 超过 60 秒租约后被
-- 另一实例按 pending 重复领取；租约到期（next_attempt_at <= now()）后允许重新领取。
-- 回写（成功/重试/死信）必须匹配 lease_token，旧 worker 迟到的结果不会覆盖新领取。
-- 该表 status 无 CHECK 约束，迁移只新增列与索引，不改变历史记录。
-- 二、租户级告警推送 sys_audit_alert：沿用 next_notify_at 作为租约截止时间，
-- 新增 notify_lease_token，成功/失败回写必须匹配令牌。
-- 回滚：DROP INDEX sys.idx_audit_alert_delivery_processing_lease;
--       UPDATE sys.sys_audit_alert_delivery SET status = 'pending' WHERE status = 'processing';
--       ALTER TABLE sys.sys_audit_alert_delivery DROP COLUMN lease_token;
--       ALTER TABLE sys.sys_audit_alert DROP COLUMN notify_lease_token;

ALTER TABLE sys.sys_audit_alert_delivery
    ADD COLUMN IF NOT EXISTS lease_token uuid;

CREATE INDEX IF NOT EXISTS idx_audit_alert_delivery_processing_lease
    ON sys.sys_audit_alert_delivery (tenant_id, next_attempt_at)
    WHERE status = 'processing';

ALTER TABLE sys.sys_audit_alert
    ADD COLUMN IF NOT EXISTS notify_lease_token uuid;
