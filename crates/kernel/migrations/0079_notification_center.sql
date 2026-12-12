-- =============================================================================
-- 0079_notification_center.sql —— 统一通知中心（F2）
--
-- sys_notification：面向单个用户的定向通知（与租户广播公告 sys_notice 并存）。
-- sys_notify_channel：租户级渠道配置（webhook / email / sms 网关），
--   config_enc 为信封加密后的 JSON（url/token/secret 不落明文）。
-- 投递语义：至少一次 + 指数退避，5 次后死信；站内本身即时可见。
-- =============================================================================

CREATE TABLE IF NOT EXISTS sys.sys_notification (
    id              uuid PRIMARY KEY,
    tenant_id       uuid NOT NULL REFERENCES sys.sys_tenant (id) ON DELETE CASCADE,
    user_id         uuid NOT NULL REFERENCES sys.sys_user (id) ON DELETE CASCADE,
    kind            text NOT NULL,
    title           text NOT NULL,
    content         text NOT NULL DEFAULT '',
    payload         jsonb NOT NULL DEFAULT '{}'::jsonb,
    status          text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'sent', 'dead')),
    attempts        integer NOT NULL DEFAULT 0,
    next_attempt_at timestamptz,
    last_error      text,
    sent_at         timestamptz,
    read_at         timestamptz,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    created_by      uuid NOT NULL,
    deleted_at      timestamptz,
    version         integer NOT NULL DEFAULT 1
);

CREATE INDEX IF NOT EXISTS idx_sys_notification_user
    ON sys.sys_notification (tenant_id, user_id, created_at DESC)
    WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_sys_notification_pending
    ON sys.sys_notification (tenant_id, next_attempt_at)
    WHERE status = 'pending' AND deleted_at IS NULL;

ALTER TABLE sys.sys_notification ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON sys.sys_notification;
CREATE POLICY tenant_isolation ON sys.sys_notification
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
ALTER TABLE sys.sys_notification FORCE ROW LEVEL SECURITY;

CREATE TABLE IF NOT EXISTS sys.sys_notify_channel (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES sys.sys_tenant (id) ON DELETE CASCADE,
    channel     text NOT NULL CHECK (channel IN ('webhook', 'email', 'sms')),
    enabled     boolean NOT NULL DEFAULT true,
    config_enc  text NOT NULL DEFAULT '',
    created_at  timestamptz NOT NULL DEFAULT now(),
    created_by  uuid NOT NULL,
    updated_at  timestamptz NOT NULL DEFAULT now(),
    deleted_at  timestamptz,
    version     integer NOT NULL DEFAULT 1,
    UNIQUE (tenant_id, channel)
);

ALTER TABLE sys.sys_notify_channel ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON sys.sys_notify_channel;
CREATE POLICY tenant_isolation ON sys.sys_notify_channel
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
ALTER TABLE sys.sys_notify_channel FORCE ROW LEVEL SECURITY;
