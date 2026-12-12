// =============================================================================
// CRM 格式化函数测试
// =============================================================================

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { formatAmount, stageLabel } from '../src/plugins/crm/format.ts';

test('金额按分转人民币，保留两位小数', () => {
  assert.equal(formatAmount(0), '¥0.00');
  assert.equal(formatAmount(123456), '¥1,234.56');
});

test('阶段走 i18n 键映射并保留未知值原样返回', () => {
  const t = (key: string) => `tr:${key}`;
  assert.equal(stageLabel('initial', t), 'tr:crm.stageInitial');
  assert.equal(stageLabel('won', t), 'tr:crm.stageWon');
  assert.equal(stageLabel('unknown_stage', t), 'unknown_stage');
});
