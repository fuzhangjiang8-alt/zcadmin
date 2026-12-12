// =============================================================================
// 角色域纯函数测试
// =============================================================================

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { scopeText } from '../src/features/roles/types.ts';

test('数据范围走 i18n 键映射覆盖全部枚举', () => {
  const t = (key: string) => `tr:${key}`;
  assert.equal(scopeText('all', t), 'tr:roles.scopeAll');
  assert.equal(scopeText('dept_and_child', t), 'tr:roles.scopeDeptAndChild');
  assert.equal(scopeText('dept', t), 'tr:roles.scopeDept');
  assert.equal(scopeText('custom', t), 'tr:roles.scopeCustom');
  assert.equal(scopeText('self', t), 'tr:roles.scopeSelf');
});

test('未知范围原样返回，便于发现后端新增枚举', () => {
  const t = (key: string) => `tr:${key}`;
  assert.equal(scopeText('future_scope', t), 'future_scope');
});
