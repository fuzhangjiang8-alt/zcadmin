// =============================================================================
// 时间展示工具的单元测试
//
// 后端统一返回 UTC ISO 串，列表直接渲染会得到 2026-11-26T05:51:16.829Z 这种噪音，
// 甚至把相邻列挤花。这里锁死格式化规则与空值行为。
// =============================================================================

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { formatDateTime } from '../src/utils/datetime.ts';

test('ISO 串格式化为 YYYY-MM-DD HH:mm:ss', () => {
  assert.equal(formatDateTime('2026-11-26T05:51:16.829Z'), '2026-11-26 05:51:16');
});

test('纯日期串也能格式化', () => {
  assert.equal(formatDateTime('2026-11-26T00:00:00'), '2026-11-26 00:00:00');
});

test('空值、undefined、过短串返回占位符', () => {
  assert.equal(formatDateTime(null), '-');
  assert.equal(formatDateTime(undefined), '-');
  assert.equal(formatDateTime(''), '-');
  assert.equal(formatDateTime('2026-11-26'), '-');
});

test('不做时区换算：原样截断，避免与审计时间对不上', () => {
  // 后端返回 UTC，前端不擅自加偏移
  assert.equal(formatDateTime('2026-01-01T23:59:59.000Z'), '2026-01-01 23:59:59');
});
