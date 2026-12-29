-- 设备身份仍取已验证应用凭据和设备归属。心跳与读数分离，历史设备保持未知。
ALTER TABLE device ADD COLUMN heartbeat_at timestamptz,
    ADD COLUMN battery int CHECK (battery BETWEEN 0 AND 100),
    ADD COLUMN rssi int CHECK (rssi BETWEEN -127 AND 0),
    ADD COLUMN board varchar(64),
    ADD COLUMN firmware varchar(64),
    ADD COLUMN capabilities text[] NOT NULL DEFAULT '{}';
COMMENT ON COLUMN device.heartbeat_at IS '最近一次授权设备同步的服务器时间';
COMMENT ON COLUMN device.battery IS '设备电量百分比，未提供为空';
COMMENT ON COLUMN device.rssi IS 'Wi-Fi 信号强度 dBm';
COMMENT ON COLUMN device.board IS '设备板型 SKU';
COMMENT ON COLUMN device.firmware IS '设备报告的当前固件版本';
COMMENT ON COLUMN device.capabilities IS '当前固件支持的动作白名单';

CREATE TABLE firmware_release (
 id uuid PRIMARY KEY, tenant_id uuid NOT NULL, device_id uuid NOT NULL,
 created_at timestamptz NOT NULL DEFAULT now(), created_by uuid NOT NULL,
 deleted_at timestamptz, version bigint NOT NULL DEFAULT 1,
 board varchar(64) NOT NULL, target varchar(64) NOT NULL,
 digest text NOT NULL CHECK (digest ~ '^[0-9a-f]{64}$'),
 FOREIGN KEY (tenant_id,device_id) REFERENCES device(tenant_id,id),
 UNIQUE(tenant_id,device_id,board,target), UNIQUE(tenant_id,device_id,id)
);
CREATE INDEX firmware_recent ON firmware_release(tenant_id,device_id,created_at DESC);
ALTER TABLE firmware_release ENABLE ROW LEVEL SECURITY;
ALTER TABLE firmware_release FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON firmware_release
 USING (tenant_id=NULLIF(current_setting('app.tenant_id',true),'')::uuid)
 WITH CHECK (tenant_id=NULLIF(current_setting('app.tenant_id',true),'')::uuid);
COMMENT ON TABLE firmware_release IS '按设备和板型登记的只读固件制品清单，不存外部地址';
COMMENT ON COLUMN firmware_release.id IS '制品编号';
COMMENT ON COLUMN firmware_release.tenant_id IS '所属租户';
COMMENT ON COLUMN firmware_release.device_id IS '授权升级设备';
COMMENT ON COLUMN firmware_release.created_at IS '登记时间';
COMMENT ON COLUMN firmware_release.created_by IS '登记人';
COMMENT ON COLUMN firmware_release.deleted_at IS '软删除时间';
COMMENT ON COLUMN firmware_release.version IS '行版本';
COMMENT ON COLUMN firmware_release.board IS '适配板型';
COMMENT ON COLUMN firmware_release.target IS '目标固件版本';
COMMENT ON COLUMN firmware_release.digest IS '已签名制品的 SHA-256 小写十六进制摘要';

CREATE TABLE device_command (
 id uuid PRIMARY KEY, tenant_id uuid NOT NULL, device_id uuid NOT NULL,
 created_at timestamptz NOT NULL DEFAULT now(), created_by uuid NOT NULL,
 deleted_at timestamptz, version bigint NOT NULL DEFAULT 1,
 request_id uuid NOT NULL, kind varchar(24) NOT NULL, argument varchar(64) NOT NULL,
 voice boolean NOT NULL, decided_by uuid, release_id uuid,
 status text NOT NULL CHECK (status IN ('review','queued','sent','succeeded','failed','cancelled','expired','unknown')),
 expires_at timestamptz NOT NULL, sent_at timestamptz, finished_at timestamptz,
 result varchar(64),
 FOREIGN KEY (tenant_id,device_id) REFERENCES device(tenant_id,id),
 FOREIGN KEY (tenant_id,device_id,release_id) REFERENCES firmware_release(tenant_id,device_id,id),
 UNIQUE(tenant_id,device_id,request_id),
 CHECK ((kind='ota')=(release_id IS NOT NULL))
);
CREATE UNIQUE INDEX one_active_command ON device_command(tenant_id,device_id)
 WHERE status IN ('review','queued','sent') AND deleted_at IS NULL;
CREATE INDEX command_recent ON device_command(tenant_id,device_id,created_at DESC,id);
ALTER TABLE device_command ENABLE ROW LEVEL SECURITY;
ALTER TABLE device_command FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON device_command
 USING (tenant_id=NULLIF(current_setting('app.tenant_id',true),'')::uuid)
 WITH CHECK (tenant_id=NULLIF(current_setting('app.tenant_id',true),'')::uuid);
COMMENT ON TABLE device_command IS '单设备串行指令，已领取不自动重发';
COMMENT ON COLUMN device_command.id IS '指令编号';
COMMENT ON COLUMN device_command.tenant_id IS '所属租户';
COMMENT ON COLUMN device_command.device_id IS '目标设备';
COMMENT ON COLUMN device_command.created_at IS '申请时间';
COMMENT ON COLUMN device_command.created_by IS '发起人或设备账号';
COMMENT ON COLUMN device_command.deleted_at IS '软删除时间';
COMMENT ON COLUMN device_command.version IS '行版本';
COMMENT ON COLUMN device_command.request_id IS '每设备幂等请求号';
COMMENT ON COLUMN device_command.kind IS '允许的动作类型';
COMMENT ON COLUMN device_command.argument IS '绝对设定值、预置资源键或版本编号';
COMMENT ON COLUMN device_command.voice IS '是否来自设备语音申请';
COMMENT ON COLUMN device_command.decided_by IS '审核或取消人';
COMMENT ON COLUMN device_command.release_id IS '固件清单编号';
COMMENT ON COLUMN device_command.status IS '待审核、排队、已下发、成功、失败、取消、过期或结果未知';
COMMENT ON COLUMN device_command.expires_at IS '当前指令领取或回执截止时间';
COMMENT ON COLUMN device_command.sent_at IS '下发时间';
COMMENT ON COLUMN device_command.finished_at IS '结束时间';
COMMENT ON COLUMN device_command.result IS '设备返回的受限结果或传感器数值';
