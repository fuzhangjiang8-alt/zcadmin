// =============================================================================
// i18n 文案一致性测试
//
// 断言中英文键集合完全一致、且没有空文案；新增页面文案时 CI 会兜底。
// =============================================================================

import { test } from 'node:test';
import assert from 'node:assert/strict';
import zh from '../src/i18n/zh-CN.ts';
import en from '../src/i18n/en-US.ts';

function flatten(obj: Record<string, unknown>, prefix = ''): string[] {
  return Object.entries(obj).flatMap(([key, value]) => {
    const path = prefix ? `${prefix}.${key}` : key;
    if (value && typeof value === 'object') {
      return flatten(value as Record<string, unknown>, path);
    }
    return [path];
  });
}

function emptyValues(obj: Record<string, unknown>, prefix = ''): string[] {
  return Object.entries(obj).flatMap(([key, value]) => {
    const path = prefix ? `${prefix}.${key}` : key;
    if (value && typeof value === 'object') {
      return emptyValues(value as Record<string, unknown>, path);
    }
    return typeof value === 'string' && value.trim() ? [] : [path];
  });
}

test('中英文键集合一致', () => {
  assert.deepEqual(flatten(en).sort(), flatten(zh).sort());
});

test('没有空文案', () => {
  assert.deepEqual(emptyValues(zh), []);
  assert.deepEqual(emptyValues(en), []);
});

// 中英键集一致不代表代码引用的键存在：两边都缺时页面会直接显示原始键（如 crm.colStatus）。
// 这里扫描 src 下所有静态 t('a.b') / $t('a.b') 引用，逐一核对语言包。
test('代码引用的静态 i18n 键全部存在', async () => {
  const { readdirSync, readFileSync } = await import('node:fs');
  const { join, relative } = await import('node:path');
  const { fileURLToPath } = await import('node:url');
  const srcRoot = fileURLToPath(new URL('../src', import.meta.url));
  const walk = (dir: string): string[] =>
    readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
      const full = join(dir, entry.name);
      if (entry.isDirectory()) return entry.name === 'i18n' ? [] : walk(full);
      return /\.(vue|ts)$/.test(entry.name) && entry.name !== 'api.d.ts' ? [full] : [];
    });
  const known = new Set(flatten(zh));
  const missing: string[] = [];
  for (const file of walk(srcRoot)) {
    const source = readFileSync(file, 'utf8');
    for (const match of source.matchAll(/\$?\bt\(\s*['"`]([a-zA-Z]\w*(?:\.\w+)+)['"`]/g)) {
      if (!known.has(match[1])) missing.push(`${relative(srcRoot, file)}: ${match[1]}`);
    }
  }
  assert.deepEqual(missing, [], `以下 i18n 键在语言包中不存在：\n${missing.join('\n')}`);
});
