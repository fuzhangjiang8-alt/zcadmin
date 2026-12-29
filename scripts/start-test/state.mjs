//! --keep-running 状态文件读写与 --stop 停止逻辑。
//! 边界：只处理 .run-logs/start-test.state.json 记录的进程，不触碰其他进程或项目数据。

import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname } from 'node:path';
import { isProcessAlive, stopProcessTree } from './processes.mjs';

/** 读取状态文件；缺失或损坏时返回 null。 */
export function readState(file) {
  if (!existsSync(file)) return null;
  try {
    return JSON.parse(readFileSync(file, 'utf8'));
  } catch {
    return null;
  }
}

/** 写入状态文件，供 --stop 可靠停止本次保留的服务。 */
export function writeState(file, state) {
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, `${JSON.stringify(state, null, 2)}\n`, 'utf8');
}

/** 删除状态文件（幂等）。 */
export function removeState(file) {
  try {
    rmSync(file, { force: true });
  } catch {
    // 状态文件删除失败不影响退出码。
  }
}

/** 根据状态文件停止 --keep-running 保留的进程；返回停止与跳过列表。 */
export function stopSavedState(file) {
  const state = readState(file);
  if (!state || !Array.isArray(state.processes)) {
    removeState(file);
    return { found: false, stopped: [], skipped: [] };
  }
  const stopped = [];
  const skipped = [];
  for (const entry of state.processes) {
    if (!entry || !entry.pid) continue;
    if (!isProcessAlive(entry.pid)) {
      skipped.push({ ...entry, reason: '已退出' });
      continue;
    }
    if (stopProcessTree(entry)) stopped.push(entry);
    else skipped.push({ ...entry, reason: '未能停止或 PID 已复用' });
  }
  removeState(file);
  return { found: true, stopped, skipped };
}
