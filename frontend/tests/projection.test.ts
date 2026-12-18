// 校验业务写后刷新范围，不依赖浏览器或真实接口。
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { QueryClient } from '@tanstack/vue-query';
import { refreshWorkflow, stepKey } from '../src/plugins/workflow/queries.ts';
import { refreshMenus } from '../src/features/menus/queries.ts';
import { refreshCrm } from '../src/plugins/crm/invalidate.ts';

test('商机写入失效看板和汇总，但不刷新菜单和其他域', async () => {
  const client = new QueryClient();
  const keys = ['crm-board', 'crm-pipeline', 'workbench-crm-summary', 'workbench-crm-stuck', 'crm-customer-detail', 'session-menus'];
  keys.forEach(key => client.setQueryData([key, 'filter'], 1));
  await refreshCrm(client, 'opportunity');
  for (const key of keys) assert.equal(client.getQueryState([key, 'filter'])?.isInvalidated, key !== 'session-menus', key);
  client.clear();
});

test('决议关联本单步骤与待办，菜单写入同步两个菜单投影', async () => {
  const client = new QueryClient();
  const workflow = [stepKey('one'), ['workflow-requests', 'todo'], ['workflow-stats'], ['workbench-workflow-todo']];
  const menus = [['session-menus'], ['menus-all']];
  [...workflow, ...menus, stepKey('two')].forEach(key => client.setQueryData(key, 1));
  await refreshWorkflow(client, 'one');
  for (const key of workflow) assert.ok(client.getQueryState(key)?.isInvalidated);
  for (const key of menus) assert.equal(client.getQueryState(key)?.isInvalidated, false);
  await refreshMenus(client);
  for (const key of menus) assert.ok(client.getQueryState(key)?.isInvalidated);
  assert.equal(client.getQueryState(stepKey('two'))?.isInvalidated, false);
  client.clear();
});
