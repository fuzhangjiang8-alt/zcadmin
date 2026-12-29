// 文档生成回归：使用仓库契约和隔离的临时 PostgreSQL，不改工作区或连接配置库。
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { registrations, trace } from './reference/routes.mjs';
import { catalog } from './reference/postgres.mjs';
import { interfaces } from './reference/api.mjs';
import { finish } from './reference/markdown.mjs';

const contract = () => JSON.parse(readFileSync('contracts/openapi.json','utf8'));

test('方法链、限流层与注释；不能静默忽略动态注册', () => {
  const routes = registrations('// .route("/ignored",get(x))\n.route("/x", get(list).post(add).layer(limit()))', '/api/demo');
  assert.deepEqual(routes, [['get /api/demo/x','list'],['post /api/demo/x','add']]);
  assert.throws(() => registrations('.route(path, get(list))', ''), /无法识别路由/);
});

test('漏注册、孤立契约、遗漏请求体均拒绝生成', () => {
  const api = contract();
  delete api.paths['/api/demo/ping'];
  assert.throws(() => trace(api), /路由与 OpenAPI 不一致/);
  const orphan = contract();
  orphan.paths['/api/ghost'] = { get: {} };
  assert.throws(() => trace(orphan), /未找到实际路由/);
  const missing = contract();
  delete missing.paths['/api/system/users/import'].post.requestBody;
  assert.throws(() => trace(missing), /缺少请求体/);
});

test('分页嵌套、权限与文件上传可检索，锚点缺失或重复即失败', () => {
  const md = interfaces(contract(), {});
  assert.match(md, /data\.data.*schema-UserVo/);
  assert.match(md, /system:user:list/);
  assert.match(md, /101 .*切换通信协议.*WebSocket/);
  assert.match(md, /multipart\/form-data/);
  assert.throws(() => finish(['[link](#absent)']), /缺失文档锚点/);
  assert.throws(() => finish(['<a id="a"></a>', '<a id="a"></a>']), /重复文档锚点/);
});

test('重放只展示最终逻辑表，保留约束和策略，不重复列出物理分区', () => {
  const tables = catalog([
    { schema: 'sys', file: '0001.sql', sql: 'CREATE TABLE sys_user(id int PRIMARY KEY, obsolete text); CREATE TABLE logs(id int) PARTITION BY RANGE(id);' },
    { schema: 'sys', file: '0002.sql', sql: 'ALTER TABLE sys_user DROP COLUMN obsolete; ALTER TABLE sys_user ADD COLUMN label text NOT NULL DEFAULT \'中文\';\n\n' +
      'ALTER TABLE sys_user ENABLE ROW LEVEL SECURITY; ALTER TABLE sys_user FORCE ROW LEVEL SECURITY; CREATE POLICY read ON sys_user FOR SELECT USING (true);' +
      'CREATE TABLE logs_1 PARTITION OF logs FOR VALUES FROM (0) TO (100);' },
  ]);
  assert.deepEqual(tables.map(t => t.name), ['logs','sys_user']);
  const user = tables[1];
  assert.deepEqual(user.columns.map(c => c.name), ['id','label']);
  assert.match(user.columns[1].expr, /中文/);
  assert.ok(user.force_rls && user.rls && user.policies.length && user.constraints.length);
});

test('迁移失败定位到文件，不回显原始 SQL', () => {
  assert.throws(() => catalog([
    { schema: 'sys', file: '0001.sql', sql: 'CREATE TABLE sys_user(id int);' },
    { schema: 'sys', file: '0002.sql', sql: 'ALTER TABLE should_not_appear ADD COLUMN label text;' },
  ]), error => error.message.includes('0002.sql') && !error.message.includes('should_not_appear'));
});

test('过期检查失败不改写现有文档和契约', () => {
  const files = ['contracts/openapi.json', 'docs/数据库表文档.md', 'docs/接口文档.md', 'docs/文档目录.md'];
  const before = files.map(f => readFileSync(f));
  const api = contract();
  api.paths['/api/demo/ping'].get.summary = '仅测试时模拟未来契约';
  const result = spawnSync(process.execPath, ['scripts/reference-docs.mjs','--check'], {
    input: JSON.stringify(api), encoding: 'utf8', windowsHide: true,
  });
  assert.equal(result.status, 1);
  assert.match(result.stderr, /缺失或过期.*接口文档/);
  for (const [i, file] of files.entries()) assert.ok(readFileSync(file).equals(before[i]));
});
