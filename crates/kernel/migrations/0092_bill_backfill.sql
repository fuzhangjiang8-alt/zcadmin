-- 平台全局任务，跨租户生成，沿用 sys_job_schedule 的全局调度边界，不保存租户行数据。
-- 新空表无存量扫描，回退前停消费者，保留任务及月度进度。
CREATE TABLE sys.sys_bill_backfill (
    id uuid PRIMARY KEY,
    created_by uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    start_month date NOT NULL,
    end_month date NOT NULL,
    next_month date NOT NULL,
    status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','running','failed','succeeded','cancelled')),
    attempts integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    generated bigint NOT NULL DEFAULT 0 CHECK (generated >= 0),
    updated_at timestamptz NOT NULL DEFAULT now(),
    version bigint NOT NULL DEFAULT 1,
    CHECK (start_month<=end_month AND next_month>=start_month AND next_month<=end_month+interval '1 month')
);
COMMENT ON TABLE sys.sys_bill_backfill IS '平台全局账单回填，单次处理一个自然月';
COMMENT ON COLUMN sys.sys_bill_backfill.id IS '平台任务编号';
COMMENT ON COLUMN sys.sys_bill_backfill.created_by IS '发起平台用户';
COMMENT ON COLUMN sys.sys_bill_backfill.created_at IS '提交时间';
COMMENT ON COLUMN sys.sys_bill_backfill.start_month IS '起始账期（含）';
COMMENT ON COLUMN sys.sys_bill_backfill.end_month IS '结束账期（含）';
COMMENT ON COLUMN sys.sys_bill_backfill.next_month IS '下一待处理账期，超过末月表示完成';
COMMENT ON COLUMN sys.sys_bill_backfill.status IS '排队、运行、失败、完成或取消';
COMMENT ON COLUMN sys.sys_bill_backfill.attempts IS '当前账期连续执行次数';
COMMENT ON COLUMN sys.sys_bill_backfill.generated IS '已完成月份累计写入草稿数量';
COMMENT ON COLUMN sys.sys_bill_backfill.updated_at IS '最近一次状态变化时间';
COMMENT ON COLUMN sys.sys_bill_backfill.version IS '领取代次，拒绝旧执行者回写';
CREATE UNIQUE INDEX uq_bill_backfill_active ON sys.sys_bill_backfill ((1)) WHERE status IN ('pending','running');
CREATE INDEX idx_bill_backfill_recent ON sys.sys_bill_backfill(created_at DESC,id);
