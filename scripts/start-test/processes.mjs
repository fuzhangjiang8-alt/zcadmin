//! 启动测试脚本的进程、日志、工具链与端口工具。
//! 边界：只管理本脚本启动的进程和日志，不修改项目配置或数据库内容。

import { spawn, spawnSync } from 'node:child_process';
import {
  closeSync,
  existsSync,
  mkdirSync,
  openSync,
  readFileSync,
} from 'node:fs';
import { join } from 'node:path';
import net from 'node:net';
import process from 'node:process';

/** 构造子进程环境：Windows GNU 工具链需要 MinGW bin 时自动补到 PATH 前面。 */
export function buildBaseEnv() {
  const env = { ...process.env };
  if (process.platform !== 'win32') return env;
  const mingw = 'C:\\msys64\\mingw64\\bin';
  if (!existsSync(mingw)) return env;
  const pathKey = Object.keys(env).find((key) => key.toLowerCase() === 'path') ?? 'PATH';
  const current = env[pathKey] ?? '';
  const entries = current.split(';').map((item) => item.toLowerCase());
  if (!entries.includes(mingw.toLowerCase())) env[pathKey] = `${mingw};${current}`;
  return env;
}

/** 读取文件末尾若干行；文件不存在或为空时返回空字符串。 */
export function tailFile(file, lines = 40) {
  try {
    const text = readFileSync(file, 'utf8').trimEnd();
    if (!text) return '';
    return text.split(/\r?\n/).slice(-lines).join('\n');
  } catch {
    return '';
  }
}

/** 拼接某进程 stdout/stderr 的日志尾部，供启动失败诊断。 */
export function formatLogTail(entry, lines = 40) {
  if (!entry) return '';
  const parts = [];
  for (const [label, file] of [['stdout', entry.logOut], ['stderr', entry.logErr]]) {
    const tail = tailFile(file, lines);
    if (tail) parts.push(`--- ${entry.name} ${label} ---\n${tail}`);
  }
  return parts.join('\n');
}

/** 同步执行构建/安装命令并把输出写入日志；失败时附带日志尾部。 */
export function runLogged(label, command, args, cwd, logFile, env, { shell = false } = {}) {
  console.log(`[INFO] ${label}: ${command} ${args.join(' ')}`);
  const fd = openSync(logFile, 'w');
  let result;
  try {
    result = spawnSync(command, args, {
      cwd,
      env,
      stdio: ['ignore', fd, fd],
      windowsHide: true,
      shell,
    });
  } finally {
    closeSync(fd);
  }
  if (result.error) throw new Error(`${label} 无法执行：${result.error.message}`);
  if (result.status !== 0) {
    const tail = tailFile(logFile, 40);
    const detail = tail ? `\n--- ${label} 日志尾部 ---\n${tail}` : '';
    throw new Error(`${label} 失败（退出码 ${result.status}）${detail}\n日志: ${logFile}`);
  }
}

/** 通过 cargo metadata 解析当前工作区实际 target 目录下的 server 可执行文件。 */
export function resolveServerBinary(repoRoot, env) {
  const result = spawnSync('cargo', ['metadata', '--format-version', '1', '--no-deps'], {
    cwd: repoRoot,
    env,
    encoding: 'utf8',
    windowsHide: true,
    timeout: 30000,
  });
  if (result.error || result.status !== 0) {
    const detail = result.error?.message ?? (result.stderr || '').trim() ?? '未知错误';
    throw new Error(`读取 cargo 元数据失败：${detail}`);
  }
  let metadata;
  try {
    metadata = JSON.parse(result.stdout);
  } catch {
    throw new Error('cargo metadata 返回了无法解析的 JSON');
  }
  const exe = process.platform === 'win32' ? 'server.exe' : 'server';
  return join(metadata.target_directory, 'debug', exe);
}

/** 探测本机端口是否已有服务监听。 */
export function isPortOpen(host, port, timeoutMs = 800) {
  return new Promise((resolve) => {
    const socket = net.connect({ host, port });
    let done = false;
    const finish = (open) => {
      if (done) return;
      done = true;
      socket.destroy();
      resolve(open);
    };
    socket.setTimeout(timeoutMs);
    socket.once('connect', () => finish(true));
    socket.once('timeout', () => finish(false));
    socket.once('error', () => finish(false));
  });
}

function sleepSync(ms) {
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
}

/** 判断 PID 是否仍存活（权限不足时也视为存活，避免误判）。 */
export function isProcessAlive(pid) {
  if (!Number.isInteger(pid) || pid <= 0) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return error.code === 'EPERM';
  }
}

function processStartTime(pid) {
  try {
    if (process.platform === 'win32') {
      const result = spawnSync(
        'powershell.exe',
        [
          '-NoProfile',
          '-NonInteractive',
          '-Command',
          `(Get-Process -Id ${pid} -ErrorAction Stop).StartTime.ToUniversalTime().ToString('o')`,
        ],
        { encoding: 'utf8', windowsHide: true, timeout: 5000 },
      );
      return result.status === 0 ? result.stdout.trim() : null;
    }
    const stat = readFileSync(`/proc/${pid}/stat`, 'utf8');
    const close = stat.lastIndexOf(')');
    if (close < 0) return null;
    const fields = stat.slice(close + 2).split(' ');
    return fields[19] ?? null;
  } catch {
    return null;
  }
}

/** 启动一个后台服务并记录 PID、启动时间与日志文件。 */
export async function startService({ name, command, args, cwd, env, logDir }) {
  mkdirSync(logDir, { recursive: true });
  const logOut = join(logDir, `${name}.out.log`);
  const logErr = join(logDir, `${name}.err.log`);
  const outFd = openSync(logOut, 'w');
  const errFd = openSync(logErr, 'w');
  let child;
  try {
    child = spawn(command, args, {
      cwd,
      env,
      detached: true,
      windowsHide: true,
      stdio: ['ignore', outFd, errFd],
    });
    await new Promise((resolve, reject) => {
      const onSpawn = () => {
        cleanup();
        resolve();
      };
      const onError = (error) => {
        cleanup();
        reject(error);
      };
      const cleanup = () => {
        child.off('spawn', onSpawn);
        child.off('error', onError);
      };
      child.once('spawn', onSpawn);
      child.once('error', onError);
    });
  } catch (error) {
    closeSync(outFd);
    closeSync(errFd);
    throw new Error(`${name} 启动失败：${error.message}`);
  }
  closeSync(outFd);
  closeSync(errFd);
  if (!child.pid) throw new Error(`${name} 启动失败：未获得 PID`);
  const entry = {
    name,
    pid: child.pid,
    startTime: processStartTime(child.pid),
    logOut,
    logErr,
    child,
  };
  console.log(`[INFO] ${name} 已启动（pid ${entry.pid}）`);
  return entry;
}

/** 停止单个服务及其子进程；PID 已被复用时跳过，防止误杀无关进程。 */
export function stopProcessTree(entry) {
  if (!entry || !isProcessAlive(entry.pid)) return false;
  if (entry.startTime) {
    const current = processStartTime(entry.pid);
    if (current && String(current) !== String(entry.startTime)) {
      console.log(`[WARN] PID ${entry.pid} 已被其他进程复用，跳过停止（${entry.name}）`);
      return false;
    }
  }
  if (process.platform === 'win32') {
    const result = spawnSync('taskkill.exe', ['/PID', String(entry.pid), '/T', '/F'], {
      stdio: 'ignore',
      windowsHide: true,
    });
    if (result.error || result.status !== 0) {
      try {
        process.kill(entry.pid, 'SIGKILL');
      } catch {
        // 进程可能已退出，后面统一检查存活状态。
      }
    }
  } else {
    try {
      process.kill(-entry.pid, 'SIGTERM');
    } catch {
      try {
        process.kill(entry.pid, 'SIGTERM');
      } catch {
        // 忽略已退出进程。
      }
    }
    sleepSync(300);
    if (isProcessAlive(entry.pid)) {
      try {
        process.kill(-entry.pid, 'SIGKILL');
      } catch {
        try {
          process.kill(entry.pid, 'SIGKILL');
        } catch {
          // 忽略已退出进程。
        }
      }
    }
  }
  const deadline = Date.now() + 3000;
  while (isProcessAlive(entry.pid) && Date.now() < deadline) sleepSync(100);
  return !isProcessAlive(entry.pid);
}

/** 确保前端依赖存在；--install 时自动执行 npm ci。 */
export function ensureFrontendDeps(repoRoot, config, env, logDir) {
  const frontendDir = join(repoRoot, 'frontend');
  const viteBin = join(frontendDir, 'node_modules', 'vite', 'bin', 'vite.js');
  if (existsSync(viteBin)) return;
  if (!config.install) {
    throw new Error(
      '缺少前端依赖（未找到 frontend/node_modules/vite）。请先在 frontend/ 执行 npm ci，或加 --install 自动安装',
    );
  }
  mkdirSync(logDir, { recursive: true });
  runLogged(
    '安装前端依赖',
    'npm',
    ['ci', '--no-audit', '--no-fund'],
    frontendDir,
    join(logDir, 'frontend-install.log'),
    env,
    { shell: process.platform === 'win32' },
  );
  if (!existsSync(viteBin)) throw new Error('安装后仍未找到 vite，请检查 frontend/package.json 与网络');
}
