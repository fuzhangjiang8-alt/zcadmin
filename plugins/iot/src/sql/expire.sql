-- 设备行锁内清理已超时的活动项，未领取与已领取分开处理。
UPDATE iot.device_command SET status=CASE WHEN status='sent' THEN 'unknown' ELSE 'expired' END,
    finished_at=clock_timestamp(),version=version+1
WHERE tenant_id=$1 AND device_id=$2 AND deleted_at IS NULL
  AND status IN ('review','queued','sent') AND expires_at<=clock_timestamp()
