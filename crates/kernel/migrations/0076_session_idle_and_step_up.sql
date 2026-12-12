-- =============================================================================
-- 0076_session_idle_and_step_up.sql —— 会话空闲超时与敏感操作二次验证（S10）
--
-- last_seen_at：最近一次通过鉴权的时刻（每次 DB 回源校验时原子续期）；
-- authenticated_at：主认证完成时刻（密码登录 / 后续 MFA 完成时写入）；
-- stepped_up_at：最近一次敏感操作二次验证时刻（改密已自带旧密码校验，不重复要求）。
-- 存量会话以 created_at 回填三列，不改变既有 expires_at 语义。
-- =============================================================================

ALTER TABLE sys.sys_session
    ADD COLUMN IF NOT EXISTS last_seen_at timestamptz NOT NULL DEFAULT now(),
    ADD COLUMN IF NOT EXISTS authenticated_at timestamptz NOT NULL DEFAULT now(),
    ADD COLUMN IF NOT EXISTS stepped_up_at timestamptz;

-- 存量行在加列瞬间被默认值填为迁移时刻，这里统一回填为创建时间。
UPDATE sys.sys_session
SET last_seen_at = created_at,
    authenticated_at = created_at;

CREATE INDEX IF NOT EXISTS idx_sys_session_idle
    ON sys.sys_session (last_seen_at);
