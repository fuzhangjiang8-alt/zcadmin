-- 只建新表及索引，无存量表锁；回退先禁用插件，恢复快照时同时保留解密密钥。
CREATE TABLE direct_message (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    created_by uuid NOT NULL,
    deleted_at timestamptz,
    version bigint NOT NULL DEFAULT 1,
    seq bigint GENERATED ALWAYS AS IDENTITY UNIQUE,
    recipient_id uuid NOT NULL CHECK (recipient_id <> created_by),
    client_id uuid NOT NULL,
    body_enc text NOT NULL,
    read_at timestamptz,
    UNIQUE (tenant_id, created_by, client_id)
);
CREATE INDEX dm_sent ON direct_message (tenant_id, created_by, recipient_id, seq DESC) WHERE deleted_at IS NULL;
CREATE INDEX dm_received ON direct_message (tenant_id, recipient_id, created_by, seq DESC) WHERE deleted_at IS NULL;
CREATE INDEX dm_unread ON direct_message (tenant_id, recipient_id, created_by) WHERE deleted_at IS NULL AND read_at IS NULL;
ALTER TABLE direct_message ENABLE ROW LEVEL SECURITY;
ALTER TABLE direct_message FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON direct_message
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
COMMENT ON TABLE direct_message IS '双人站内消息，created_by 为发送者';
COMMENT ON COLUMN direct_message.id IS '行主键';
COMMENT ON COLUMN direct_message.tenant_id IS '租户隔离键';
COMMENT ON COLUMN direct_message.created_at IS '服务端记录时间';
COMMENT ON COLUMN direct_message.created_by IS '操作用户';
COMMENT ON COLUMN direct_message.deleted_at IS '软删除时间';
COMMENT ON COLUMN direct_message.version IS '行版本';
COMMENT ON COLUMN direct_message.seq IS '服务端历史游标';
COMMENT ON COLUMN direct_message.recipient_id IS '同租户接收人';
COMMENT ON COLUMN direct_message.client_id IS '发送者范围内的幂等请求号';
COMMENT ON COLUMN direct_message.body_enc IS '平台加密正文，不导出明文';
COMMENT ON COLUMN direct_message.read_at IS '接收人首次确认时间，空为未读';
