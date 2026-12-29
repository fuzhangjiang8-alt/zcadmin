-- 兼容旧客户端空版本，新页面必须匹配读取版本。
UPDATE sys.sys_tenant_bill SET status=$2,version=version+1,updated_at=now() WHERE id=$1 AND ($3::bigint IS NULL OR version=$3)
