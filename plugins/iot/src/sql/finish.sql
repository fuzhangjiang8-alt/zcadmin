-- 完全一致的回执重放不改终态。晚到的真实回执可以澄清 unknown。
WITH done AS (
 UPDATE iot.device_command c SET status=$4,result=$5,version=c.version+1,finished_at=clock_timestamp()
 WHERE c.tenant_id=$1 AND c.device_id=$2 AND c.id=$3 AND c.deleted_at IS NULL
 AND c.status IN ('sent','unknown') AND (c.kind<>'ota' OR $4='failed' OR EXISTS (
   SELECT 1 FROM iot.firmware_release f JOIN iot.device d ON f.tenant_id=d.tenant_id AND f.device_id=d.id
   WHERE f.tenant_id=$1 AND f.device_id=$2 AND f.id=c.release_id AND f.target=d.firmware AND f.board=d.board))
 RETURNING id)
SELECT EXISTS(SELECT 1 FROM done) OR EXISTS(SELECT 1 FROM iot.device_command WHERE tenant_id=$1 AND device_id=$2
 AND id=$3 AND deleted_at IS NULL AND status=$4 AND result IS NOT DISTINCT FROM $5)
