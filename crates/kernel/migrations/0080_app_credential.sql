-- =============================================================================
-- 0080_app_credential.sql —— 应用凭据（F4 开放平台）
--
-- 每个凭据绑定一个服务账号用户（sys_user），scopes 为允许的权限点子集（收窄语义同 PAT）。
-- secret_hash：完整令牌的 SHA-256 摘要（Bearer 查表）；secret_enc：信封加密的密钥原文，
--   仅用于校验请求头 HMAC 签名（时间戳 + 方法 + 路径），从不下发（创建/轮换时一次性返回）。
-- =============================================================================

CREATE TABLE IF NOT EXISTS sys.sys_app_credential (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES sys.sys_tenant (id) ON DELETE CASCADE,
    app_id      text NOT NULL,
    name        text NOT NULL,
    user_id     uuid NOT NULL REFERENCES sys.sys_user (id) ON DELETE CASCADE,
    secret_hash text NOT NULL,
    secret_enc  text NOT NULL,
    scopes      text[] NOT NULL DEFAULT '{}',
    enabled     boolean NOT NULL DEFAULT true,
    expires_at  timestamptz,
    last_used_at timestamptz,
    created_at  timestamptz NOT NULL DEFAULT now(),
    created_by  uuid NOT NULL,
    updated_at  timestamptz NOT NULL DEFAULT now(),
    deleted_at  timestamptz,
    version     integer NOT NULL DEFAULT 1
);

CREATE UNIQUE INDEX IF NOT EXISTS uq_sys_app_credential_app
    ON sys.sys_app_credential (tenant_id, app_id)
    WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX IF NOT EXISTS uq_sys_app_credential_hash
    ON sys.sys_app_credential (secret_hash)
    WHERE deleted_at IS NULL;

ALTER TABLE sys.sys_app_credential ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON sys.sys_app_credential;
CREATE POLICY tenant_isolation ON sys.sys_app_credential
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
ALTER TABLE sys.sys_app_credential FORCE ROW LEVEL SECURITY;
