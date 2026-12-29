-- 在设备锁内再次核对能力、板型与目标版本。普通指令不关联无关固件版本。
WITH sent AS (
 UPDATE iot.device_command c SET status='sent', sent_at=clock_timestamp(),version=c.version+1,
  expires_at=clock_timestamp()+CASE WHEN c.kind='ota' THEN interval '30 minutes' ELSE interval '3 minutes' END
 FROM iot.device d
 WHERE c.tenant_id=$1 AND c.device_id=$2 AND c.status='queued' AND c.deleted_at IS NULL
  AND c.expires_at>clock_timestamp() AND d.id=c.device_id AND d.tenant_id=c.tenant_id AND d.deleted_at IS NULL
  AND c.kind=ANY(d.capabilities) AND (c.release_id IS NULL OR EXISTS (
   SELECT 1 FROM iot.firmware_release f WHERE f.tenant_id=d.tenant_id AND f.device_id=d.id
    AND f.id=c.release_id AND f.deleted_at IS NULL AND f.board=d.board AND f.target<>d.firmware))
 RETURNING c.id,c.kind,c.argument,c.release_id
)
SELECT s.id,s.kind,s.argument,f.target,f.digest FROM sent s
LEFT JOIN iot.firmware_release f ON f.id=s.release_id AND f.tenant_id=$1 AND f.device_id=$2 AND f.deleted_at IS NULL
