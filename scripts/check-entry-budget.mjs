// 统计生产 HTML 入口和静态预加载的 JavaScript，不用构建体积推断首屏延迟。
import { readFileSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
import assert from 'node:assert/strict';

const dist = new URL('../frontend/dist/', import.meta.url);
const html = readFileSync(new URL('index.html', dist), 'utf8');
const paths = new Set([...html.matchAll(/(?:src|href)="\/(assets\/[a-zA-Z0-9._-]+\.js)"/g)].map(m => m[1]));
assert.ok(paths.size > 0, '生产 HTML 未找到入口脚本');
const bytes = [...paths].reduce((n, file) => n + gzipSync(readFileSync(new URL(file, dist))).length, 0);
const budget = 440;
console.log('入口静态 JS gzip 合计 ' + (bytes / 1024).toFixed(1) + ' KiB，预算 ' + budget + ' KiB');
assert.ok(bytes <= budget * 1024, '入口体积超限，请检查新增静态依赖和语言包');
