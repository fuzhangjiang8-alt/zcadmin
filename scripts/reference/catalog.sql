-- 只读系统目录，不读取业务表。跳过月分区实例和工具自身版本表，保留父表分区规则。
WITH relations AS (
  SELECT c.oid, n.nspname AS namespace, c.relname AS name,
         obj_description(c.oid, 'pg_class') AS description,
         c.relrowsecurity AS rls, c.relforcerowsecurity AS force_rls,
         pg_get_partkeydef(c.oid) AS partition_key
  FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
  WHERE c.relkind IN ('r','p') AND NOT c.relispartition
    AND n.nspname NOT IN ('pg_catalog', 'information_schema')
    AND n.nspname NOT LIKE 'pg_%' AND c.relname <> '_sqlx_migrations'
), tables AS (
  SELECT r.namespace, r.name, r.description, r.rls, r.force_rls, r.partition_key,
    (SELECT json_agg(json_build_object(
        'name', a.attname, 'type', format_type(a.atttypid, a.atttypmod), 'required', a.attnotnull,
        'description', col_description(r.oid,a.attnum), 'expr', pg_get_expr(d.adbin,d.adrelid),
        'identity', a.attidentity, 'generated', a.attgenerated) ORDER BY a.attnum)
      FROM pg_attribute a LEFT JOIN pg_attrdef d ON d.adrelid=a.attrelid AND d.adnum=a.attnum
      WHERE a.attrelid=r.oid AND a.attnum>0 AND NOT a.attisdropped) AS columns,
    ARRAY(SELECT conname || ': ' || pg_get_constraintdef(oid) FROM pg_constraint
          WHERE conrelid=r.oid AND contype <> 'n' ORDER BY conname) AS constraints,
    ARRAY(SELECT pg_get_indexdef(i.indexrelid) FROM pg_index i JOIN pg_class x ON i.indexrelid=x.oid
          WHERE i.indrelid=r.oid ORDER BY x.relname) AS indexes,
    ARRAY(SELECT pg_get_triggerdef(oid) FROM pg_trigger WHERE tgrelid=r.oid AND NOT tgisinternal ORDER BY tgname) AS triggers,
    ARRAY(SELECT policyname || ': ' || permissive || ' ' || cmd || ' TO ' || array_to_string(roles, ', ')
           || COALESCE(' USING ' || qual, '') || COALESCE(' WITH CHECK ' || with_check, '')
          FROM pg_policies WHERE schemaname=r.namespace AND tablename=r.name ORDER BY policyname) AS policies
  FROM relations r
)
SELECT 'ZC_TABLE:' || encode(convert_to(row_to_json(t)::text, 'UTF8'), 'hex')
FROM tables t ORDER BY namespace, name;
