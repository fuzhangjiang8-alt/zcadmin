-- =============================================================================
-- ops/runtime-role-grants.sql —— 运行期最小权限授权（ADR-0012）
--
-- 前提：迁移已由 `--migrate-only`（DDL 角色）执行完毕。本脚本把运行角色收紧为
-- 仅 USAGE + DML，并回收审计表删除权（哈希链只追加）。在每个 schema 上执行，
-- 或直接整文件执行（语句均为幂等 GRANT/REVOKE）。
-- 黑名单式回收无法涵盖未来新表，故应改为默认拒绝 + 按下发清单授权：
--   先 REVOKE 全部，再对受管 schema 统一 GRANT，如下。
-- =============================================================================

REVOKE ALL ON DATABASE zcadmin FROM zcadmin_app;

GRANT CONNECT ON DATABASE zcadmin TO zcadmin_app;

DO $$
DECLARE
    s text;
BEGIN
    FOREACH s IN ARRAY ARRAY['sys', 'crm', 'workflow', 'iot', 'im'] LOOP
        -- 可选插件未部署时不存在对应 schema。
        CONTINUE WHEN to_regnamespace(s) IS NULL;
        EXECUTE format('GRANT USAGE ON SCHEMA %I TO zcadmin_app', s);
        EXECUTE format('GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA %I TO zcadmin_app', s);
        EXECUTE format('GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA %I TO zcadmin_app', s);
    END LOOP;
END $$;

-- 审计表：只追加，回收 DELETE/TRUNCATE（退租物理清理走迁移角色）
REVOKE DELETE, TRUNCATE ON sys.sys_audit_log FROM zcadmin_app;
