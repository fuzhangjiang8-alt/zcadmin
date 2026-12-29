//! 启动前数据库端口与凭据预检。
//! 边界：只执行 SELECT 1 与端口探测，不迁移、不写入数据库。

import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import process from 'node:process';
import { parsePostgresUrl } from './options.mjs';
import { isPortOpen } from './processes.mjs';

function findPsql() {
  const pgBin = process.env.PG_BIN;
  if (pgBin) {
    const names = process.platform === 'win32' ? ['psql.exe', 'psql'] : ['psql'];
    for (const name of names) {
      const candidate = join(pgBin, name);
      if (existsSync(candidate)) return candidate;
    }
  }
  const probe = spawnSync('psql', ['--version'], { stdio: 'ignore', windowsHide: true });
  return !probe.error && probe.status === 0 ? 'psql' : null;
}

function firstLine(text) {
  return String(text ?? '').trim().split(/\r?\n/)[0] ?? '';
}

/** 启动前检查数据库端口与（有 psql 时的）连接凭据，尽早给出可读错误。 */
export async function preflightDatabase(config, env) {
  if (config.skipDbCheck) {
    console.log('[INFO] 已跳过数据库预检（--skip-db-check）');
    return;
  }
  const parsed = parsePostgresUrl(config.dbUrl);
  if (parsed) {
    const open = await isPortOpen(parsed.host, parsed.port, 1500);
    if (!open) {
      throw new Error(
        `数据库端口不可达：${parsed.host}:${parsed.port}（${config.maskedDbUrl}）。` +
          '请先启动本地 PostgreSQL，或用 --db-url 指定连接串',
      );
    }
  }
  const psql = findPsql();
  if (!psql) {
    console.log('[INFO] 未找到 psql，跳过数据库凭据预检（由后端 /readyz 验证）');
    return;
  }
  const result = spawnSync(psql, [config.dbUrl, '-w', '-At', '-c', 'SELECT 1'], {
    encoding: 'utf8',
    env: { ...env, PGCONNECT_TIMEOUT: '3' },
    windowsHide: true,
    timeout: 8000,
  });
  if (result.error || result.status !== 0) {
    const detail = firstLine(result.stderr || result.stdout) || result.error?.message || '未知错误';
    throw new Error(`数据库连接失败（${config.maskedDbUrl}）：${detail}`);
  }
  console.log('[INFO] 数据库预检通过');
}
