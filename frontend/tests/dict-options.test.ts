// =============================================================================
// 字典兜底逻辑的单元测试
//
// 只测纯函数（buildDictOptions / dictLabelOf）：这是"字典被租户删空后会不会白屏"
// 的唯一防线，也是过去三处业务各写一份、行为不一致的地方。
// 响应式包装 useDictWithFallback 需要 vue-query 上下文，留给页面级手工验证。
// =============================================================================

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { registerHooks } from 'node:module';

// Vite 支持无扩展名 TS 导入；只在测试进程里补齐 Node 的解析规则（与 session.test.ts 一致）
const hooks = registerHooks({
  resolve(specifier, context, next) {
    try {
      return next(specifier, context);
    } catch (error) {
      if (specifier.startsWith('.') && !specifier.endsWith('.ts')) return next(`${specifier}.ts`, context);
      throw error;
    }
  },
});
const { buildDictOptions, dictLabelOf } = await import('../src/composables/useDict.ts');
type DictItem = import('../src/composables/useDict.ts').DictItem;
hooks.deregister();

function item(label: string, value: string): DictItem {
  return { id: `id-${value}`, label, value, sort: 0, status: 'active' };
}

const dict: DictItem[] = [item('普通客户', 'normal'), item('重要客户', 'important')];
const fallback = { normal: '兜底-普通', important: '兜底-重要', strategic: '兜底-战略' };

test('字典有项时选项完全来自字典，不被兜底污染', () => {
  assert.deepEqual(buildDictOptions(dict, fallback), [
    { label: '普通客户', value: 'normal' },
    { label: '重要客户', value: 'important' },
  ]);
});

test('字典为空时用兜底构造选项，下拉不会变空', () => {
  assert.deepEqual(buildDictOptions([], fallback), [
    { value: 'normal', label: '兜底-普通' },
    { value: 'important', label: '兜底-重要' },
    { value: 'strategic', label: '兜底-战略' },
  ]);
});

test('字典为空且无兜底时返回空数组（调用方自己决定空态）', () => {
  assert.deepEqual(buildDictOptions([], {}), []);
});

test('取文案：字典优先于兜底', () => {
  assert.equal(dictLabelOf(dict, 'normal', fallback), '普通客户');
});

test('取文案：字典缺项时回落兜底', () => {
  assert.equal(dictLabelOf([], 'normal', fallback), '兜底-普通');
});

test('取文案：字典和兜底都没有时原样返回值，便于发现漏配', () => {
  assert.equal(dictLabelOf([], 'unknown_value', fallback), 'unknown_value');
});

test('取文案：空值与 undefined 统一给占位符', () => {
  assert.equal(dictLabelOf(dict, null, fallback), '-');
  assert.equal(dictLabelOf(dict, undefined, fallback), '-');
  assert.equal(dictLabelOf(dict, '', fallback), '-');
});
