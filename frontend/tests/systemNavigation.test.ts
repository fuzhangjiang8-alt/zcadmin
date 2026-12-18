// 纯导航规则：只从传入集合中排序和筛选，不合成未授权目的地。
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { searchPages } from '../src/i18n/menu-search.ts';
import { menuPages, relatedPaths } from '../src/features/system/navigation.ts';

const users = { id: 'u', path: '/system/users', title: '账号管理', icon: null, children: [] };
const roles = { ...users, id: 'r', path: '/system/roles', title: '角色管理' };
const pages = menuPages([{ ...users, id: 's', path: '/system', title: '系统', children: [
  { ...users, id: 'o', path: '/org', title: '组织', children: [users, roles] },
] }]);
const create = { ...pages[0], title: '新建用户', create: true };

test('嵌套菜单只编入叶节点，同名项保留完整层级', () => {
  assert.deepEqual(pages.map(page => page.path), [users.path, roles.path]);
  assert.equal(pages[1].parent, '系统 / 组织');
});

test('支持多词、路径、英文及意图检索，普通查询优先页面', () => {
  const all = [create, ...pages];
  assert.equal(searchPages(all, '组织 授权')[0], pages[1]);
  assert.equal(searchPages(all, '/system/users')[0], pages[0]);
  assert.equal(searchPages(all, 'ACCOUNT')[0], pages[0]);
  for (const word of ['开户', '入职', '添加员工', 'New User', 'CREATE account']) {
    assert.deepEqual(searchPages(all, word), [create]);
  }
});

test('没有新建权限时不把请求改成打开列表；没有菜单时不返回结果', () => {
  assert.deepEqual(searchPages(pages, '新建用户'), []);
  assert.deepEqual(searchPages([], '角色'), []);
  assert.deepEqual(searchPages(pages, '无匹配'), []);
});

test('相关功能去重，排除当前路径且不为未知插件添加关联', () => {
  const related = relatedPaths('/system/sessions');
  assert.ok(related.includes('/system/audit') && related.includes(users.path));
  assert.equal(new Set(related).size, related.length);
  assert.ok(!related.includes('/system/sessions'));
  assert.deepEqual(relatedPaths('/custom'), []);
});
