// 临时单用户 PostgreSQL 重放正式任务 SQL。仅用合成设备、固件和指令，不连接配置库。
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { migrations, measurements } from './reference/postgres.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const files = migrations(root).filter(x => x.schema === 'sys' || x.schema === 'iot');
const queries = {
  enqueue: 'uuid,uuid,uuid,uuid,uuid,text,text,boolean,uuid', decision: 'uuid,uuid,uuid,uuid,boolean',
  claim: 'uuid,uuid', finish: 'uuid,uuid,uuid,text,text', expire: 'uuid,uuid', jobs: 'uuid,uuid',
};
const prepare = Object.entries(queries).map(([name, args]) =>
  'PREPARE q_' + name + '(' + args + ') AS\n' + readFileSync(root + 'plugins/iot/src/sql/' + name + '.sql', 'utf8') + ';'
).join('\n');
const id = n => "'00000000-0000-4000-8000-" + String(n).padStart(12,'0') + "'";
const [t,d,u,job,release,ota,other] = [1,2,3,4,5,6,7].map(id);
const assertSql = condition => "DO $$ BEGIN IF NOT (" + condition + ") THEN RAISE EXCEPTION 'iot regression'; END IF; END $$;";
const command = (n, kind, value, voice, file='NULL') =>
  'EXECUTE q_enqueue('+[n,t,d,u,'gen_random_uuid()',"'"+kind+"'","'"+value+"'",voice,file].join(',')+');';
// 单用户临时库内切换实际执行角色，强制检查表所有者与普通角色的行级隔离。
const roles = `
CREATE ROLE test_owner NOSUPERUSER NOBYPASSRLS;
CREATE ROLE test_member NOSUPERUSER NOBYPASSRLS;
GRANT USAGE ON SCHEMA iot TO test_owner,test_member;
ALTER TABLE iot.firmware_release OWNER TO test_owner;
ALTER TABLE iot.device_command OWNER TO test_owner;
GRANT SELECT,UPDATE ON iot.firmware_release,iot.device_command TO test_member;
`+['test_owner','test_member'].map(role=>`
SET LOCAL ROLE ${role};
${assertSql("row_security_active('iot.firmware_release') AND row_security_active('iot.device_command')")}
SELECT set_config('app.tenant_id',${t},true);
${assertSql("(SELECT count(*) FROM iot.firmware_release)=1 AND (SELECT count(*) FROM iot.device_command)=3")}
SELECT set_config('app.tenant_id',${other},true);
${assertSql("NOT EXISTS(SELECT 1 FROM iot.firmware_release) AND NOT EXISTS(SELECT 1 FROM iot.device_command)")}
DO $$ BEGIN
 UPDATE iot.firmware_release SET target='wrong';
 IF FOUND THEN RAISE EXCEPTION 'isolation failed'; END IF;
 UPDATE iot.device_command SET status='failed';
 IF FOUND THEN RAISE EXCEPTION 'isolation failed'; END IF; END $$;
RESET ROLE;
`).join('\n');
const sample = `
${prepare}
INSERT INTO iot.device(id,tenant_id,created_by,owner_id,code,name,metric,unit,upper_limit,board,firmware,capabilities)
VALUES(${d},${t},${u},${u},'BOARD','fixture','free_sram','B',1048576,'s3','1.0',ARRAY['volume','ota']);
${command(job,'volume','30',true)}
${assertSql('NOT EXISTS(SELECT 1 FROM iot.device_command)')}
UPDATE iot.device SET heartbeat_at=now();
${command(job,'volume','30',true)}
${command(other,'volume','31',false)}
EXECUTE q_claim(${t},${d});
${assertSql("(SELECT count(*) FROM iot.device_command)=1 AND EXISTS(SELECT 1 FROM iot.device_command WHERE status='review')")}
EXECUTE q_decision(${t},${d},${job},${u},true);
EXECUTE q_claim(${other},${d});
${assertSql("EXISTS(SELECT 1 FROM iot.device_command WHERE status='queued')")}
EXECUTE q_claim(${t},${d});
EXECUTE q_claim(${t},${d});
EXECUTE q_decision(${t},${d},${job},${u},false);
${assertSql("EXISTS(SELECT 1 FROM iot.device_command WHERE status='sent' AND version=3)")}
UPDATE iot.device_command SET expires_at=now()-interval '1 second';
CREATE TEMP TABLE past AS EXECUTE q_jobs(${t},${d});
EXECUTE q_expire(${t},${d});
${assertSql("EXISTS(SELECT 1 FROM past WHERE status='unknown')")}
EXECUTE q_finish(${t},${d},${job},'succeeded','ok');
EXECUTE q_finish(${t},${d},${job},'succeeded','ok');
EXECUTE q_finish(${t},${d},${job},'failed','oops');
${assertSql("EXISTS(SELECT 1 FROM iot.device_command WHERE status='succeeded' AND version=5 AND result='ok')")}
INSERT INTO iot.firmware_release(id,tenant_id,device_id,created_by,board,target,digest)
VALUES(${release},${t},${d},${u},'s3','2.0',repeat('a',64));
${command(ota,'ota',release.slice(1,-1),false,release)}
EXECUTE q_claim(${t},${d});
EXECUTE q_finish(${t},${d},${ota},'succeeded','ok');
${assertSql("EXISTS(SELECT 1 FROM iot.device_command WHERE kind='ota' AND status='sent')")}
UPDATE iot.device SET firmware='2.0';
EXECUTE q_finish(${t},${d},${ota},'succeeded','ok');
${assertSql("(SELECT count(*) FROM iot.device_command WHERE status='succeeded')=2")}
${command(other,'volume','32',false)}
EXECUTE q_decision(${t},${d},${other},${u},false);
EXECUTE q_claim(${t},${d});
${assertSql("EXISTS(SELECT 1 FROM iot.device_command WHERE status='cancelled')")}
${roles}
SELECT 'ZC_PERF:control:1:0:0:0';`;
const result = measurements([...files, { schema: 'iot', file: 'control-regression', sql: sample }]);
assert.equal(result[0]?.rows, 1);
console.log('IoT 离线拦截、语音审批、单次领取、超时、回执、升级版本、取消及新表角色隔离通过');
