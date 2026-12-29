// 系统管理：真实浏览器配合模拟 API 检查导航、操作边界和保存载荷，不依赖真实账号。
import { test, expect } from '@playwright/test';
import { mock, ok, start } from './system-mock';

test.use({ channel: process.env.E2E_CHANNEL || undefined });

test('快捷键定位开户表单，消费一次性参数但不创建用户', async ({ page }) => {
  const state = await mock(page);
  await start(page);
  await page.keyboard.press('Control+k');
  const field = page.locator('.find');
  await expect(field).toBeFocused();
  await field.fill('开户');
  await expect(page.locator('[role=option][aria-selected=true]')).toContainText('新建用户');
  await field.press('Enter');
  await expect(page.locator('.ant-modal-title').getByText('新建用户', { exact: true })).toBeVisible();
  await expect(page).toHaveURL(/\/system\/users$/);
  expect(state.writes).toEqual([]);
});

test('只读用户没有快捷新建、越权菜单搜索结果或直接入口', async ({ page }) => {
  const state = await mock(page, ['system:user:list']);
  await page.goto('/system/users?create=1');
  await expect(page.getByText('当前登录账号')).toBeVisible();
  await expect(page).toHaveURL(/\/system\/users$/);
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await page.locator('.jump').click();
  const field = page.locator('.find');
  await field.fill('用户');
  await expect(page.getByRole('option').filter({ hasText: '用户管理' })).toBeVisible();
  await expect(page.getByRole('option').filter({ hasText: '新建用户' })).toHaveCount(0);
  await field.fill('角色');
  await expect(page.getByRole('option')).toHaveCount(0);
  expect(state.writes).toEqual([]);
});

test('列表延迟搜索，跨页记住条件和行距，清筛选不重置视图', async ({ page }) => {
  await mock(page);
  await start(page);
  const search = page.getByPlaceholder('搜索用户名 / 显示名');
  await page.getByLabel('表格设置').click();
  await page.locator('.prefs').getByText('紧凑行距').click();
  await page.locator('.prefs').getByText('邮箱').click();
  await search.fill('nobody');
  await expect(page.getByText('没有符合条件的记录')).toBeVisible();
  await page.locator('.ant-menu-item').getByText('角色管理').click();
  await expect(page.getByText('运营组')).toBeVisible();
  await page.goBack();
  await expect(search).toHaveValue('nobody');
  await page.getByText('清除筛选').click();
  await expect(page.getByText('当前登录账号')).toBeVisible();
  await expect(page.locator('.ant-table-small')).toBeVisible();
  await expect(page.getByRole('columnheader', { name: '邮箱' })).toHaveCount(0);
});

test('请求失败可直接重试，停用自己不可点，取消停用不写入', async ({ page }) => {
  const state = await mock(page);
  state.fail = true;
  await page.goto('/system/users');
  const retry = page.locator('.failure button');
  await expect(retry).toBeVisible();
  state.fail = false;
  await retry.click();
  const disable = page.locator('tbody .ant-btn-dangerous');
  await expect(disable.first()).toBeDisabled();
  await disable.last().click();
  await expect(page.locator('.ant-modal-confirm')).toContainText('sam');
  await page.locator('.ant-modal-confirm').getByRole('button', { name: /取\s*消/ }).click();
  expect(state.writes).toEqual([]);
});

test('授权搜索只过滤显示项，写入时保留搜索外的原绑定', async ({ page }) => {
  const state = await mock(page);
  await page.goto('/system/roles');
  await page.locator('.row-more').click();
  await page.locator('.row-more-menu').getByText('授权').click();
  await page.getByPlaceholder('搜索名称、编码或分组').fill('user:edit');
  await page.getByText('编辑用户').click();
  await expect(page.locator('.changes')).toHaveText('已选 2 项 · 新增 1 · 移除 0');
  await page.locator('.ant-drawer-open').getByRole('button', { name: /保\s*存/ }).click();
  await expect.poll(() => state.writes).toEqual([['/api/system/roles/r/permissions', { ids: ['a', 'b'], expectedIds: ['a'] }]]);
});

test('窄屏用抽屉切换三级菜单，页面无整体横向溢出', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await mock(page);
  await start(page);
  const more = page.locator('.row-more').last();
  await expect(more).toBeInViewport();
  await more.click();
  await expect(page.locator('.row-more-menu').getByText('停用')).toBeVisible();
  await page.getByText('当前登录账号').click();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await page.locator('.icon-btn').first().click();
  await page.locator('.ant-drawer-open .ant-menu-item').getByText('角色管理').click();
  await expect(page.getByText('运营组')).toBeVisible();
  await expect(page.locator('.ant-drawer-open')).toHaveCount(0);
});

test('岗位分页保留未加载绑定，第二页勾选可见且提交使用 postIds', async ({ page }) => {
  const state = await mock(page);
  await start(page);
  await page.locator('.row-more').last().click();
  await page.locator('.row-more-menu').getByText('岗位').click();
  await page.getByText('岗位1', { exact: false }).click();
  await expect(page.locator('.changes')).toHaveText('已选 2 项 · 新增 1 · 移除 0');
  await page.getByText('加载更多岗位').click();
  await expect(page.getByRole('checkbox', { name: /岗位2/ })).toBeChecked();
  await page.getByRole('dialog').getByRole('button', { name: /保\s*存/ }).click();
  await expect.poll(() => state.writes).toEqual([['/api/system/users/sam/posts', { postIds: ['p2', 'p1'], expectedIds: ['p2'] }]]);
});

test('编辑有脱敏资料的账号时，对清空字段做明确确认，取消保留表单', async ({ page }) => {
  const state = await mock(page);
  await start(page);
  await page.getByRole('button', { name: /编\s*辑/ }).last().click();
  await expect(page.getByText(/部分联系方式已脱敏/)).toBeVisible();
  await page.getByRole('dialog').getByRole('button', { name: /保\s*存/ }).click();
  await expect(page.locator('.ant-modal-confirm')).toContainText('邮箱');
  await page.locator('.ant-modal-confirm').getByRole('button', { name: /取\s*消/ }).click();
  await expect(page.getByRole('dialog').getByRole('button', { name: /保\s*存/ })).toBeEnabled();
  expect(state.writes).toEqual([]);
});

// 分组冒烟检查：带快捷参数打开时不自动保存，不吞掉无关参数，也不发出重复导航。
for (const paths of [['roles', 'posts', 'depts', 'menus'], ['configs', 'dicts', 'notices', 'tenants']]) {
  test('新建入口只打开表单：' + paths.join('、'), async ({ page }) => {
    const state = await mock(page);
    const errors: string[] = [];
    page.on('pageerror', err => errors.push(err.message));
    for (const name of paths) {
      const target = '/system/' + name;
      await page.goto(target + '?create=1&from=menu');
      await expect(page.getByRole('dialog')).toBeVisible();
      await expect(page).toHaveURL(target + '?from=menu');
      await expect(page.locator('.tools')).toBeAttached();
    }
    expect(state.writes).toEqual([]);
    expect(errors).toEqual([]);
  });
}

test('文件、会话和导出任务空列表仍有可用的刷新和表格设置', async ({ page }) => {
  await mock(page);
  for (const name of ['files', 'sessions', 'exports']) {
    await page.goto('/system/' + name);
    await expect(page.getByText('暂时没有记录')).toBeVisible();
    await expect(page.getByLabel('表格设置')).toBeEnabled();
    await expect(page.locator('.tools').getByLabel('刷新')).toBeEnabled();
  }
});

test('审计查询保存已选时间范围、IP 条件，手动刷新保持参数，清除后回到第一页', async ({ page }) => {
  await mock(page);
  const requests: URLSearchParams[] = [];
  await page.route('**/api/system/audit-logs/stats*', route => ok(route, { total: 0, byAction: [] }));
  await page.route('**/api/system/audit-logs?*', route => {
    const params = new URL(route.request().url()).searchParams;
    requests.push(params);
    const data = params.has('ip') || params.has('from') ? [] : [{ id: 'log', resourceId: 'original-row',
      resourceType: 'user', action: 'system.user.update', result: 'success', createdAt: '2026-01-03T08:30:00Z' }];
    return ok(route, { data, page: { page: 1, total: data.length, size: 20, hasNext: false } });
  });
  await page.goto('/system/audit');
  await expect(page.getByText('original-row')).toBeVisible();
  await page.getByPlaceholder('来源 IP').fill('127.0.0.1');
  await expect.poll(() => requests.at(-1)?.get('ip')).toBe('127.0.0.1');
  const picker = page.locator('.ant-picker-range input');
  await picker.first().click();
  await picker.first().fill('2026-01-03 00:00:00');
  await picker.first().press('Enter');
  await picker.last().fill('2026-01-04 00:00:00');
  await picker.last().press('Enter');
  await expect.poll(() => requests.at(-1)?.get('from')).toBe(new Date('2026-01-03T00:00:00').toISOString());
  const count = requests.length;
  await page.locator('.tools').getByLabel('刷新').click();
  await expect.poll(() => requests.length).toBe(count + 1);
  expect(requests.at(-1)?.get('to')).toBe(new Date('2026-01-04T00:00:00').toISOString());
  await expect(page.getByText('没有符合条件的记录')).toBeVisible();
  await page.getByText('清除筛选').click();
  // 清除后可直接命中同会话的未筛选缓存；先检查结果，再主动刷新验证实际请求条件。
  await expect(page.getByText('original-row')).toBeVisible();
  await expect(page.getByPlaceholder('来源 IP')).toHaveValue('');
  await expect(picker.first()).toHaveValue('');
  await expect(picker.last()).toHaveValue('');
  await page.locator('.tools').getByLabel('刷新').click();
  await expect.poll(() => requests.at(-1)?.toString()).toBe('page=1&size=20');
});

test('安全概览失败不显示零风险和虚假的 MFA 结论，通知仍可阅读', async ({ page }) => {
  await mock(page);
  await page.route('**/api/system/security-center', route => route.fulfill({ status: 503, json: { status: 503 } }));
  await page.route('**/api/system/notifications', route => ok(route, [{ id: 'm', title: '独立通知', read: true }]));
  await page.goto('/system/security');
  await expect(page.getByText('安全中心数据加载失败')).toBeVisible();
  await expect(page.locator('.stat-value')).toHaveCount(0);
  await expect(page.getByText('全部超级管理员都已启用 MFA')).toHaveCount(0);
  await expect(page.getByText('独立通知')).toBeVisible();
});

test('运维探针可用键盘打开，失败后原地重试', async ({ page }) => {
  await mock(page);
  await page.route('**/api/system/ops/overview*', route => ok(route, {
    server: { version: 'test', uptimeSecs: 60 }, traffic: { totalRequests: 1 }, routes: [],
    probes: [{ key: 'runtime', status: 'ok', latencyMs: 2 }],
  }));
  let fail = true;
  await page.route('**/api/system/ops/detail/runtime', route => fail
    ? route.fulfill({ status: 503, json: { status: 503 } }) : ok(route, { items: [{ label: '环境', value: '运行时测试', level: 'ok' }] }));
  await page.goto('/system/ops');
  await page.locator('.probe-card').press('Enter');
  const drawer = page.locator('.ant-drawer-open');
  await expect(drawer.getByText('加载失败，请重试')).toBeVisible();
  fail = false;
  await drawer.locator('.ant-alert button').click();
  await expect(drawer.getByText('运行时测试')).toBeVisible();
});

test('导入默认仅校验，结果页明确提示未写入', async ({ page }) => {
  await mock(page);
  const modes: (string | null)[] = [];
  await page.route('**/api/system/users/import?*', route => {
    modes.push(new URL(route.request().url()).searchParams.get('dryRun'));
    return ok(route, { total: 1, success: 1, failed: 0, errors: [] });
  });
  await start(page);
  await page.getByRole('button', { name: /导\s*入/ }).click();
  await expect(page.getByRole('checkbox', { name: '仅校验' })).toBeChecked();
  await page.locator('.ant-modal input[type=file]').setInputFiles({ name: 'sample.xlsx', mimeType: 'application/octet-stream', buffer: Buffer.from('mock') });
  await expect(page.locator('.ant-modal').getByText('文件校验完成，未写入用户。')).toBeVisible();
  expect(modes).toEqual(['true']);
});

test('角色的自定义范围自动预览，无需手动选择示例部门；同名部门按上级区分', async ({ page }) => {
  const state = await mock(page);
  await page.route('**/api/system/depts', route => ok(route, ['北区', '南区'].map((name, i) => ({
    id: 'group' + i, name, children: [{ id: 'd' + i, name: '运营部', children: [] }],
  }))));
  await page.route('**/api/system/roles/r/scope-preview', route => ok(route, {
    dataScope: 'custom', description: '指定部门', visibleDeptIds: ['d0'], userCount: 6,
  }));
  await page.route('**/api/system/roles/r/depts', route => route.request().method() === 'GET' ? ok(route, ['d0']) : route.fallback());
  await page.goto('/system/roles');
  await page.locator('.row-more').click();
  await page.locator('.row-more-menu').getByText('数据范围').click();
  await expect(page.locator('.scope-depts')).toContainText('北区 / 运营部');
  await expect(page.getByRole('dialog').getByRole('combobox')).toHaveCount(0);
  await page.locator('.ant-modal-close').click();
  await page.locator('.row-more').click();
  await page.locator('.row-more-menu').getByText('指定部门').click();
  await page.getByPlaceholder('搜索名称、编码或分组').fill('南区 / 运营部');
  await page.getByText('南区 / 运营部').click();
  await page.getByRole('dialog').getByRole('button', { name: /保\s*存/ }).click();
  await expect.poll(() => state.writes).toEqual([['/api/system/roles/r/depts', { deptIds: ['d0', 'd1'], expectedIds: ['d0'] }]]);
});

test('导出不支持状态筛选，取消范围确认不会创建任务', async ({ page }) => {
  const state = await mock(page);
  await start(page);
  await page.locator('.page-card-filters .ant-select').click();
  await page.locator('.ant-select-item-option').first().click();
  await page.getByRole('button', { name: /导\s*出/ }).click();
  await expect(page.locator('.ant-modal-confirm')).toContainText('不包含状态条件');
  await page.locator('.ant-modal-confirm').getByRole('button', { name: /取\s*消/ }).click();
  expect(state.writes).toEqual([]);
});
