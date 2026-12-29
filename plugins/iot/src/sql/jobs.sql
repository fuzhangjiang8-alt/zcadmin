-- 非写入请求直接显示过期状态。
SELECT c.id,c.kind,c.argument,c.voice,c.created_at,c.result,f.target,
 CASE WHEN c.expires_at<=now() AND c.status IN ('review','queued') THEN 'expired'
      WHEN c.expires_at<=now() AND c.status='sent' THEN 'unknown' ELSE c.status END AS status
FROM iot.device_command c LEFT JOIN iot.firmware_release f ON f.tenant_id=c.tenant_id
 AND f.device_id=c.device_id AND f.id=c.release_id
WHERE c.tenant_id=$1 AND c.device_id=$2 AND c.deleted_at IS NULL
ORDER BY c.created_at DESC,c.id LIMIT 20
