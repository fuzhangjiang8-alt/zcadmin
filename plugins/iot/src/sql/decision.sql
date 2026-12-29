-- 审核时再次确认设备在线且支持该操作。取消不要求在线。
UPDATE iot.device_command c SET status=CASE WHEN $5 THEN 'queued' ELSE 'cancelled' END,
 decided_by=$4,version=c.version+1,finished_at=CASE WHEN $5 THEN NULL ELSE clock_timestamp() END,
 expires_at=clock_timestamp()+interval '3 minutes'
FROM iot.device d
WHERE c.tenant_id=$1 AND c.device_id=$2 AND c.id=$3 AND c.deleted_at IS NULL
 AND c.expires_at>clock_timestamp() AND d.id=c.device_id AND d.tenant_id=c.tenant_id AND d.deleted_at IS NULL
 AND (($5 AND c.status='review' AND c.voice AND c.kind=ANY(d.capabilities)
            AND d.heartbeat_at>clock_timestamp()-interval '180 seconds')
      OR (NOT $5 AND c.status IN ('review','queued')))
