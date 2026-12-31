-- =============================================================================
-- 0023_activity_system_events.sql —— 商机阶段变更写入客户跟进时间线
--
-- 设计：
--   - 客户详情时间线除人工跟进外，还需要展示业务事件（方案验收：按时间倒序
--     查看业务事件和跟进记录）；
--   - 复用 0016 的触发器思路，在 opportunity.stage 变化时追加一条
--     activity_type = 'system' 的只读事件，写入者与被更新商机保持一致；
--   - 只在 UPDATE 且 stage 实际变化时写入，创建商机不产生噪声事件；
--   - 不设置 idempotency_key（NULL 不参与唯一索引），也不设置下一次联系。
-- =============================================================================

CREATE OR REPLACE FUNCTION record_opportunity_activity() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO crm.activity
        (id, tenant_id, customer_id, activity_type, subject, content, occurred_at,
         next_action_at, next_action_status, owner_id, dept_id, created_by)
    VALUES
        (gen_random_uuid(), NEW.tenant_id, NEW.customer_id, 'system',
         left('商机「' || NEW.name || '」阶段变更', 128),
         '阶段：' || COALESCE(OLD.stage, '-') || ' → ' || NEW.stage,
         now(), NULL, 'none', NEW.owner_id, NEW.dept_id,
         COALESCE(NEW.updated_by, NEW.owner_id));
    RETURN NULL;
END;
$$;

DROP TRIGGER IF EXISTS trg_record_opportunity_activity ON opportunity;
CREATE TRIGGER trg_record_opportunity_activity
    AFTER UPDATE OF stage ON opportunity
    FOR EACH ROW
    WHEN (NEW.stage IS DISTINCT FROM OLD.stage)
    EXECUTE FUNCTION record_opportunity_activity();
