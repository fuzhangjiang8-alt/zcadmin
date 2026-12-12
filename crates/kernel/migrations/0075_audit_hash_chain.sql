-- =============================================================================
-- 0075_audit_hash_chain.sql —— 审计日志哈希链（防篡改检测）
--
-- 每条审计记录保存 prev_hash（上一条 entry_hash）与 entry_hash（本条内容摘要），
-- 按租户成链：任一历史行被改写/删除/插入，校验时都会在断点处暴露。
-- 写入在应用层 `audit_chain::prepare_insert` 中以租户级 advisory lock 串行计算；
-- 历史行由 `audit_chain::backfill_all` 在维护事务内补齐（见下）。
--
-- 与 0074 的关系：0074 禁止一切 UPDATE。本迁移放宽为「仅维护模式且仅修改
-- prev_hash/entry_hash/chain_seq 三列」时放行，其余列任何变化仍拒绝。
-- =============================================================================

ALTER TABLE sys.sys_audit_log
    ADD COLUMN IF NOT EXISTS prev_hash text,
    ADD COLUMN IF NOT EXISTS entry_hash text,
    ADD COLUMN IF NOT EXISTS chain_seq bigint;

CREATE INDEX IF NOT EXISTS idx_sys_audit_chain
    ON sys.sys_audit_log (tenant_id, chain_seq, created_at);

COMMENT ON COLUMN sys.sys_audit_log.prev_hash IS '哈希链：上一条记录的 entry_hash（首条为创世哈希）';
COMMENT ON COLUMN sys.sys_audit_log.entry_hash IS '哈希链：本条记录的 SHA-256 摘要（历史行补齐前为空）';
COMMENT ON COLUMN sys.sys_audit_log.chain_seq IS '哈希链：租户内递增序号（历史行补齐前为空）';

CREATE OR REPLACE FUNCTION sys.audit_log_guard() RETURNS trigger
LANGUAGE plpgsql
SET search_path = sys, pg_temp
AS $$
BEGIN
    IF TG_OP = 'UPDATE' THEN
        -- 仅哈希链回填/修复的受控更新放行：维护模式已开，且只有链三列发生变化。
        IF COALESCE(current_setting('app.audit_maintenance', true), '') = 'on'
           AND NEW.id = OLD.id
           AND NEW.tenant_id = OLD.tenant_id
           AND NEW.user_id IS NOT DISTINCT FROM OLD.user_id
           AND NEW.action = OLD.action
           AND NEW.resource_type = OLD.resource_type
           AND NEW.resource_id IS NOT DISTINCT FROM OLD.resource_id
           AND NEW.result = OLD.result
           AND NEW.ip IS NOT DISTINCT FROM OLD.ip
           AND NEW.user_agent IS NOT DISTINCT FROM OLD.user_agent
           AND NEW.trace_id IS NOT DISTINCT FROM OLD.trace_id
           AND NEW.detail IS NOT DISTINCT FROM OLD.detail
           AND NEW.created_at = OLD.created_at
        THEN
            RETURN NEW;
        END IF;
        RAISE EXCEPTION '审计日志不可修改（sys_audit_log 只追加）'
            USING ERRCODE = '42501';
    END IF;
    -- DELETE / TRUNCATE：仅维护路径可放行
    IF COALESCE(current_setting('app.audit_maintenance', true), '') <> 'on' THEN
        RAISE EXCEPTION '审计日志不可删除（仅保留期清理/租户清理可操作）'
            USING ERRCODE = '42501';
    END IF;
    IF TG_OP = 'DELETE' THEN
        RETURN OLD;
    END IF;
    RETURN NULL;
END;
$$;
