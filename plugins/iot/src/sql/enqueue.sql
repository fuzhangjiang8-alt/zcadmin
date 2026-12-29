-- 设备只有一个活动任务。语音先申请，不直接排队。
INSERT INTO iot.device_command(id,tenant_id,device_id,created_by,request_id,kind,argument,voice,release_id,status,expires_at)
SELECT $1,$2,d.id,$4,$5,$6,$7,$8,$9,CASE WHEN $8::boolean THEN 'review' ELSE 'queued' END,
 clock_timestamp()+interval '3 minutes'
FROM iot.device d WHERE d.tenant_id=$2 AND d.id=$3 AND d.deleted_at IS NULL AND $6=ANY(d.capabilities)
 AND d.heartbeat_at>clock_timestamp()-interval '180 seconds'
 AND ($9::uuid IS NULL OR EXISTS (SELECT 1 FROM iot.firmware_release f WHERE f.tenant_id=d.tenant_id
     AND f.device_id=d.id AND f.id=$9 AND f.deleted_at IS NULL AND f.board=d.board AND f.target<>d.firmware))
ON CONFLICT DO NOTHING RETURNING id
