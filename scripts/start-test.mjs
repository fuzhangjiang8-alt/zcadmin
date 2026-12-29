//! zcadmin 启动测试脚本：本地数据库 + 后端 + 前端 + 插件加载自检。
//!
//! 职责：按需构建/启动服务，等待就绪后执行只读启动检查，并在结束时可靠回收本次启动的进程。
//! 边界：默认只连接本地 PostgreSQL，不自动安装依赖或修改业务数据；日志写入 .run-logs/（已忽略）。
//! 关键约束：进程按 PID + 启动时间记录，--keep-running 保留的服务可通过 --stop 精确停止；
//! 任何启动/检查失败都会回收本次启动的进程，避免残留占用端口。

import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import process from 'node:process';
import { HELP_TEXT, parseArgs } from './start-test/options.mjs';
import { resolveConfig } from './start-test/config.mjs';
import {
  buildBaseEnv,
  ensureFrontendDeps,
  isPortOpen,
  isProcessAlive,
  resolveServerBinary,
  runLogged,
  startService,
  stopProcessTree,
} from './start-test/processes.mjs';
import { chooseToolchain } from './start-test/toolchain.mjs';
import { preflightDatabase } from './start-test/preflight.mjs';
import {
  readState,
  removeState,
  stopSavedState,
  writeState,
} from './start-test/state.mjs';
import {
  runBackendChecks,
  waitForBackend,
} from './start-test/backend-checks.mjs';
import {
  runFrontendChecks,
  waitForFrontend,
} from './start-test/frontend-checks.mjs';

const REPO_ROOT = resolve(fileURLToPath(new URL('..', import.meta.url)));
const STATE_FILE = join(REPO_ROOT, '.run-logs', 'start-test.state.json');

function timestamp() {
  return new Date().toISOString().replace(/\.\d+Z$/, '').replace(/[-:]/g, '').replace('T', '-');
}

function ensureCargo(env) {
  const result = spawnSync('cargo', ['--version'], {
    cwd: REPO_ROOT,
    env,
    encoding: 'utf8',
    windowsHide: true,
    timeout: 15000,
  });
  if (result.error || result.status !== 0) {
    throw new Error('未找到可用的 cargo，请先安装 Rust 工具链（见 README）');
  }
  return result.stdout.trim();
}

function handleStop() {
  const result = stopSavedState(STATE_FILE);
  if (!result.found) {
    console.log('没有记录到由本脚本启动的服务。');
    return;
  }
  if (result.stopped.length > 0) {
    console.log(`已停止服务：${result.stopped.map((entry) => `${entry.name}(pid ${entry.pid})`).join(', ')}`);
  }
  if (result.skipped.length > 0) {
    console.log(`跳过（已退出或 PID 已复用）：${result.skipped.map((entry) => `${entry.name}(pid ${entry.pid})`).join(', ')}`);
  }
  if (result.stopped.length === 0 && result.skipped.length === 0) console.log('状态文件中没有可停止的服务。');
}

function ensureNoLiveKeptState(attach) {
  const existing = readState(STATE_FILE);
  if (!existing) return;
  const alive = Array.isArray(existing.processes)
    ? existing.processes.filter((entry) => entry?.pid && isProcessAlive(entry.pid))
    : [];
  if (alive.length === 0) {
    removeState(STATE_FILE);
    return;
  }
  if (attach) {
    console.log('[INFO] 检测到已记录的运行中服务；--attach 不会管理或停止这些进程');
    return;
  }
  const pids = alive.map((entry) => `${entry.name}(${entry.pid})`).join(', ');
  throw new Error(`检测到上次 --keep-running 启动的服务仍在运行：${pids}。请先执行 --stop，或使用 --attach 测试现有服务`);
}

function startBackendEnv(config, baseEnv) {
  const env = {
    ...baseEnv,
    CONFIG_PATH: config.configPath,
    DATABASE_URL: config.dbUrl,
    AUTH_DEV_USERNAME: config.username,
    AUTH_DEV_PASSWORD: config.password,
    BIND_ADDR: `127.0.0.1:${config.backendPort}`,
  };
  if (config.disabledEnv !== undefined) env.DISABLED_PLUGINS = config.disabledEnv;
  return env;
}

function startFrontendEnv(config, baseEnv) {
  return { ...baseEnv, VITE_API_TARGET: config.backendUrl };
}

async function prepareServices(config, baseEnv, logDir) {
  if (config.startBackend) {
    await preflightDatabase(config, baseEnv);
    if (await isPortOpen('127.0.0.1', config.backendPort)) {
      throw new Error(`后端端口 ${config.backendPort} 已被占用，请使用 --backend-port 或先停止占用进程`);
    }
    console.log(`[INFO] ${ensureCargo(baseEnv)}`);
    if (!config.noBuild) {
      mkdirSync(logDir, { recursive: true });
      runLogged('构建后端', 'cargo', ['build', '-p', 'server'], REPO_ROOT, join(logDir, 'backend-build.log'), baseEnv);
    }
  }
  if (config.startFrontend) {
    if (await isPortOpen('127.0.0.1', config.frontendPort)) {
      throw new Error(`前端端口 ${config.frontendPort} 已被占用，请使用 --frontend-port 或先停止占用进程`);
    }
    ensureFrontendDeps(REPO_ROOT, config, baseEnv, logDir);
  }
}

async function startServices(config, baseEnv, logDir, started) {
  let backendProc = null;
  let frontendProc = null;
  if (config.startBackend) {
    const binary = resolveServerBinary(REPO_ROOT, baseEnv);
    if (!existsSync(binary)) {
      throw new Error(`后端可执行文件不存在：${binary}（请去掉 --no-build 或先执行 cargo build -p server）`);
    }
    backendProc = await startService({
      name: 'backend',
      command: binary,
      args: [],
      cwd: REPO_ROOT,
      env: startBackendEnv(config, baseEnv),
      logDir,
    });
    started.push(backendProc);
  }
  console.log('[INFO] 等待后端就绪...');
  const backendWaitMs = config.startBackend ? config.timeoutMs : Math.min(config.timeoutMs, 15000);
  await waitForBackend(config, backendProc, backendWaitMs);
  console.log('[INFO] 后端已就绪');

  if (config.startFrontend) {
    const frontendDir = join(REPO_ROOT, 'frontend');
    const viteBin = join(frontendDir, 'node_modules', 'vite', 'bin', 'vite.js');
    frontendProc = await startService({
      name: 'frontend',
      command: process.execPath,
      args: [viteBin, '--host', '127.0.0.1', '--port', String(config.frontendPort), '--strictPort'],
      cwd: frontendDir,
      env: startFrontendEnv(config, baseEnv),
      logDir,
    });
    started.push(frontendProc);
    console.log('[INFO] 等待前端就绪...');
    await waitForFrontend(config, frontendProc);
    console.log('[INFO] 前端已就绪');
  }
}

function printSummary(config, results, logDir, kept) {
  const failed = results.filter((result) => !result.ok);
  console.log('\n==============================');
  console.log(`结果：${results.length - failed.length} 项通过，${failed.length} 项失败`);
  if (failed.length > 0) {
    console.log('失败项：');
    for (const item of failed) console.log(`  - ${item.name}：${item.error}`);
    console.log(`日志目录: ${logDir}`);
    return false;
  }
  console.log(`后端: ${config.backendUrl}`);
  if (!config.skipFrontend) console.log(`前端: ${config.frontendUrl}`);
  console.log(`日志目录: ${logDir}`);
  if (kept) {
    console.log('服务保持运行中（--keep-running）。');
    console.log('停止服务：node scripts/start-test.mjs --stop');
  } else if (config.keepRunning) {
    console.log('[INFO] 本次没有启动任何进程（--attach/跳过），无需保持运行。');
  } else {
    console.log('本次启动的服务已停止。');
  }
  return true;
}

async function main() {
  let opts;
  try {
    opts = parseArgs(process.argv.slice(2));
  } catch (error) {
    console.error(`[FAIL] ${error.message}\n`);
    console.error(HELP_TEXT);
    process.exitCode = 1;
    return;
  }
  if (opts.help) {
    console.log(HELP_TEXT);
    return;
  }
  if (opts.stop) {
    handleStop();
    return;
  }

  const config = resolveConfig(REPO_ROOT, opts, process.env);
  if (config.toolchain !== undefined && !config.toolchain) throw new Error('--toolchain 不能为空');
  ensureNoLiveKeptState(config.attach);
  const rawEnv = buildBaseEnv();
  const selectedToolchain = config.startBackend
    ? chooseToolchain(rawEnv, config.toolchain)
    : { env: rawEnv, note: null };
  const baseEnv = selectedToolchain.env;
  const logDir = join(REPO_ROOT, '.run-logs', `start-test-${timestamp()}`);
  const started = [];
  let kept = false;
  let cleaned = false;
  const cleanup = () => {
    if (kept || cleaned) return;
    cleaned = true;
    for (const entry of started) stopProcessTree(entry);
  };
  const onSignal = (signal) => {
    console.log(`\n[INFO] 收到 ${signal}，停止本次启动的服务...`);
    cleanup();
    process.exit(signal === 'SIGINT' ? 130 : 143);
  };
  process.once('SIGINT', () => onSignal('SIGINT'));
  process.once('SIGTERM', () => onSignal('SIGTERM'));

  try {
    console.log(`[INFO] 工作目录: ${REPO_ROOT}`);
    if (selectedToolchain.note) console.log(`[INFO] Rust 工具链: ${selectedToolchain.note}`);
    console.log(`[INFO] 数据库: ${config.maskedDbUrl}（${config.dbUrlSource}）`);
    if (config.disabledPlugins.length > 0) console.log(`[INFO] 禁用插件: ${config.disabledPlugins.join(', ')}`);
    await prepareServices(config, baseEnv, logDir);
    await startServices(config, baseEnv, logDir, started);

    console.log('\n== 后端与插件检查 ==');
    const results = [...await runBackendChecks(config)];
    if (!config.skipFrontend) {
      console.log('\n== 前端与前端插件检查 ==');
      results.push(...await runFrontendChecks(config));
    }

    const failed = results.filter((result) => !result.ok);
    if (failed.length === 0 && config.keepRunning && started.length > 0) {
      const state = {
        startedAt: new Date().toISOString(),
        backendUrl: config.backendUrl,
        frontendUrl: config.skipFrontend ? null : config.frontendUrl,
        logDir,
        processes: started.map(({ name, pid, startTime, logOut, logErr }) => ({
          name,
          pid,
          startTime,
          logOut,
          logErr,
        })),
      };
      writeState(STATE_FILE, state);
      kept = true;
      for (const entry of started) entry.child?.unref();
    }
    const ok = printSummary(config, results, logDir, kept);
    if (!ok) process.exitCode = 1;
  } finally {
    if (!kept) cleanup();
  }
}

main().catch((error) => {
  console.error(`\n[FAIL] ${error.message}`);
  process.exitCode = 1;
});
