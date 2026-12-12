// 审计 detail 摘要：隐藏独立列字段、本地化字段名、截断与空值。
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { summarizeDetail } from '../src/utils/audit-detail.ts';

const labels = { name: '名称', stage: '阶段' };

test('跳过已独立成列的 ip / userAgent，空 detail 显示占位符', () => {
  assert.equal(summarizeDetail({ ip: '127.0.0.1', userAgent: 'Mozilla/5.0' }, labels), '-');
  assert.equal(summarizeDetail(null, labels), '-');
});

test('字段名本地化，未知字段保留原名，对象压缩为 JSON', () => {
  assert.equal(
    summarizeDetail({ name: '年度采购', stage: 'won', extra: { a: 1 } }, labels),
    '名称: 年度采购；阶段: won；extra: {"a":1}',
  );
});

test('超长截断并带省略号', () => {
  const out = summarizeDetail({ name: 'x'.repeat(200) }, labels, 20);
  assert.equal(out.length, 21);
  assert.ok(out.endsWith('…'));
});
