-- =============================================================================
-- 0077_user_mfa_oidc.sql —— TOTP MFA 与企业 SSO 绑定（S7 / S8）
--
-- MFA：种子加密存 sys_user.mfa_secret_enc（ADR-0010 信封加密，AAD 绑定行）；
--      防重放用 mfa_last_step（只接受步号严格递增的验证码）。
-- 恢复码：只存「盐 + SHA-256」摘要（见 auth_mfa），明文仅 enrollment 时返回一次。
-- 登录挑战：token 只存摘要、5 分钟过期、最多 5 次尝试；该表按 token_hash 精确查询，
--      与 sys_session 同样不启用 RLS（登录完成前没有租户上下文），见 0025 说明。
-- SSO：sys_user_identity 记录外部 IdP 身份绑定（OIDC），(provider, subject) 全局唯一。
-- =============================================================================

ALTER TABLE sys.sys_user
    ADD COLUMN IF NOT EXISTS mfa_enabled boolean NOT NULL DEFAULT false,
    ADD COLUMN IF NOT EXISTS mfa_secret_enc text,
    ADD COLUMN IF NOT EXISTS mfa_last_step bigint,
    ADD COLUMN IF NOT EXISTS mfa_enabled_at timestamptz;

ALTER TABLE sys.sys_tenant
    ADD COLUMN IF NOT EXISTS mfa_required boolean NOT NULL DEFAULT false,
    ADD COLUMN IF NOT EXISTS mfa_required_for_admins boolean NOT NULL DEFAULT false;

CREATE TABLE IF NOT EXISTS sys.sys_mfa_challenge (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES sys.sys_tenant (id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES sys.sys_user (id) ON DELETE CASCADE,
    token_hash  text NOT NULL UNIQUE,
    kind        text NOT NULL CHECK (kind IN ('verify', 'setup')),
    expires_at  timestamptz NOT NULL,
    attempts    integer NOT NULL DEFAULT 0,
    created_at  timestamptz NOT NULL DEFAULT now(),
    created_by  uuid NOT NULL,
    deleted_at  timestamptz,
    version     integer NOT NULL DEFAULT 1
);

CREATE INDEX IF NOT EXISTS idx_sys_mfa_challenge_user
    ON sys.sys_mfa_challenge (tenant_id, user_id, expires_at);

CREATE TABLE IF NOT EXISTS sys.sys_user_mfa_recovery_code (
    id         uuid PRIMARY KEY,
    tenant_id  uuid NOT NULL REFERENCES sys.sys_tenant (id) ON DELETE CASCADE,
    user_id    uuid NOT NULL REFERENCES sys.sys_user (id) ON DELETE CASCADE,
    code_hash  text NOT NULL,
    salt       text NOT NULL,
    used_at    timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    created_by uuid NOT NULL,
    deleted_at timestamptz,
    version    integer NOT NULL DEFAULT 1
);

CREATE INDEX IF NOT EXISTS idx_sys_mfa_recovery_user
    ON sys.sys_user_mfa_recovery_code (tenant_id, user_id)
    WHERE used_at IS NULL AND deleted_at IS NULL;

ALTER TABLE sys.sys_user_mfa_recovery_code ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON sys.sys_user_mfa_recovery_code;
CREATE POLICY tenant_isolation ON sys.sys_user_mfa_recovery_code
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
ALTER TABLE sys.sys_user_mfa_recovery_code FORCE ROW LEVEL SECURITY;

CREATE TABLE IF NOT EXISTS sys.sys_user_identity (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES sys.sys_tenant (id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES sys.sys_user (id) ON DELETE CASCADE,
    provider    text NOT NULL,
    subject     text NOT NULL,
    email       text,
    created_at  timestamptz NOT NULL DEFAULT now(),
    created_by  uuid NOT NULL,
    deleted_at  timestamptz,
    version     integer NOT NULL DEFAULT 1,
    UNIQUE (provider, subject)
);

CREATE INDEX IF NOT EXISTS idx_sys_user_identity_user
    ON sys.sys_user_identity (tenant_id, user_id)
    WHERE deleted_at IS NULL;

ALTER TABLE sys.sys_user_identity ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON sys.sys_user_identity;
CREATE POLICY tenant_isolation ON sys.sys_user_identity
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
ALTER TABLE sys.sys_user_identity FORCE ROW LEVEL SECURITY;
