// 交付回归：真实页面配合拦截的测试数据，不操作业务账户。
import { test, expect } from '@playwright/test';
import { mock, ok } from './system-mock';

test.use({ channel: process.env.E2E_CHANNEL || undefined });

test('授权并发冲突保留选择，主动重载后采用最新快照', async ({ page }) => {
  await mock(page);
  let conflict = false;
  await page.route('**/api/system/roles/r/permissions', route => {
    if (route.request().method() === 'GET') return ok(route, conflict ? ['b'] : ['a']);
    conflict = true;
    return route.fulfill({ status: 409, json: { detail: 'changed' } });
  });
  await page.goto('/system/roles');
  await page.locator('.row-more').click();
  await page.locator('.row-more-menu').getByText('授权').click();
  await page.getByText('编辑用户').click();
  const save = page.locator('.ant-drawer-open').getByRole('button', { name: /保\s*存/ });
  await save.click();
  await expect(page.getByText(/其他管理员已修改绑定/)).toBeVisible();
  await expect(page.locator('.changes')).toHaveText('已选 2 项 · 新增 1 · 移除 0');
  await expect(save).toBeDisabled();
  await page.getByText('放弃本次修改并重新加载').click();
  await expect(page.locator('.changes')).toHaveText('已选 1 项 · 新增 0 · 移除 0');
  await expect(page.getByText(/其他管理员已修改绑定/)).toHaveCount(0);
});

test('导出截断可见，重试保留审计条件且取消前需要确认', async ({ page }) => {
  const state = await mock(page);
  const filters = { resourceType: 'user', ip: '192.0.2.1', userAgent: 'test', from: '2026-01-01T00:00:00Z' };
  const data = ['failed', 'success', 'running'].map((status, i) => ({
    id: 'e' + i, status, kind: 'system.audit', attempts: 1, truncated: i === 1, keyword: 'login', filters,
  }));
  await page.route('**/api/system/export-tasks?*', route => ok(route, { data, page: { page: 1, size: 20, total: 3 } }));
  await page.goto('/system/exports');
  await expect(page.getByText('仅前 2 万行').first()).toBeVisible();
  await page.getByRole('button', { name: /重\s*试/ }).first().click();
  await expect.poll(() => state.writes).toEqual([['/api/system/export-tasks', { kind: 'system.audit', keyword: 'login', ...filters }]]);
  await page.getByText('取消任务').first().click();
  await expect(page.getByText(/确定取消并移除此任务/)).toBeVisible();
  expect(state.writes).toHaveLength(1);
});

test('运维探针展示真实失败原因和最近任务水位', async ({ page }) => {
  await mock(page);
  await page.route('**/api/system/ops/overview*', route => ok(route, {
    server: { version: 'test', uptimeSecs: 60 }, traffic: { totalRequests: 1 }, routes: [],
    probes: [{ key: 'jobs', status: 'unhealthy', latencyMs: 2, summary: 'jobFailed' }],
  }));
  await page.route('**/api/system/ops/detail/jobs', route => ok(route, {
    section: 'jobs', status: 'unhealthy', items: [], runs: [{ jobKey: 'storage_gc', periodKey: '2026-01-01',
      status: 'failed', startedAt: '2026-01-01T00:01:02Z', elapsedMs: 123, stale: true }],
  }));
  await page.goto('/system/ops');
  await page.getByText('最近周期有任务失败').click();
  const drawer = page.locator('.ant-drawer-open');
  await expect(drawer.getByText('存储回收')).toBeVisible();
  await expect(drawer.getByText('超时')).toBeVisible();
  await expect(drawer.getByText('2026-01-01 00:01:02')).toBeVisible();
});

test('账单使用分页，收款响应丢失后手工重试沿用编号与余额', async ({ page }) => {
  await mock(page);
  const entries: { requestId: string; amountCents: number }[] = [];
  const bill = { id: 'b', tenantName: '测试组织', billMonth: '2026-01-01', currency: 'CNY', status: 'issued',
    usageSource: 'live', avgUsers: 5, totalCents: 500, paidCents: 100 };
  await page.route('**/api/system/tenants/bills/page?*', route => ok(route, {
    data: [bill], page: { page: 1, size: 20, total: 1 },
  }));
  await page.route('**/api/system/tenants/bills/b/payments', route => {
    entries.push(route.request().postDataJSON());
    return entries.length === 1 ? route.fulfill({ status: 503, json: { detail: '请重试' } }) : ok(route, {});
  });
  await page.goto('/system/tenants');
  await page.getByRole('button', { name: /计\s*费/ }).first().click();
  await page.getByText('账单', { exact: true }).click();
  await expect(page.getByText('实时估算')).toBeVisible();
  await page.getByRole('button', { name: /^收\s*款$/ }).click();
  const confirm = page.locator('.ant-modal').filter({ hasText: '登记收款' }).locator('.ant-modal-footer .ant-btn-primary');
  await confirm.click();
  await expect.poll(() => entries.length).toBe(1);
  await confirm.click();
  await expect.poll(() => entries.length).toBe(2);
  expect(entries[0].requestId).toHaveLength(36);
  expect(entries[0].amountCents).toBe(400);
  expect(entries[1]).toEqual(entries[0]);
});

test('草稿确认携带版本，快照缺日显示提示，发生冲突后重查', async ({ page }) => {
  await mock(page);
  let reads = 0;
  let sent: unknown;
  const bill = { id: 'check', tenantName: '月末核对', billMonth: '2026-01-01', currency: 'CNY', status: 'draft',
    usageSource: 'snapshot', snapshotDays: 1, monthDays: 31, avgUsers: 5, totalCents: 500, paidCents: 0 };
  await page.route('**/api/system/tenants/bills/page?*', route => ok(route, {
    data: [{ ...bill, version: ++reads }], page: { page: 1, size: 10, total: 1 },
  }));
  await page.route('**/api/system/tenants/bills/check/status', route => {
    sent = route.request().postDataJSON();
    return route.fulfill({ status: 409, json: { detail: '账单已变化' } });
  });
  await page.goto('/system/tenants');
  await page.getByRole('button', { name: /计\s*费/ }).first().click();
  await page.getByText('账单', { exact: true }).click();
  await expect(page.getByText('1/31 天 · 3%')).toBeVisible();
  const version = reads;
  await page.getByRole('button', { name: /^出\s*账$/ }).click();
  await expect(page.getByText(/快照不足整月/)).toBeVisible();
  await page.locator('.ant-modal-confirm .ant-btn-primary').click();
  await expect.poll(() => sent).toEqual({ status: 'issued', expectedVersion: version });
  await expect.poll(() => reads).toBeGreaterThan(version);
});

test('补账按选中范围排队，任务可取消，收退款明细按单号分页', async ({ page }) => {
  await mock(page);
  const writes: string[] = [];
  let status = '';
  await page.route('**/api/system/tenants/bills/page?*', route => ok(route, {
    data: [{ id: 'b', tenantName: '测试组织', billMonth: '2026-01-01', currency: 'CNY', status: 'paid',
      usageSource: 'snapshot', snapshotDays: 31, monthDays: 31, version: 3, totalCents: 500, paidCents: 500 }],
    page: { page: 1, size: 10, total: 1 },
  }));
  await page.route('**/api/system/tenants/bills/b/payments/page?*', route => ok(route, {
    data: [{ id: 'payment-1', amountCents: 500, reference: 'sample-receipt', kind: 'payment' }],
    page: { page: 1, size: 10, total: 1 },
  }));
  await page.route('**/api/system/tenants/bills/backfills**', route => {
    if (route.request().method() === 'POST') {
      writes.push(route.request().url().split('bills/')[1]);
      status = writes.length === 1 ? 'pending' : 'cancelled';
      return ok(route, {});
    }
    return ok(route, status ? [{ id: 'job', status, startMonth: '2026-01-01', endMonth: '2026-03-01',
      nextMonth: '2026-01-01', generated: 0, attempts: 0, updatedAt: '2026-03-01T10:00:00Z' }] : []);
  });
  await page.goto('/system/tenants');
  await page.getByRole('button', { name: /计\s*费/ }).first().click();
  await page.getByText('账单', { exact: true }).click();
  await page.getByText('收退款明细', { exact: true }).click();
  await expect(page.getByText('sample-receipt')).toBeVisible();
  await page.locator('.ant-modal').filter({ hasText: 'sample-receipt' }).locator('.ant-modal-close').click();
  await page.getByText('补账与任务进度').click();
  await page.getByLabel('起始账期').fill('2026-01');
  await page.getByLabel('结束账期').fill('2026-03');
  await page.getByText('提交补账').click();
  await page.locator('.ant-modal-confirm .ant-btn-primary').click();
  await expect.poll(() => writes).toEqual(['backfills?from=2026-01&to=2026-03']);
  await page.getByText('取消任务', { exact: true }).click();
  await page.locator('.ant-modal-confirm .ant-btn-primary').click();
  await expect.poll(() => writes[1]).toBe('backfills/job/cancel');
  await expect(page.getByText('继续补账')).toBeVisible();
});

test('客户导出沿用搜索条件，超限保留页面和筛选', async ({ page }) => {
  await mock(page);
  await page.route('**/api/system/plugins', route => ok(route, [{ id: 'crm' }]));
  await page.route('**/api/crm/customers?*', route => ok(route, { data: [], page: { page: 1, size: 10, total: 0 } }));
  await page.route('**/api/crm/customers/export**', route =>
    route.fulfill({ status: 422, json: { detail: '客户超过 5000 行，请按名称、来源或行业筛选后分批导出' } }));
  await page.goto('/crm/customers');
  const search = page.getByPlaceholder('搜索客户编码 / 名称');
  await search.fill('示例客户');
  await search.press('Enter');
  const request = page.waitForRequest(r => new URL(r.url()).pathname === '/api/crm/customers/export');
  await page.getByRole('button', { name: /导\s*出/ }).click();
  expect(new URL((await request).url()).searchParams.get('keyword')).toBe('示例客户');
  await expect(page.getByText(/客户超过 5000 行/)).toBeVisible();
  await expect(search).toHaveValue('示例客户');
});
