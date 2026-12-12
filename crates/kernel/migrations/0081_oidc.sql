-- =============================================================================
-- 0081_oidc.sql —— OIDC 单点登录（S8）
--
-- sys_oidc_provider：租户级 IdP 配置（client_secret 信封加密）。
-- sys_oidc_transaction：授权事务（state 摘要 + nonce + PKCE verifier 密文），
--   按 state_hash 精确查询（同 session 例外不启用 RLS），一次性消费、10 分钟过期。
-- 身份绑定 sys_user_identity 已在 0077 建表。
-- =============================================================================

CREATE TABLE IF NOT EXISTS sys.sys_oidc_provider (
    id               uuid PRIMARY KEY,
    tenant_id        uuid NOT NULL REFERENCES sys.sys_tenant (id) ON DELETE CASCADE,
    name             text NOT NULL,
    issuer           text NOT NULL,
    client_id        text NOT NULL,
    client_secret_enc text NOT NULL DEFAULT '',
    enabled          boolean NOT NULL DEFAULT true,
    jit_provision    boolean NOT NULL DEFAULT false,
    default_role_id  uuid,
    created_at       timestamptz NOT NULL DEFAULT now(),
    created_by       uuid NOT NULL,
    updated_at       timestamptz NOT NULL DEFAULT now(),
    deleted_at       timestamptz,
    version          integer NOT NULL DEFAULT 1
);

CREATE UNIQUE INDEX IF NOT EXISTS uq_sys_oidc_provider_name
    ON sys.sys_oidc_provider (tenant_id, name)
    WHERE deleted_at IS NULL;

ALTER TABLE sys.sys_oidc_provider ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON sys.sys_oidc_provider;
CREATE POLICY tenant_isolation ON sys.sys_oidc_provider
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
ALTER TABLE sys.sys_oidc_provider FORCE ROW LEVEL SECURITY;

CREATE TABLE IF NOT EXISTS sys.sys_oidc_transaction (
    id                uuid PRIMARY KEY,
    tenant_id         uuid NOT NULL REFERENCES sys.sys_tenant (id) ON DELETE CASCADE,
    provider_id       uuid NOT NULL REFERENCES sys.sys_oidc_provider (id) ON DELETE CASCADE,
    state_hash        text NOT NULL UNIQUE,
    nonce             text NOT NULL,
    code_verifier_enc text NOT NULL,
    redirect_uri      text NOT NULL,
    redirect_after    text,
    expires_at        timestamptz NOT NULL,
    created_at        timestamptz NOT NULL DEFAULT now(),
    created_by        uuid NOT NULL,
    deleted_at        timestamptz,
    version           integer NOT NULL DEFAULT 1
);

CREATE INDEX IF NOT EXISTS idx_sys_oidc_transaction_expiry
    ON sys.sys_oidc_transaction (expires_at);
