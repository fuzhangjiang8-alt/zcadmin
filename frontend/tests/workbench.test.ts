// =============================================================================
// 工作台装配与 CRM 指标纯函数测试
// =============================================================================

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { visibleActions, visibleWidgets } from '../src/plugins/workbench.ts';
import type { FrontendPlugin } from '../src/plugins/types.ts';
import { monthOverMonth } from '../src/plugins/crm/workbench-metrics.ts';

const load = async () => ({ default: {} });

const plugins: FrontendPlugin[] = [
  {
    id: 'crm',
    routes: [],
    widgets: [{ key: 'crm-overview', perm: 'crm:customer:list', order: 20, span: 'half', component: load }],
    actions: [{ key: 'crm-new', labelKey: 'x', perm: 'crm:customer:add', to: { name: 'crm-customers' } }],
  },
  {
    id: 'workflow',
    routes: [],
    widgets: [{ key: 'workflow-todo', perm: 'workflow:request:list', order: 10, span: 'half', component: load }],
  },
  { id: 'demo', routes: [] },
];

test('卡片按 order 排序，并附带所属插件 id', () => {
  const all = visibleWidgets(plugins, new Set(['crm', 'workflow', 'demo']), () => true);
  assert.deepEqual(all.map((w) => w.key), ['workflow-todo', 'crm-overview']);
  assert.equal(all[0].pluginId, 'workflow');
});

test('后端未启用的插件不贡献卡片与快捷操作', () => {
  const enabled = new Set(['workflow']);
  assert.deepEqual(visibleWidgets(plugins, enabled, () => true).map((w) => w.key), ['workflow-todo']);
  assert.deepEqual(visibleActions(plugins, enabled, () => true), []);
});

test('无权限的卡片与快捷操作被过滤', () => {
  const enabled = new Set(['crm', 'workflow']);
  const onlyCrmList = (code: string) => code === 'crm:customer:list';
  assert.deepEqual(visibleWidgets(plugins, enabled, onlyCrmList).map((w) => w.key), ['crm-overview']);
  assert.deepEqual(visibleActions(plugins, enabled, onlyCrmList), []);
});

test('环比：上月为 0 无法计算，其余四舍五入为整数百分比', () => {
  assert.equal(monthOverMonth(100, 0), null);
  assert.equal(monthOverMonth(0, 0), null);
  assert.equal(monthOverMonth(150, 100), 50);
  assert.equal(monthOverMonth(50, 100), -50);
  assert.equal(monthOverMonth(100, 300), -67);
});

test('工作台新建动作需要同时具备目标路由的访问权限', () => {
  const crm = { ...plugins[0], routes: [{ path: 'crm/customers', name: 'crm-customers', component: load,
    meta: { perm: 'crm:customer:list' } }] };
  const enabled = new Set(['crm']);
  assert.deepEqual(visibleActions([crm], enabled, code => code === 'crm:customer:add'), []);
  assert.equal(visibleActions([crm], enabled, () => true).length, 1);
});
