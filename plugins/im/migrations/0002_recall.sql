-- 保留密文和去重键，撤回只改变参与者可见性。回滚应用时不能恢复展示旧正文。
ALTER TABLE direct_message ADD COLUMN recalled_at timestamptz;
COMMENT ON COLUMN direct_message.recalled_at IS '发送者首次撤回时间；非空时不再展示正文或计入未读';
