// 真实浏览器 + 模拟 API：独立验证回滚、失败提示、分页与写入载荷；不作为真实后端验收。
import { test, expect, type Page, type Route } from '@playwright/test';

test.use({ channel: process.env.E2E_CHANNEL || undefined });

const ok = (route: Route, data: unknown) => route.fulfill({ json: { data } });
const fail = (route: Route, status: number) => route.fulfill({ status, json: { title: '测试响应', status } });
const list = (data: unknown[], total = data.length, page = 1) => ({
  data, page: { page, total, size: 20, hasNext: page * 20 < total },
});

/** 只模拟登录和导航，未声明业务接口不发送到真实服务器。 */
async function mock(page: Page, handle: (route: Route, url: URL) => Promise<void> | undefined) {
  await page.route('**/api/**', route => {
    const url = new URL(route.request().url());
    const result = handle(route, url);
    if (result) return result;
    switch (url.pathname) {
      case '/api/auth/me': return ok(route, { userId: 'u', username: 'test', tenantId: 't', permissions: ['*'], mustChangePassword: false });
      case '/api/system/plugins': return ok(route, [{ id: 'workflow' }, { id: 'crm' }]);
      case '/api/system/notices/unread-count': return ok(route, { count: 0 });
      default: return ok(route, []);
    }
  });
}

test('看板按全量汇总、分列翻页，键盘可用的阶段选择在冲突后回滚', async ({ page }) => {
  const writes: unknown[] = [];
  const card = { customerId: 'c', customerName: '示例客户', amountCents: 500, stage: 'initial', version: 7 };
  await mock(page, (route, url) => {
    if (url.pathname === '/api/crm/opportunities/stats') return ok(route, [{ stage: 'initial', count: 205, amountCents: 102500 }]);
    if (url.pathname === '/api/crm/opportunities') {
      const n = Number(url.searchParams.get('page'));
      if (url.searchParams.get('stage') !== 'initial') return fail(route, 400);
      return ok(route, list([{ ...card, id: String(n), name: '测试商机' + n }], 205, n));
    }
    if (url.pathname === '/api/crm/opportunities/1') {
      writes.push(route.request().postDataJSON());
      return fail(route, 409);
    }
  });
  await page.goto('/crm/board');
  const column = page.locator('.column').first();
  await expect(column.locator('.count')).toHaveText('205');
  await expect(column.getByText('示例客户')).toBeVisible();
  await column.getByText('加载更多').click();
  await expect(column.getByText('测试商机2')).toBeVisible();
  await column.locator('.ant-select-selector').first().click();
  await page.locator('.ant-select-item-option-content').getByText('方案/报价').click();
  await expect(page.getByText(/该商机已被他人修改/)).toBeVisible();
  await expect(column.getByText('测试商机1')).toBeVisible();
  expect(writes).toEqual([{ stage: 'proposal', expectedVersion: 7 }]);
});

test('工作台局部失败不影响待办，流程查询失败不当作单级，驳回冲突保留意见', async ({ page }) => {
  const writes: unknown[] = [];
  const request = { id: 'r', title: '会签测试', code: 'A001', status: 'pending', amountCents: 0,
    totalSteps: 2, availableActions: ['approve', 'reject'], version: 5, createdAt: '2026-12-01T10:00:00Z' };
  await mock(page, (route, url) => {
    if (url.pathname === '/api/crm/dashboard/summary' || url.pathname.endsWith('/steps')) return fail(route, 503);
    if (url.pathname === '/api/workflow/requests') return ok(route, list([request]));
    if (url.pathname.endsWith('/decide')) {
      writes.push(route.request().postDataJSON());
      return fail(route, 409);
    }
  });
  await page.goto('/');
  await expect(page.getByText('加载失败，请重试').first()).toBeVisible();
  await page.getByText('会签测试').click();
  const dialog = page.getByRole('dialog');
  await expect(dialog.getByText('加载失败，请重试')).toBeVisible();
  await expect(dialog.getByText(/为单级审批/)).toHaveCount(0);
  await dialog.locator('.ant-modal-close').click();
  await page.locator('.todo-list .ant-btn-dangerous').click();
  const submit = dialog.locator('.ant-modal-footer .ant-btn-primary');
  await submit.click();
  await expect(page.getByText('请填写驳回原因')).toBeVisible();
  expect(writes).toEqual([]);
  await dialog.locator('textarea').fill('请补充合同');
  await submit.click();
  await expect(dialog.getByText(/该审批单已被处理或变更/)).toBeVisible();
  await expect(submit).toBeDisabled();
  await expect(dialog.locator('textarea')).toHaveValue('请补充合同');
  expect(writes).toEqual([{ action: 'reject', note: '请补充合同', expectedVersion: 5 }]);
});

test('菜单移动只提交一次同级排序，并刷新当前会话导航', async ({ page }) => {
  const writes: unknown[] = [];
  let refreshed = false;
  await mock(page, (route, url) => {
    if (url.pathname === '/api/system/menus/all') return ok(route, ['a', 'b'].map((id, sort) => ({
      id, title: '菜单' + id, path: '/' + id, parentId: null, sort, visible: true,
    })));
    if (url.pathname === '/api/system/menus' && writes.length) refreshed = true;
    if (url.pathname === '/api/system/menus/reorder') {
      writes.push(route.request().postDataJSON());
      return ok(route, 2);
    }
  });
  await page.goto('/system/menus');
  await page.locator('.sort-cell').first().locator('button').nth(1).click();
  await expect.poll(() => refreshed).toBe(true);
  expect(writes).toEqual([{ parentId: null, expectedIds: ['a', 'b'], orderedIds: ['b', 'a'] }]);
});

test('商机列表不逐行查询客户，返回列表保留搜索与隐藏列，重置恢复', async ({ page }) => {
  const detailReads: string[] = [];
  const cards = ['1', '2'].map(id => ({ id, name: '报价' + id, customerId: 'c' + id,
    customerName: '关联客户' + id, amountCents: 500, stage: 'initial', version: 3 }));
  await mock(page, (route, url) => {
    if (url.pathname === '/api/crm/opportunities') return ok(route, list(cards.filter(c => c.name.includes(url.searchParams.get('keyword') ?? ''))));
    if (url.pathname === '/api/crm/opportunities/1') return ok(route, cards[0]);
    if (url.pathname.startsWith('/api/crm/customers/')) {
      detailReads.push(url.pathname);
      return ok(route, { id: 'c1', name: '关联客户1' });
    }
  });
  await page.goto('/crm/opportunities');
  await expect(page.getByText('关联客户2')).toBeVisible();
  expect(detailReads).toEqual([]);
  const search = page.getByPlaceholder('搜索商机名称');
  await search.fill('报价1');
  await search.press('Enter');
  await expect(page.getByText('报价2')).toHaveCount(0);
  await page.getByText('显示列').click();
  await page.locator('.ant-popover').getByText('客户', { exact: true }).click();
  await expect(page.getByText('关联客户1')).toHaveCount(0);
  await page.getByText('报价1', { exact: true }).click();
  await expect(page).toHaveURL(/opportunities\/1$/);
  await page.goBack();
  await expect(search).toHaveValue('报价1');
  await expect(page.getByText('报价1', { exact: true })).toBeVisible();
  await expect(page.getByText('关联客户1')).toHaveCount(0);
  await page.getByRole('button', { name: /重\s*置/ }).click();
  await expect(search).toHaveValue('');
  await expect(page.getByText('关联客户2')).toBeVisible();
});

test('客户合同加载失败不覆盖档案和商机，也不把应收显示为零', async ({ page }) => {
  let recovered = false;
  await mock(page, (route, url) => {
    if (url.pathname === '/api/crm/customers/c1') return ok(route, { id: 'c1', name: '甲方公司', status: 'active' });
    if (url.pathname.endsWith('/c1/opportunities')) return ok(route, [{ id: 'o', name: '关联商机', stage: 'initial' }]);
    if (url.pathname.endsWith('/c1/contracts')) return recovered ? ok(route, []) : fail(route, 503);
  });
  await page.goto('/crm/customers/c1');
  const error = page.locator('.ant-alert').filter({ hasText: '合同' });
  await expect(error).toContainText('加载失败，请重试');
  await expect(page.getByText('甲方公司').first()).toBeVisible();
  await expect(page.getByText('关联商机', { exact: true })).toBeVisible();
  await expect(page.locator('.kpi-row')).toHaveCount(0);
  recovered = true;
  await error.getByRole('button').click();
  await expect(page.locator('.kpi-row')).toBeVisible();
  await expect(error).toHaveCount(0);
});

test('普通编辑使用打开时的版本，已赢单冲突不重放旧阶段并保留输入', async ({ page }) => {
  const writes: unknown[] = [];
  const card = { id: 'one', name: '报价单', customerId: 'c1', customerName: '甲方', amountCents: 500 };
  await mock(page, (route, url) => {
    if (url.pathname === '/api/crm/opportunities') return ok(route, list([{ ...card,
      stage: writes.length ? 'won' : 'initial', version: writes.length ? 9 : 8 }]));
    if (url.pathname === '/api/crm/customers') return ok(route, list([{ id: 'c1', name: '甲方' }]));
    if (url.pathname === '/api/crm/customers/c1') return ok(route, { id: 'c1', name: '甲方' });
    if (url.pathname === '/api/crm/opportunities/one') {
      writes.push(route.request().postDataJSON());
      return fail(route, 409);
    }
  });
  await page.goto('/crm/opportunities');
  await page.getByRole('button', { name: /编\s*辑/ }).first().click();
  const dialog = page.getByRole('dialog');
  const name = dialog.getByPlaceholder('例如：华东区年度采购');
  await name.fill('未保存的新名称');
  const submit = dialog.locator('.ant-modal-footer .ant-btn-primary');
  await submit.click();
  await expect(dialog.getByText(/商机已变化/)).toBeVisible();
  await expect(submit).toBeDisabled();
  await expect(name).toHaveValue('未保存的新名称');
  expect(writes).toEqual([{ name: '未保存的新名称', amountCents: 500, stage: 'initial', expectedVersion: 8 }]);
});
