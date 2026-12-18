// 只用于系统管理浏览器测试：所有 API 均在本地拦截，不读取真实身份或提交业务数据。
import type { Page, Route } from '@playwright/test';
import { expect } from '@playwright/test';

const menus = [{ id: 'root', title: '系统管理', path: '/system', icon: null, children: [
  { id: 'org', title: '组织与人员', path: '/org', icon: null, children: [
    { id: 'users', title: '用户管理', path: '/system/users', icon: null, children: [] },
    { id: 'roles', title: '角色管理', path: '/system/roles', icon: null, children: [] },
  ] },
] }];
const users = ['admin', 'sam'].map(username => ({ id: username, username, displayName: username,
  status: 'active', email: 'sa***@example.test', isSuper: false, createdAt: '2026-01-01T00:00:00Z' }));
export const ok = (route: Route, data: unknown) => route.fulfill({ json: { data } });

/** 只接收模拟调用，收集写请求，防止应为纯界面操作的动作修改业务数据。 */
export async function mock(page: Page, permissions = ['*']) {
  const writes: unknown[] = [];
  const state = { fail: false, writes };
  // 仅拦截根路径 API，开发服务器还会加载 /src/api/*.ts 模块。
  await page.route(url => url.pathname.startsWith('/api/'), route => {
    const req = route.request();
    const url = new URL(req.url());
    if (req.method() !== 'GET') {
      writes.push([url.pathname, req.postDataJSON()]);
      return ok(route, null);
    }
    switch (url.pathname) {
      case '/api/auth/me': return ok(route, { userId: 'admin', username: 'admin', tenantId: 't', permissions, mustChangePassword: false });
      case '/api/system/notices/unread-count': return ok(route, { count: 0 });
      case '/api/system/menus': return ok(route, menus);
      case '/api/system/users': {
        if (state.fail) return route.fulfill({ status: 503, json: { title: '稍后重试', status: 503 } });
        const data = users.filter(user => user.username.includes(url.searchParams.get('keyword') ?? ''));
        return ok(route, { data, page: { page: 1, total: data.length, size: 20, hasNext: false } });
      }
      case '/api/system/roles': return ok(route, [{ id: 'r', name: '运营组', code: 'ops', dataScope: 'custom', isSystem: false }]);
      case '/api/system/permissions': return ok(route, [
        { id: 'a', name: '查看部门', code: 'dept:list', plugin: 'system' },
        { id: 'b', name: '编辑用户', code: 'user:edit', plugin: 'system' },
      ]);
      case '/api/system/configs':
      case '/api/system/notices':
      case '/api/system/files':
      case '/api/system/export-tasks': return ok(route, { data: [], page: { page: 1, total: 0, size: 20, hasNext: false } });
      case '/api/system/posts': {
        const n = Number(url.searchParams.get('page'));
        return ok(route, { data: [{ id: 'p' + n, name: '岗位' + n, code: 'job' + n }],
          page: { page: n, size: 200, total: 201, hasNext: n === 1 } });
      }
      case '/api/system/users/sam/posts': return ok(route, ['p2']);
      case '/api/system/roles/r/permissions': return ok(route, ['a']);
      default: return ok(route, []);
    }
  });
  return state;
}

export const start = async (page: Page) => {
  await page.goto('/system/users');
  await expect(page.getByText('当前登录账号')).toBeVisible();
};
