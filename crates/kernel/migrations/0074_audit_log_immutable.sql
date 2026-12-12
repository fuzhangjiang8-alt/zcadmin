-- =============================================================================
-- 0074_audit_log_immutable.sql —— 审计日志防篡改（只追加）
--
-- 背景：等保三级要求审计记录不得被篡改或随意删除。此前应用连接对 sys_audit_log
-- 拥有完整 DML 权限，任何一处 SQL 注入或业务 bug 都能改写/抹掉审计痕迹。
--
-- 为什么用触发器而不是 REVOKE：
--   生产应用角色（zcadmin_app）是库 owner，owner 天然拥有表权限，REVOKE 对 owner 无效；
--   触发器对 owner 同样生效，才是真正的「只追加」约束。
--
-- 规则：
--   1) UPDATE 一律禁止（审计记录写入后内容不可变）；
--   2) DELETE / TRUNCATE 默认禁止，仅当当前事务显式声明
--      `set_config('app.audit_maintenance', 'on', true)` 才放行 ——
--      只有两处合法路径会声明：保留期清理（audit_maintenance）、租户物理清理（tenant_purge）。
--   3) DROP PARTITION 不触发行级触发器，保留期按月分区清理不受影响。
--
-- 回滚：DROP TRIGGER trg_audit_log_immutable_row/stmt ON sys.sys_audit_log;
--       DROP FUNCTION sys.audit_log_guard();
-- =============================================================================

CREATE OR REPLACE FUNCTION sys.audit_log_guard() RETURNS trigger
LANGUAGE plpgsql
SET search_path = sys, pg_temp
AS $$
BEGIN
    IF TG_OP = 'UPDATE' THEN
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

-- 行级触发器建在分区父表上，PostgreSQL 会自动应用到所有现有与未来分区。
DROP TRIGGER IF EXISTS trg_audit_log_immutable_row ON sys.sys_audit_log;
CREATE TRIGGER trg_audit_log_immutable_row
    BEFORE UPDATE OR DELETE ON sys.sys_audit_log
    FOR EACH ROW EXECUTE FUNCTION sys.audit_log_guard();

-- TRUNCATE 只能是语句级触发器。
DROP TRIGGER IF EXISTS trg_audit_log_immutable_stmt ON sys.sys_audit_log;
CREATE TRIGGER trg_audit_log_immutable_stmt
    BEFORE TRUNCATE ON sys.sys_audit_log
    FOR EACH STATEMENT EXECUTE FUNCTION sys.audit_log_guard();
