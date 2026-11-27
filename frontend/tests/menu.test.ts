// =============================================================================
// 侧边栏菜单解析的单元测试
//
// 只测纯逻辑：菜单命中（高亮/面包屑）与图标解析（后端 key → 组件）。
// 不覆盖渲染结果——样式与布局仍需浏览器验收。
// =============================================================================

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { findMenuHit } from '../src/components/layout/menu.ts';
import type { MenuNode } from '../src/components/layout/menu.ts';
import { DEFAULT_MENU_ICON, resolveMenuIcon } from '../src/components/layout/menu-icons.ts';
import { HomeOutlined, SettingOutlined, TeamOutlined } from '@ant-design/icons-vue';

function node(patch: Partial<MenuNode> & { id: string; path: string }): MenuNode {
  return { title: patch.path, icon: null, children: [], ...patch } as MenuNode;
}

const menus: MenuNode[] = [
  node({ id: 'home', path: '/', title: '工作台', icon: 'home' }),
  node({
    id: 'system',
    path: '/system',
    title: '系统管理',
    icon: 'setting',
    children: [
      node({ id: 'users', path: '/system/users', title: '用户管理', icon: 'team' }),
      node({ id: 'roles', path: '/system/roles', title: '角色管理', icon: 'safety' }),
    ],
  }),
  node({
    id: 'crm',
    path: '/crm',
    title: 'CRM',
    children: [node({ id: 'customers', path: '/crm/customers', title: '客户' })],
  }),
];

test('精确命中菜单并带回祖先链', () => {
  const hit = findMenuHit(menus, '/system/users');
  assert.equal(hit?.node.title, '用户管理');
  assert.deepEqual(
    hit?.ancestors.map((n) => n.path),
    ['/system'],
  );
});

test('详情页按最长前缀归到所属列表页', () => {
  const hit = findMenuHit(menus, '/crm/customers/8f1c');
  assert.equal(hit?.node.path, '/crm/customers');
  assert.deepEqual(
    hit?.ancestors.map((n) => n.path),
    ['/crm'],
  );
});

test('根路径只认全等，不会兜住所有路由', () => {
  assert.equal(findMenuHit(menus, '/')?.node.path, '/');
  assert.equal(findMenuHit(menus, '/unknown/page'), null);
});

test('路径只做整段前缀匹配，不误伤同前缀兄弟路径', () => {
  assert.equal(findMenuHit([node({ id: 'x', path: '/system/users' })], '/system/users-export'), null);
});

test('菜单为空时不命中', () => {
  assert.equal(findMenuHit([], '/system/users'), null);
});

test('后端 icon key 命中时优先于路径', () => {
  assert.equal(resolveMenuIcon('home', '/whatever'), HomeOutlined);
  assert.equal(resolveMenuIcon(' team ', '/whatever'), TeamOutlined);
});

test('icon 缺失或为未知 key 时回退到路径映射', () => {
  assert.equal(resolveMenuIcon(null, '/system'), SettingOutlined);
  assert.equal(resolveMenuIcon(undefined, '/system/users'), TeamOutlined);
  assert.equal(resolveMenuIcon('no-such-icon', '/'), HomeOutlined);
});

test('icon 与路径都认不出时用默认图标', () => {
  assert.equal(resolveMenuIcon(null, '/nowhere'), DEFAULT_MENU_ICON);
  assert.equal(resolveMenuIcon('no-such-icon', '/nowhere'), DEFAULT_MENU_ICON);
});
