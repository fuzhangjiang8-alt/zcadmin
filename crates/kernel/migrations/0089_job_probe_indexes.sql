-- 运维探针只查询进行中导出、死信和已耗尽的 GC。部分索引不改变 RLS 或业务状态。
-- 创建期间将扫描表并短暂阻塞写入，请在低峰迁移；应用回退可保留，必要时新增迁移删除索引。
CREATE INDEX idx_export_active_probe ON sys.sys_export_task (tenant_id, (coalesce(started_at,created_at)))
    WHERE status IN ('pending','running');
CREATE INDEX idx_delivery_dead_probe ON sys.sys_audit_alert_delivery (tenant_id) WHERE status='dead';
CREATE INDEX idx_storage_gc_exhausted ON sys.sys_storage_gc (attempts) WHERE attempts>=10;
COMMENT ON INDEX sys.idx_export_active_probe IS '租户进行中导出超时探测';
COMMENT ON INDEX sys.idx_delivery_dead_probe IS '租户审计投递死信探测';
COMMENT ON INDEX sys.idx_storage_gc_exhausted IS '存储回收重试耗尽探测';
