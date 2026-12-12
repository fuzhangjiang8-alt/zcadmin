// 菜单标题本地化：内置未改名才翻译，改名/自建菜单保持原样，且不修改原数据。
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { localizeMenuTitle, localizeMenuTree } from '../src/components/layout/menu-i18n.ts';

const t = (key: string) => `tr:${key}`;

test('内置菜单且标题为默认中文时替换为译文', () => {
  assert.equal(localizeMenuTitle('/system/users', '用户管理', t), 'tr:nav.users');
});

test('租户改过名或自建菜单保持原样', () => {
  assert.equal(localizeMenuTitle('/system/users', '员工账号', t), '员工账号');
  assert.equal(localizeMenuTitle('/custom/report', '自定义报表', t), '自定义报表');
});

test('递归处理子菜单且不修改原对象', () => {
  const tree = [{ id: '1', title: '系统管理', path: '/system', icon: null, children: [
    { id: '2', title: '角色管理', path: '/system/roles', icon: null, children: [] },
  ] }];
  const out = localizeMenuTree(tree, t);
  assert.equal(out[0].title, 'tr:nav.system');
  assert.equal(out[0].children[0].title, 'tr:nav.roles');
  assert.equal(tree[0].title, '系统管理');
});
