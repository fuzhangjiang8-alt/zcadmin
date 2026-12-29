//! Rust 工具链选择与 Windows MSVC/GNU 兼容回退。
//! 边界：只探测 rustc/rustup/工具路径并返回子进程环境，不构建、不修改全局 rustup 配置。

import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import process from 'node:process';

function findFirstOnPath(name, env) {
  const pathKey = Object.keys(env).find((key) => key.toLowerCase() === 'path') ?? 'PATH';
  const separator = process.platform === 'win32' ? ';' : ':';
  for (const dir of String(env[pathKey] ?? '').split(separator)) {
    if (!dir) continue;
    const candidate = join(dir.replace(/^"|"$/g, ''), name);
    if (existsSync(candidate)) return candidate;
  }
  return null;
}

function findInstalledGnuToolchain(env) {
  if (!findFirstOnPath(process.platform === 'win32' ? 'gcc.exe' : 'gcc', env)) return null;
  const rustc = spawnSync('rustc', ['--version'], { encoding: 'utf8', env, windowsHide: true, timeout: 15000 });
  if (rustc.status !== 0) return null;
  const version = rustc.stdout.trim().split(/\s+/)[1];
  const list = spawnSync('rustup', ['toolchain', 'list'], { encoding: 'utf8', env, windowsHide: true, timeout: 15000 });
  if (list.status !== 0) return null;
  const names = list.stdout.split(/\r?\n/).map((line) => line.trim().split(/\s+/)[0]).filter(Boolean);
  const exact = version ? `${version}-x86_64-pc-windows-gnu` : null;
  if (exact && names.includes(exact)) return exact;
  return names.find((name) => name.endsWith('-x86_64-pc-windows-gnu')) ?? null;
}

/**
 * 选择本次构建使用的 Rust 工具链。
 * Windows 默认 MSVC 工具链缺少 VS LIB/INCLUDE 或被 Git/MSYS 的 link.exe 遮蔽时，
 * 若已安装 GNU 工具链与 MinGW，则自动回退，避免脚本在常见 Git Bash/PowerShell 环境直接失败。
 */
export function chooseToolchain(env, explicitToolchain) {
  if (explicitToolchain) return { env: { ...env, RUSTUP_TOOLCHAIN: explicitToolchain }, note: `显式指定 ${explicitToolchain}` };
  if (env.RUSTUP_TOOLCHAIN) return { env, note: `RUSTUP_TOOLCHAIN=${env.RUSTUP_TOOLCHAIN}` };
  if (process.platform !== 'win32') return { env, note: null };
  const rustc = spawnSync('rustc', ['-vV'], { encoding: 'utf8', env, windowsHide: true, timeout: 15000 });
  if (rustc.status !== 0) return { env, note: null };
  const host = (rustc.stdout.match(/^host:\s*(.+)$/m) ?? [])[1]?.trim() ?? '';
  if (!host.includes('windows-msvc')) return { env, note: host ? `Rust host ${host}` : null };
  const link = findFirstOnPath('link.exe', env);
  const msvcReady = Boolean(env.LIB && env.INCLUDE && link && /\\VC\\|MSVC/i.test(link));
  if (msvcReady) return { env, note: `Rust host ${host}` };
  const gnu = findInstalledGnuToolchain(env);
  if (!gnu) return { env, note: `Rust host ${host}（MSVC 环境不完整且未找到可回退的 GNU 工具链）` };
  return { env: { ...env, RUSTUP_TOOLCHAIN: gnu }, note: `MSVC 环境不完整，自动使用 ${gnu}` };
}
