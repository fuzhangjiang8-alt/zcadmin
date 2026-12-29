-- 告警列表及按设备回查首次恢复；保留原始读数，不回填事件。
CREATE INDEX reading_raised ON reading (tenant_id, created_at DESC, id DESC)
    WHERE deleted_at IS NULL AND event='raised';
CREATE INDEX reading_recovery ON reading (tenant_id, device_id, created_at, id)
    WHERE deleted_at IS NULL AND event='cleared';
