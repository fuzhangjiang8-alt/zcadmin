-- =============================================================================
-- 0020_customer_contact_secret_enc.sql —— 客户/联系人手机号邮箱静态加密（S11）
--
-- 新增 enc 列（AES-256-GCM 信封加密，见内核 ADR-0010）与 blind 索引列。
-- 历史明文保留在 phone/email 列，读路径兼容；回填接口
-- POST /api/crm/sensitive/backfill 把明文就地加密并清空明文列。
-- =============================================================================

ALTER TABLE crm.customer
    ADD COLUMN IF NOT EXISTS phone_enc text,
    ADD COLUMN IF NOT EXISTS email_enc text,
    ADD COLUMN IF NOT EXISTS phone_blind text,
    ADD COLUMN IF NOT EXISTS email_blind text;

ALTER TABLE crm.contact
    ADD COLUMN IF NOT EXISTS phone_enc text,
    ADD COLUMN IF NOT EXISTS email_enc text,
    ADD COLUMN IF NOT EXISTS phone_blind text,
    ADD COLUMN IF NOT EXISTS email_blind text;

CREATE INDEX IF NOT EXISTS idx_customer_phone_blind
    ON crm.customer (tenant_id, phone_blind)
    WHERE phone_blind IS NOT NULL AND deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_customer_email_blind
    ON crm.customer (tenant_id, email_blind)
    WHERE email_blind IS NOT NULL AND deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_contact_phone_blind
    ON crm.contact (tenant_id, phone_blind)
    WHERE phone_blind IS NOT NULL AND deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_contact_email_blind
    ON crm.contact (tenant_id, email_blind)
    WHERE email_blind IS NOT NULL AND deleted_at IS NULL;

COMMENT ON COLUMN crm.customer.phone_enc IS '联系电话密文（AES-256-GCM，ADR-0010）';
COMMENT ON COLUMN crm.customer.email_enc IS '邮箱密文（AES-256-GCM，ADR-0010）';
COMMENT ON COLUMN crm.customer.phone_blind IS '联系电话盲索引（HMAC，用于精确查询）';
COMMENT ON COLUMN crm.customer.email_blind IS '邮箱盲索引（HMAC，用于精确查询）';
COMMENT ON COLUMN crm.contact.phone_enc IS '联系电话密文（AES-256-GCM，ADR-0010）';
COMMENT ON COLUMN crm.contact.email_enc IS '邮箱密文（AES-256-GCM，ADR-0010）';
COMMENT ON COLUMN crm.contact.phone_blind IS '联系电话盲索引（HMAC，用于精确查询）';
COMMENT ON COLUMN crm.contact.email_blind IS '邮箱盲索引（HMAC，用于精确查询）';
