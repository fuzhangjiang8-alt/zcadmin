// 仅运行受信任的仓库迁移。在新建临时目录启动无网络的 PostgreSQL 单用户后端，绝不连接配置库。
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';

// Windows 安装程序可能未设置 PATH；优先显式指定和 pg_config，再查询安装目录。
function binaries() {
  if (process.env.PG_BIN) return process.env.PG_BIN;
  const pg = spawnSync('pg_config', ['--bindir'], { encoding: 'utf8', windowsHide: true });
  const dir = pg.stdout?.trim();
  const win = process.platform === 'win32';
  if (dir && existsSync(join(dir, win ? 'postgres.exe' : 'postgres'))) return dir;
  if (win) {
    const reg = spawnSync('reg', ['query', 'HKLM\\SOFTWARE\\PostgreSQL\\Installations', '/s', '/v', 'Base Directory'],
      { encoding: 'utf8', windowsHide: true });
    const matches = [...(reg.stdout ?? '').matchAll(/REG_SZ\s+([^\r\n]+)/g)];
    if (matches.length === 1) return join(matches[0][1].trim(), 'bin');
  }
  return '';
}

/** 枚举内核与插件中按版本排序的正向迁移，拒绝重复版本和无法辨识的 SQL 文件。 */
export function migrations(root) {
  const dirs = [['sys','crates/kernel/migrations']];
  for (const id of readdirSync(join(root,'plugins')).sort()) {
    const folder = 'plugins/' + id + '/migrations';
    if (!existsSync(join(root,folder))) continue;
    if (!/^[a-z][a-z0-9_]*$/.test(id) || id === 'sys') throw Error('非法 schema: ' + id);
    dirs.push([id, folder]);
  }
  return dirs.flatMap(([schema, folder]) => {
    const versions = new Set();
    return readdirSync(join(root,folder)).filter(f => f.endsWith('.sql') && !f.endsWith('.down.sql')).map(f => {
      const version = Number(/^(\d+)_/.exec(f)?.[1]);
      const file = folder + '/' + f;
      if (!Number.isSafeInteger(version) || versions.has(version)) throw Error('迁移版本重复或无效: ' + file);
      versions.add(version);
      const sql = readFileSync(join(root,file),'utf8').replace(/\r\n/g,'\n');
      return { file, schema, version, sql };
    }).sort((a,b) => a.version - b.version);
  });
}

// -j 用分号后连续两个换行作为边界。保留函数体内的空行，避免将 PL/pgSQL 拆成多条命令。
function replay(files) {
  let schema;
  const input = [];
  for (const [index, item] of files.entries()) {
    if (schema !== item.schema) {
      schema = item.schema;
      input.push('CREATE SCHEMA "' + schema + '"; SET search_path TO "' + schema + '";');
    }
    const body = item.sql.trim().replace(/\n(?=\n)/g,'\n ');
    if (body.startsWith('-- no-transaction')) throw Error('需要单独处理非事务迁移: ' + item.file);
    input.push("SELECT 'ZC_STEP:" + index + "';");
    input.push('BEGIN;\n' + body + '\n; COMMIT;');
  }
  input.push("SET TIME ZONE 'UTC'; SET search_path TO pg_catalog;");
  input.push(readFileSync(new URL('./catalog.sql',import.meta.url),'utf8').trim());
  return input.join('\n\n') + '\n\n';
}

/** 在离线临时实例重放受信任的项目 SQL，只供内部提取结构或数值指标，禁止打印原始结果。 */
function isolatedReplay(files) {
  const bin = binaries();
  const dir = mkdtempSync(join(tmpdir(), 'zcadmin-reference-'));
  // 单用户模式出错时不转发 SQL、行内容或数据库原始错误，只显示最近的迁移标识。
  function run(name, args, input) {
    const proc = spawnSync(join(bin,name), args, {
      cwd: dir, input, encoding: 'utf8', windowsHide: true, timeout: 120000, maxBuffer: 64 * 1024 * 1024,
      env: { ...process.env, TZ: 'UTC', LC_ALL: 'C', PGCLIENTENCODING: 'UTF8' },
    });
    if (proc.error || proc.status !== 0) {
      const step = [...(proc.stdout ?? '').matchAll(/"ZC_STEP:(\d+)"/g)].at(-1)?.[1];
      const reason = proc.error?.message ?? (name === 'initdb' ? proc.stderr.trim() :
        '最后进入的迁移：' + (files[step]?.file ?? '尚未开始') + '，退出码 ' + proc.status);
      throw Error(name + ' 执行失败，请检查迁移和 PG_BIN（PostgreSQL 16+，非 root）：' + reason);
    }
    return proc.stdout;
  }
  try {
    run('initdb', ['-D','data','--no-sync','--locale=C','--encoding=UTF8','--auth=reject','-U','docgen']);
    const out = run('postgres',['--single','-j','-D','data','-c','exit_on_error=on','-c','log_min_messages=error','-c','log_min_error_statement=panic','postgres'],replay(files));
    return out;
  } finally {
    rmSync(dir, { recursive: true, force: true, maxRetries: 3 });
  }
}

/** 重放迁移后返回最终逻辑表；不返回原始查询结果。 */
export function catalog(files) {
  const out = isolatedReplay(files);
  const tables = [...out.matchAll(/"ZC_TABLE:([0-9a-f]+)"/g)].map(m => JSON.parse(Buffer.from(m[1], 'hex').toString('utf8')));
  if (!tables.some(t => t.namespace === 'sys' && t.name === 'sys_user')) throw Error('未读到内核表，拒绝生成空文档');
  return tables;
}

/** 仅返回合成数据计划中的数值摘要；未找到指标时由调用方拒绝通过。 */
export function measurements(files) {
  const out = isolatedReplay(files);
  return [...out.matchAll(/"ZC_PERF:([a-z_]+):(\d+):([\d.]+):(\d+):(\d+)"/g)]
    .map(([, query, rows, ms, blocks, temp]) => ({ query, rows: +rows, ms: +ms, blocks: +blocks, temp: +temp }));
}
