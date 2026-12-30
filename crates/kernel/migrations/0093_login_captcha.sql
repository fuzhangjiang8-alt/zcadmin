-- =============================================================================
-- 0093_login_captcha.sql —— 登录图文验证码
--
-- 开关在 sys_login_policy.captcha_enabled：默认关闭以兼容既有登录客户端与自动化，
--   管理员在「用户管理 → 登录策略」开启或关闭；关闭时登录流程不要求验证码。
-- sys_captcha：按 id 精确查询、校验即删除（一次性）、120 秒过期。
--   与 sys_session / sys_mfa_challenge 同理不启用 RLS：登录完成前没有租户上下文，
--   所有访问都带租户条件并只按主键命中。
-- 回滚：DROP TABLE sys.sys_captcha;
--       ALTER TABLE sys.sys_login_policy DROP COLUMN captcha_enabled;
-- =============================================================================

ALTER TABLE sys.sys_login_policy
    ADD COLUMN IF NOT EXISTS captcha_enabled boolean NOT NULL DEFAULT false;

COMMENT ON TABLE sys.sys_login_policy IS '登录风控策略：失败锁定阈值、锁定时长、预警阈值与登录验证码开关';
COMMENT ON COLUMN sys.sys_login_policy.captcha_enabled IS '登录是否要求图文验证码';

CREATE TABLE IF NOT EXISTS sys.sys_captcha (
    id         uuid        PRIMARY KEY,
    tenant_id  uuid        NOT NULL REFERENCES sys.sys_tenant (id) ON DELETE CASCADE,
    code       varchar(16) NOT NULL,
    expires_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

COMMENT ON TABLE sys.sys_captcha IS '登录图文验证码：一次性消费、短时过期，登录完成前按 id 精确访问';
COMMENT ON COLUMN sys.sys_captcha.id IS '验证码标识，登录时随 captcha.id 提交';
COMMENT ON COLUMN sys.sys_captcha.tenant_id IS '所属租户，不同租户的验证码互不通用';
COMMENT ON COLUMN sys.sys_captcha.code IS '验证码答案（大写字母数字），校验即删除';
COMMENT ON COLUMN sys.sys_captcha.expires_at IS '过期时间，超时后校验失败';
COMMENT ON COLUMN sys.sys_captcha.created_at IS '签发时间';

CREATE INDEX IF NOT EXISTS idx_sys_captcha_expires
    ON sys.sys_captcha (expires_at);
CREATE INDEX IF NOT EXISTS idx_sys_captcha_tenant
    ON sys.sys_captcha (tenant_id, expires_at);
