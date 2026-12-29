-- 新建独立设备与采样表，不扫描存量表；回退先禁用插件，保留数据或停写恢复快照。
CREATE TABLE device (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    created_by uuid NOT NULL,
    deleted_at timestamptz,
    version bigint NOT NULL DEFAULT 1,
    owner_id uuid NOT NULL,
    dept_id uuid,
    code varchar(40) NOT NULL,
    name varchar(80) NOT NULL,
    metric varchar(40) NOT NULL,
    unit varchar(16) NOT NULL,
    upper_limit double precision NOT NULL CHECK (upper_limit BETWEEN -1e12 AND 1e12),
    last_value double precision,
    last_at timestamptz,
    alarm_id uuid,
    UNIQUE (tenant_id, id), UNIQUE (tenant_id, code)
);
CREATE INDEX device_list ON device (tenant_id, created_at DESC, id) WHERE deleted_at IS NULL;
CREATE INDEX device_alarms ON device (tenant_id, created_at DESC, id) WHERE deleted_at IS NULL AND alarm_id IS NOT NULL;
ALTER TABLE device ENABLE ROW LEVEL SECURITY;
ALTER TABLE device FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON device
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
COMMENT ON TABLE device IS '单指标监测设备';
COMMENT ON COLUMN device.id IS '行主键';
COMMENT ON COLUMN device.tenant_id IS '租户隔离键';
COMMENT ON COLUMN device.created_at IS '服务端记录时间';
COMMENT ON COLUMN device.created_by IS '操作用户';
COMMENT ON COLUMN device.deleted_at IS '软删除时间';
COMMENT ON COLUMN device.version IS '行版本';
COMMENT ON COLUMN device.owner_id IS '登记人';
COMMENT ON COLUMN device.dept_id IS '归属部门';
COMMENT ON COLUMN device.code IS '租户内唯一编码';
COMMENT ON COLUMN device.name IS '设备名';
COMMENT ON COLUMN device.metric IS '监测指标';
COMMENT ON COLUMN device.unit IS '单位';
COMMENT ON COLUMN device.upper_limit IS '告警上限，等于上限不告警';
COMMENT ON COLUMN device.last_value IS '最近读数';
COMMENT ON COLUMN device.last_at IS '最近录入时间';
COMMENT ON COLUMN device.alarm_id IS '活动告警的首次超限读数 ID，正常时为空';

CREATE TABLE reading (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    created_by uuid NOT NULL,
    deleted_at timestamptz,
    version bigint NOT NULL DEFAULT 1,
    device_id uuid NOT NULL,
    request_id uuid NOT NULL,
    value double precision NOT NULL CHECK (value BETWEEN -1e12 AND 1e12),
    event varchar(12) NOT NULL CHECK (event IN ('raised','high','normal','cleared')),
    ack_at timestamptz,
    ack_by uuid,
    CHECK ((ack_at IS NULL) = (ack_by IS NULL) AND (ack_at IS NULL OR event='raised')),
    FOREIGN KEY (tenant_id, device_id) REFERENCES device(tenant_id, id),
    UNIQUE (tenant_id, device_id, request_id)
);
CREATE INDEX reading_recent ON reading (tenant_id, device_id, created_at DESC, id DESC) WHERE deleted_at IS NULL;
ALTER TABLE reading ENABLE ROW LEVEL SECURITY;
ALTER TABLE reading FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON reading
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
COMMENT ON TABLE reading IS '设备读数及告警轨迹';
COMMENT ON COLUMN reading.id IS '行主键';
COMMENT ON COLUMN reading.tenant_id IS '租户隔离键';
COMMENT ON COLUMN reading.created_at IS '服务端记录时间';
COMMENT ON COLUMN reading.created_by IS '操作用户';
COMMENT ON COLUMN reading.deleted_at IS '软删除时间';
COMMENT ON COLUMN reading.version IS '行版本';
COMMENT ON COLUMN reading.device_id IS '所属设备';
COMMENT ON COLUMN reading.request_id IS '设备内幂等请求号';
COMMENT ON COLUMN reading.value IS '测量值';
COMMENT ON COLUMN reading.event IS 'raised 首次超限、high 持续超限、normal 正常、cleared 恢复';
COMMENT ON COLUMN reading.ack_at IS '首次确认时间';
COMMENT ON COLUMN reading.ack_by IS '首次确认人';
