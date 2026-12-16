-- =============================================================================
-- 0084_commercial_platform_hardening.sql —— 商业级中台底座加固迁移
--
-- 目的：
--   1. 新增开放平台应用凭据独立权限点 system:app_credential:manage（租户级可授）；
--   2. 新增审计哈希链单行链头与增量巡检状态表 sys.sys_audit_chain_head（P0-4）；
--   3. 新增持久化物理存储垃圾回收队列 sys.sys_storage_gc（P0-5）；
--   4. 新增 Outbox 多订阅者幂等消费账本 sys.sys_outbox_inbox 与订阅者投递状态表
--      sys.sys_outbox_delivery（P1-1 / ADR-0013）；
--   5. 新增通知渠道级投递隔离表 sys.sys_notification_delivery（P1-1）；
--   6. 新增免全租户空扫的工作提示索引表 sys.sys_worker_wakeup 及自动维护触发器（P1-1）；
--   7. 新增后台周期任务执行水位账本 sys.sys_job_schedule（P1-2）；
--   8. 扩展 sys.sys_oidc_provider 邮箱域名白名单与邮箱自动绑定开关（P1-3）。
--
-- 兼容性与锁风险：
--   全部为新增表、新增带默认值的列及幂等权限点插入，不重写历史大表，锁风险极低。
--
-- 回滚方式：
--   DROP TRIGGER IF EXISTS trg_sys_outbox_wakeup ON sys.sys_outbox_event;
--   DROP TRIGGER IF EXISTS trg_sys_notification_wakeup ON sys.sys_notification;
--   DROP FUNCTION IF EXISTS sys.fn_touch_worker_wakeup();
--   DROP TABLE IF EXISTS sys.sys_notification_delivery;
--   DROP TABLE IF EXISTS sys.sys_outbox_delivery;
--   DROP TABLE IF EXISTS sys.sys_outbox_inbox;
--   DROP TABLE IF EXISTS sys.sys_worker_wakeup;
--   DROP TABLE IF EXISTS sys.sys_job_schedule;
--   DROP TABLE IF EXISTS sys.sys_storage_gc;
--   DROP TABLE IF EXISTS sys.sys_audit_chain_head;
--   ALTER TABLE sys.sys_oidc_provider DROP COLUMN IF EXISTS allowed_email_domains,
--                                     DROP COLUMN IF EXISTS auto_bind_email;
--   DELETE FROM sys.sys_permission WHERE code = 'system:app_credential:manage';
-- =============================================================================

-- 1. 开放平台应用凭据专属管理权限（租户级）
INSERT INTO sys.sys_permission (id, plugin, code, name, scope)
VALUES ('00000000-0000-7000-8000-000000000c01', 'system', 'system:app_credential:manage', '开放平台应用凭据管理', 'tenant')
ON CONFLICT (code) DO UPDATE SET name = EXCLUDED.name, scope = EXCLUDED.scope;

-- 2. 审计哈希链链头与增量校验快照表（消除跨分区全表加载与校验写锁）
CREATE TABLE IF NOT EXISTS sys.sys_audit_chain_head (
    tenant_id            uuid PRIMARY KEY REFERENCES sys.sys_tenant (id) ON DELETE CASCADE,
    last_seq             bigint NOT NULL DEFAULT 0,
    last_entry_hash      text NOT NULL,
    verified_up_to_seq   bigint NOT NULL DEFAULT 0,
    verified_anchor_hash text,
    last_verified_at     timestamptz,
    last_valid           boolean NOT NULL DEFAULT true,
    broken_at            uuid,
    broken_reason        text,
    created_at           timestamptz NOT NULL DEFAULT now(),
    created_by           uuid NOT NULL,
    updated_at           timestamptz NOT NULL DEFAULT now(),
    deleted_at           timestamptz,
    version              integer NOT NULL DEFAULT 1
);

COMMENT ON TABLE sys.sys_audit_chain_head IS '审计哈希链租户链头与增量巡检快照（O(1) 追加与分批无锁校验）';

ALTER TABLE sys.sys_audit_chain_head ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON sys.sys_audit_chain_head;
CREATE POLICY tenant_isolation ON sys.sys_audit_chain_head
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
ALTER TABLE sys.sys_audit_chain_head FORCE ROW LEVEL SECURITY;

CREATE INDEX IF NOT EXISTS idx_sys_audit_log_chain_seq
    ON sys.sys_audit_log (tenant_id, chain_seq);

-- 3. 全局物理存储垃圾回收队列（无 tenant_id 外键，确保退租物理删行后仍可擦除残留文件）
CREATE TABLE IF NOT EXISTS sys.sys_storage_gc (
    id              uuid PRIMARY KEY,
    storage_key     text NOT NULL UNIQUE,
    is_prefix       boolean NOT NULL DEFAULT false,
    reason          text NOT NULL DEFAULT '',
    attempts        integer NOT NULL DEFAULT 0,
    next_attempt_at timestamptz NOT NULL DEFAULT now(),
    last_error      text,
    created_at      timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_sys_storage_gc_due
    ON sys.sys_storage_gc (next_attempt_at)
    WHERE attempts < 10;

COMMENT ON TABLE sys.sys_storage_gc IS '物理存储异步回收队列：承接软删失败、上传回滚与退租目录擦除';

-- 4. Outbox 多订阅者幂等消费账本与订阅投递明细
CREATE TABLE IF NOT EXISTS sys.sys_outbox_inbox (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES sys.sys_tenant (id) ON DELETE CASCADE,
    subscriber   text NOT NULL,
    event_id     uuid NOT NULL,
    processed_at timestamptz NOT NULL DEFAULT now(),
    created_at   timestamptz NOT NULL DEFAULT now(),
    created_by   uuid NOT NULL,
    deleted_at   timestamptz,
    version      integer NOT NULL DEFAULT 1,
    UNIQUE (tenant_id, subscriber, event_id)
);

COMMENT ON TABLE sys.sys_outbox_inbox IS 'Outbox 订阅者幂等消费去重账本';

ALTER TABLE sys.sys_outbox_inbox ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON sys.sys_outbox_inbox;
CREATE POLICY tenant_isolation ON sys.sys_outbox_inbox
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
ALTER TABLE sys.sys_outbox_inbox FORCE ROW LEVEL SECURITY;

CREATE TABLE IF NOT EXISTS sys.sys_outbox_delivery (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES sys.sys_tenant (id) ON DELETE CASCADE,
    event_id     uuid NOT NULL REFERENCES sys.sys_outbox_event (id) ON DELETE CASCADE,
    subscriber   text NOT NULL,
    status       text NOT NULL DEFAULT 'published' CHECK (status IN ('pending', 'published', 'dead')),
    attempts     integer NOT NULL DEFAULT 0,
    last_error   text,
    delivered_at timestamptz,
    created_at   timestamptz NOT NULL DEFAULT now(),
    created_by   uuid NOT NULL,
    updated_at   timestamptz NOT NULL DEFAULT now(),
    deleted_at   timestamptz,
    version      integer NOT NULL DEFAULT 1,
    UNIQUE (tenant_id, event_id, subscriber)
);

COMMENT ON TABLE sys.sys_outbox_delivery IS 'Outbox 多订阅者扇出投递状态记录';

ALTER TABLE sys.sys_outbox_delivery ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON sys.sys_outbox_delivery;
CREATE POLICY tenant_isolation ON sys.sys_outbox_delivery
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
ALTER TABLE sys.sys_outbox_delivery FORCE ROW LEVEL SECURITY;

-- 5. 通知渠道级投递隔离表（防止部分渠道失败重试时重复发送已成功的邮件/短信）
CREATE TABLE IF NOT EXISTS sys.sys_notification_delivery (
    id              uuid PRIMARY KEY,
    tenant_id       uuid NOT NULL REFERENCES sys.sys_tenant (id) ON DELETE CASCADE,
    notification_id uuid NOT NULL REFERENCES sys.sys_notification (id) ON DELETE CASCADE,
    channel         text NOT NULL CHECK (channel IN ('webhook', 'email', 'sms')),
    status          text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'sent', 'dead')),
    attempts        integer NOT NULL DEFAULT 0,
    last_error      text,
    sent_at         timestamptz,
    created_at      timestamptz NOT NULL DEFAULT now(),
    created_by      uuid NOT NULL,
    updated_at      timestamptz NOT NULL DEFAULT now(),
    deleted_at      timestamptz,
    version         integer NOT NULL DEFAULT 1,
    UNIQUE (tenant_id, notification_id, channel)
);

COMMENT ON TABLE sys.sys_notification_delivery IS '通知中心按渠道独立记录投递状态，避免跨渠道重试重发';

ALTER TABLE sys.sys_notification_delivery ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON sys.sys_notification_delivery;
CREATE POLICY tenant_isolation ON sys.sys_notification_delivery
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
ALTER TABLE sys.sys_notification_delivery FORCE ROW LEVEL SECURITY;

-- 6. 免全租户空扫的活跃工作提示表（仅保存目标租户 ID 与最早到期时刻，不含业务载荷）
CREATE TABLE IF NOT EXISTS sys.sys_worker_wakeup (
    kind             text NOT NULL CHECK (kind IN ('outbox', 'notify')),
    target_tenant_id uuid NOT NULL REFERENCES sys.sys_tenant (id) ON DELETE CASCADE,
    next_run_at      timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (kind, target_tenant_id)
);

CREATE INDEX IF NOT EXISTS idx_sys_worker_wakeup_due
    ON sys.sys_worker_wakeup (kind, next_run_at);

COMMENT ON TABLE sys.sys_worker_wakeup IS '后台投递活跃租户索引提示表：消除千租户空载轮询';

CREATE OR REPLACE FUNCTION sys.fn_touch_worker_wakeup()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = sys, pg_temp
AS $$
DECLARE
    v_kind text := TG_ARGV[0];
    v_due  timestamptz;
BEGIN
    IF NEW.deleted_at IS NOT NULL THEN
        RETURN NEW;
    END IF;
    IF NEW.status IN ('pending', 'processing') THEN
        v_due := COALESCE(NEW.next_attempt_at, now());
        INSERT INTO sys.sys_worker_wakeup (kind, target_tenant_id, next_run_at, updated_at)
        VALUES (v_kind, NEW.tenant_id, v_due, now())
        ON CONFLICT (kind, target_tenant_id) DO UPDATE
            SET next_run_at = LEAST(sys.sys_worker_wakeup.next_run_at, EXCLUDED.next_run_at),
                updated_at = now();
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS trg_sys_outbox_wakeup ON sys.sys_outbox_event;
CREATE TRIGGER trg_sys_outbox_wakeup
    AFTER INSERT OR UPDATE OF status, next_attempt_at, deleted_at ON sys.sys_outbox_event
    FOR EACH ROW EXECUTE FUNCTION sys.fn_touch_worker_wakeup('outbox');

DROP TRIGGER IF EXISTS trg_sys_notification_wakeup ON sys.sys_notification;
CREATE TRIGGER trg_sys_notification_wakeup
    AFTER INSERT OR UPDATE OF status, next_attempt_at, deleted_at ON sys.sys_notification
    FOR EACH ROW EXECUTE FUNCTION sys.fn_touch_worker_wakeup('notify');

-- 补充带 tenant_id 前缀的 processing 复合索引（修正 0082 缺租户前缀问题）
CREATE INDEX IF NOT EXISTS idx_sys_outbox_tenant_claim
    ON sys.sys_outbox_event (tenant_id, status, next_attempt_at, created_at)
    WHERE status IN ('pending', 'processing') AND deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_sys_notification_tenant_claim
    ON sys.sys_notification (tenant_id, status, next_attempt_at, created_at)
    WHERE status IN ('pending', 'processing') AND deleted_at IS NULL;

-- 7. 后台周期任务持久化调度水位账本（保障月度计费等跨日重启不漏跑）
CREATE TABLE IF NOT EXISTS sys.sys_job_schedule (
    job_key     text NOT NULL,
    period_key  text NOT NULL,
    status      text NOT NULL CHECK (status IN ('running', 'succeeded', 'failed')),
    started_at  timestamptz NOT NULL DEFAULT now(),
    finished_at timestamptz,
    summary     text,
    last_error  text,
    PRIMARY KEY (job_key, period_key)
);

COMMENT ON TABLE sys.sys_job_schedule IS '后台周期任务持久化运行水位账本（防月度计费漏算与运维可观测）';

-- 8. OIDC 身份源安全策略增强列
ALTER TABLE sys.sys_oidc_provider
    ADD COLUMN IF NOT EXISTS allowed_email_domains text[] NOT NULL DEFAULT '{}',
    ADD COLUMN IF NOT EXISTS auto_bind_email boolean NOT NULL DEFAULT false;

COMMENT ON COLUMN sys.sys_oidc_provider.allowed_email_domains IS '允许登录或绑定的企业邮箱域名白名单（空数组表示不限域名）';
COMMENT ON COLUMN sys.sys_oidc_provider.auto_bind_email IS '是否允许凭已验证邮箱自动绑定本地非超管同名邮箱账号';
