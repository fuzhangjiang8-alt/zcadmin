//! 启动测试脚本的本地配置发现与有效参数汇总。
//! 边界：只读取命令行、环境变量、配置文件、Cargo 清单与前端插件目录，不启动进程、不访问网络。

import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import {
  DEFAULT_BACKEND_PORT,
  DEFAULT_FRONTEND_PORT,
  DEFAULT_PASSWORD,
  maskUrl,
  parseList,
  parsePort,
  parseTimeoutMs,
} from './options.mjs';

/** 读取 TOML 中指定 section 的文本，避免为了两个字段引入 TOML 依赖。 */
function readSection(text, name) {
  const marker = `[${name}]`;
  let collecting = false;
  const lines = [];
  for (const line of text.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (trimmed.startsWith('[') && trimmed.endsWith(']')) {
      if (collecting) break;
      collecting = trimmed === marker;
      continue;
    }
    if (collecting) lines.push(line);
  }
  return lines.join('\n');
}

function readConfigDatabaseUrl(path) {
  try {
    const section = readSection(readFileSync(path, 'utf8'), 'database');
    const match = section.match(/^\s*url\s*=\s*"([^"]+)"/m);
    return match ? match[1].trim() : null;
  } catch {
    return null;
  }
}

function readConfigDisabledPlugins(path) {
  try {
    const section = readSection(readFileSync(path, 'utf8'), 'plugins');
    const match = section.match(/^\s*disabled\s*=\s*\[([\s\S]*?)\]/m);
    if (!match) return [];
    return [...match[1].matchAll(/"([^"]+)"/g)].map((m) => m[1].trim()).filter(Boolean);
  } catch {
    return [];
  }
}

function readDefaultPlugins(repoRoot) {
  try {
    const text = readFileSync(join(repoRoot, 'apps/server/Cargo.toml'), 'utf8');
    const section = readSection(text, 'features');
    const match = section.match(/^\s*default\s*=\s*\[([\s\S]*?)\]/m);
    if (match) {
      const ids = [...match[1].matchAll(/"plugin-([a-z0-9_]+)"/g)].map((m) => m[1]);
      if (ids.length > 0) return ids;
    }
  } catch {
    // 清单不可读时退回当前默认插件集合，后续仍由 /api/system/plugins 实测。
  }
  return ['demo', 'crm', 'workflow'];
}

function discoverFrontendPlugins(repoRoot) {
  const dir = join(repoRoot, 'frontend/src/plugins');
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true })
    .filter((entry) => entry.isDirectory() && existsSync(join(dir, entry.name, 'index.ts')))
    .map((entry) => entry.name)
    .sort();
}

function resolveEndpoint({ explicitUrl, explicitPort, defaultPort, label, startMode }) {
  let port = parsePort(explicitPort, `${label}端口`, defaultPort);
  if (!explicitUrl) return { port, url: `http://127.0.0.1:${port}` };

  const trimmed = String(explicitUrl).trim().replace(/\/+$/, '');
  let parsed;
  try {
    parsed = new URL(trimmed);
  } catch {
    throw new Error(`${label} URL 不合法: ${explicitUrl}`);
  }
  if (!['http:', 'https:'].includes(parsed.protocol)) {
    throw new Error(`${label} URL 只支持 http/https`);
  }
  if (parsed.pathname !== '/') throw new Error(`${label} URL 不能带路径: ${explicitUrl}`);
  const urlPort = parsed.port ? Number(parsed.port) : (parsed.protocol === 'https:' ? 443 : 80);
  if (explicitPort !== undefined && Number(explicitPort) !== urlPort) {
    throw new Error(`${label} URL 端口(${urlPort})与端口参数(${explicitPort})不一致`);
  }
  if (explicitPort === undefined) port = urlPort;
  if (!startMode) return { port, url: trimmed };

  const host = parsed.hostname.replace(/^\[|\]$/g, '');
  if (!['127.0.0.1', 'localhost', '::1'].includes(host)) {
    throw new Error(`${label} 启动模式只绑定本机 127.0.0.1；测试外部地址请使用 --attach`);
  }
  return { port, url: `http://127.0.0.1:${port}` };
}

function resolveDatabaseUrl(configPath, opts, env) {
  if (opts.dbUrl !== undefined) return { url: String(opts.dbUrl).trim(), source: '参数 --db-url' };
  if (env.DATABASE_URL !== undefined) {
    return { url: String(env.DATABASE_URL).trim(), source: '环境变量 DATABASE_URL' };
  }
  const fromFile = readConfigDatabaseUrl(configPath);
  return {
    url: fromFile ?? 'postgres://zcadmin:zcadmin@127.0.0.1:5432/zcadmin',
    source: fromFile ? 'config/default.toml' : '内置默认值',
  };
}

function resolveDisabledPlugins(configPath, opts, env) {
  if (opts.disabledPlugins !== undefined) {
    const list = parseList(opts.disabledPlugins);
    return { list, envValue: list.join(',') };
  }
  if (env.DISABLED_PLUGINS !== undefined) {
    const list = parseList(env.DISABLED_PLUGINS);
    return { list, envValue: list.join(',') };
  }
  return { list: readConfigDisabledPlugins(configPath), envValue: undefined };
}

/** 汇总本次运行的有效配置；不修改环境变量或文件系统。 */
export function resolveConfig(repoRoot, opts, env) {
  const configPathRaw = opts.configPath ?? env.CONFIG_PATH ?? 'config/default.toml';
  const configPath = resolve(repoRoot, configPathRaw);
  const database = resolveDatabaseUrl(configPath, opts, env);
  if (!database.url) throw new Error('数据库连接串不能为空');

  const username = String(opts.username ?? env.AUTH_DEV_USERNAME ?? 'admin').trim();
  const password = String(opts.password ?? env.AUTH_DEV_PASSWORD ?? DEFAULT_PASSWORD);
  if (!username) throw new Error('登录用户名不能为空');
  if (!password) throw new Error('登录口令不能为空');

  const attach = Boolean(opts.attach);
  const skipFrontend = Boolean(opts.skipFrontend);
  const skipBackend = Boolean(opts.skipBackend);
  const keepRunning = Boolean(opts.keepRunning);
  if (attach && keepRunning) throw new Error('--keep-running 不能与 --attach 同时使用');
  const startBackend = !attach && !skipBackend;
  const startFrontend = !attach && !skipFrontend;

  const disabled = resolveDisabledPlugins(configPath, opts, env);
  const expectedPlugins = opts.expectedPlugins !== undefined
    ? parseList(opts.expectedPlugins)
    : readDefaultPlugins(repoRoot);
  const disabledSet = new Set(disabled.list.map((id) => id.toLowerCase()));
  const expectedEnabled = expectedPlugins.filter((id) => !disabledSet.has(id.toLowerCase()));

  const backend = resolveEndpoint({
    explicitUrl: opts.backendUrl,
    explicitPort: opts.backendPort,
    defaultPort: DEFAULT_BACKEND_PORT,
    label: '后端',
    startMode: startBackend,
  });
  const frontend = resolveEndpoint({
    explicitUrl: opts.frontendUrl,
    explicitPort: opts.frontendPort,
    defaultPort: DEFAULT_FRONTEND_PORT,
    label: '前端',
    startMode: startFrontend,
  });

  return {
    repoRoot,
    configPath,
    dbUrl: database.url,
    maskedDbUrl: maskUrl(database.url),
    dbUrlSource: database.source,
    username,
    password,
    tenant: String(opts.tenant ?? '').trim(),
    disabledPlugins: disabled.list,
    disabledEnv: disabled.envValue,
    expectedPlugins,
    expectedEnabled,
    frontendPlugins: discoverFrontendPlugins(repoRoot),
    backendPort: backend.port,
    frontendPort: frontend.port,
    backendUrl: backend.url,
    frontendUrl: frontend.url,
    startBackend,
    startFrontend,
    skipBackend,
    skipFrontend,
    attach,
    keepRunning,
    install: Boolean(opts.install),
    noBuild: Boolean(opts.noBuild),
    skipDbCheck: Boolean(opts.skipDbCheck),
    toolchain: opts.toolchain === undefined ? undefined : String(opts.toolchain).trim(),
    timeoutMs: parseTimeoutMs(opts.timeoutSec),
  };
}
