// 离线交付一致性检查；依赖 MSRV 由 CI 实际锁定构建验证。
import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';

const read = file => readFileSync(new URL('../' + file, import.meta.url), 'utf8');
const version = read('rust-toolchain.toml').match(/^channel = "(\d+\.\d+\.\d+)"/m)?.[1];
assert.ok(version, 'rust-toolchain.toml 必须指定完整版本');
const msrv = version.split('.').slice(0, 2).join('.');
assert.equal(read('Cargo.toml').match(/^rust-version = "([^"]+)"/m)?.[1], msrv, 'Cargo MSRV');
assert.equal(read('Dockerfile').match(/^FROM rust:([\d.]+)-bookworm AS backend/m)?.[1], version, 'Docker Rust');
const ci = [...read('.github/workflows/ci.yml').matchAll(/^ +toolchain: "([^"]+)"/gm)];
assert.deepEqual(ci.map(m => m[1]), [version, version], '后端及集成测试必须固定版本');
assert.ok(read('README.md').includes(`Rust ${msrv}+`), 'README 开发环境版本过期');
console.log(`Rust ${version}：开发、CI 与生产镜像配置一致`);
