// 审计动作码组合翻译：按段组合、多段实体、整码特例与未知回落。
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { actionLabel } from '../src/utils/audit-action.ts';

const vocab = {
  entities: { customer: '客户', 'dict.item': '字典项', dict: '字典' },
  verbs: { create: '新建', update: '修改' },
  exact: { 'auth.login.success': '登录成功' },
};

test('按「实体 · 动作」组合', () => {
  assert.equal(actionLabel('crm.customer.create', vocab), '客户 · 新建');
  assert.equal(actionLabel('system.dict.update', vocab), '字典 · 修改');
});

test('多段实体整体匹配，不误匹配前缀', () => {
  assert.equal(actionLabel('system.dict.item.update', vocab), '字典项 · 修改');
});

test('整码特例优先', () => {
  assert.equal(actionLabel('auth.login.success', vocab), '登录成功');
});

test('任何一段缺词或格式不符时回落原码', () => {
  assert.equal(actionLabel('crm.customer.archive', vocab), 'crm.customer.archive');
  assert.equal(actionLabel('crm.unknown.create', vocab), 'crm.unknown.create');
  assert.equal(actionLabel('ping', vocab), 'ping');
});
