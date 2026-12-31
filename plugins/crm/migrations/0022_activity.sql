-- =============================================================================
-- 0022_activity.sql —— CRM 跟进记录与下一次联系
--
-- 设计：
--   - activity 是客户时间线中的业务跟进记录，按客户和租户归属；
--   - idempotency_key 由客户端生成，同一租户内重试只保留一条记录；
--   - next_action_* 表示下一次联系及提醒状态，提醒领取字段用于跨实例幂等扫描；
--   - 软删保留历史，数据权限仍按 owner_id / dept_id 过滤。
-- =============================================================================

CREATE TABLE IF NOT EXISTS activity (
    id                    uuid PRIMARY KEY,
    tenant_id             uuid NOT NULL,
    customer_id           uuid NOT NULL,
    activity_type         varchar(32) NOT NULL,
    subject               varchar(128) NOT NULL,
    content               text NOT NULL DEFAULT '',
    occurred_at           timestamptz NOT NULL DEFAULT now(),
    next_action_at        timestamptz,
    next_action_status    varchar(16) NOT NULL DEFAULT 'none',
    next_action_completed_at timestamptz,
    next_action_completed_by uuid,
    owner_id              uuid NOT NULL,
    dept_id               uuid,
    idempotency_key       varchar(128),
    reminder_claimed_at   timestamptz,
    reminder_claim_token  uuid,
    reminder_sent_at      timestamptz,
    version               bigint NOT NULL DEFAULT 0,
    created_at            timestamptz NOT NULL DEFAULT now(),
    created_by            uuid NOT NULL,
    updated_at            timestamptz,
    updated_by            uuid,
    deleted_at            timestamptz,
    CONSTRAINT ck_activity_type CHECK (
        activity_type IN ('phone', 'visit', 'email', 'meeting', 'note', 'system')
    ),
    CONSTRAINT ck_activity_next_action CHECK (
        (next_action_at IS NULL AND next_action_status = 'none')
        OR (next_action_at IS NOT NULL AND next_action_status IN ('pending', 'completed'))
    )
);

COMMENT ON TABLE activity IS 'CRM 客户跟进记录与下一次联系时间线';
COMMENT ON COLUMN activity.activity_type IS '跟进类型：电话/拜访/邮件/会议/备注/系统';
COMMENT ON COLUMN activity.idempotency_key IS '客户端请求幂等键，同一租户内重试复用同一记录';
COMMENT ON COLUMN activity.next_action_status IS '下一次联系状态：none/pending/completed';
COMMENT ON COLUMN activity.reminder_claim_token IS '提醒扫描领取令牌，避免多实例重复入队';

CREATE INDEX IF NOT EXISTS idx_activity_customer_timeline
    ON activity (tenant_id, customer_id, occurred_at DESC, id DESC)
    WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_activity_owner_next_action
    ON activity (tenant_id, owner_id, next_action_at, id)
    WHERE deleted_at IS NULL AND next_action_status = 'pending';
CREATE UNIQUE INDEX IF NOT EXISTS uq_activity_idempotency
    ON activity (tenant_id, idempotency_key)
    WHERE deleted_at IS NULL AND idempotency_key IS NOT NULL;

ALTER TABLE activity ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON activity;
CREATE POLICY tenant_isolation ON activity
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
ALTER TABLE activity FORCE ROW LEVEL SECURITY;
