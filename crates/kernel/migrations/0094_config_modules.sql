-- =============================================================================
-- 0094_config_modules.sql —— 参数配置模块化
--
-- 背景：参数配置此前只有 key/value/name/remark/is_public，页面是一张平铺表，
-- 分不清哪条属于哪个模块，也无法按类型校验和渲染表单。
--
-- 变更：
--   - module     配置所属模块（site / crm / workflow / iot / im / file / notify / export / system）
--   - value_type 值类型（string / number / boolean / json），保存前按类型校验
--   - is_system  是否内置参数：由内核配置目录（config_catalog）同步维护，不允许删除
--   - sort       模块内排序，越小越靠前
--
-- 兼容：存量行按 key 前缀回填 module；值不变；内置标记由启动时的目录同步补上。
-- =============================================================================

ALTER TABLE sys_config
    ADD COLUMN IF NOT EXISTS module     varchar(32) NOT NULL DEFAULT 'system',
    ADD COLUMN IF NOT EXISTS value_type varchar(16) NOT NULL DEFAULT 'string',
    ADD COLUMN IF NOT EXISTS is_system  boolean     NOT NULL DEFAULT false,
    ADD COLUMN IF NOT EXISTS sort       integer     NOT NULL DEFAULT 100;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint WHERE conname = 'ck_sys_config_value_type'
    ) THEN
        ALTER TABLE sys_config
            ADD CONSTRAINT ck_sys_config_value_type
            CHECK (value_type IN ('string', 'number', 'boolean', 'json'));
    END IF;
END $$;

UPDATE sys_config
SET module = CASE
    WHEN key LIKE 'site.%' OR key LIKE 'support.%' THEN 'site'
    WHEN key LIKE 'crm.%' THEN 'crm'
    WHEN key LIKE 'workflow.%' THEN 'workflow'
    WHEN key LIKE 'iot.%' THEN 'iot'
    WHEN key LIKE 'im.%' THEN 'im'
    WHEN key LIKE 'file.%' THEN 'file'
    WHEN key LIKE 'notify.%' THEN 'notify'
    WHEN key LIKE 'export.%' THEN 'export'
    ELSE 'system'
END
WHERE module = 'system';

CREATE INDEX IF NOT EXISTS idx_sys_config_module
    ON sys_config (tenant_id, module, sort);

COMMENT ON TABLE sys_config IS '参数配置：键值对形式的系统参数，按模块分组维护';
COMMENT ON COLUMN sys_config.module IS '所属模块：site/crm/workflow/iot/im/file/notify/export/system';
COMMENT ON COLUMN sys_config.value_type IS '值类型：string/number/boolean/json，保存前按类型校验';
COMMENT ON COLUMN sys_config.is_system IS '是否内置参数：内置项由内核配置目录同步，不允许删除';
COMMENT ON COLUMN sys_config.sort IS '模块内排序号，越小越靠前';
