// 只在流水线创建的一次性 Compose 实例上变更种子账户；不保存密码、Cookie、截图或跟踪文件。
import { test, expect, type Page } from '@playwright/test';
import { randomBytes } from 'node:crypto';

test.use({ trace: 'off', screenshot: 'off', video: 'off' });
test.describe.configure({ retries: 0 });

/** 用真实表单登录，并等待登录请求成功，避免页面跳转时抢跑。 */
async function login(page: Page, password: string) {
  await page.locator('input[autocomplete=username]').fill('admin');
  await page.locator('input[autocomplete=current-password]').fill(password);
  const response = page.waitForResponse(r => r.url().endsWith('/api/auth/login'));
  await page.locator('button[type=submit]').click();
  expect((await response).status()).toBe(200);
  await expect(page).not.toHaveURL(/\/login/);
}

// 非专用环境不注册写入旅程。流水线显式打开时，未注入随机种子密码必须失败。
if (process.env.E2E_DISPOSABLE_COMPOSE === '1') {
  test('首次改密、重登、账单分页、真实导出和回收', async ({ page, baseURL }) => {
    expect(baseURL).toBe('http://127.0.0.1:8080');
    const seed = process.env.AUTH_DEV_PASSWORD;
    if (!seed) throw new Error('需要临时 Compose 种子密码');
    const changed = randomBytes(22).toString('hex') + '!Az9';
    await page.goto('/login');
    await login(page, seed);
    const modal = page.locator('.ant-modal');
    const fields = modal.locator('input[type=password]');
    await fields.nth(0).fill(seed);
    await fields.nth(1).fill(changed);
    await fields.nth(2).fill(changed);
    await modal.locator('.ant-modal-footer .ant-btn-primary').click();
    await expect(page).toHaveURL(/\/login/);
    await login(page, changed);
    const bills = await page.request.get('/api/system/tenants/bills/page?page=1&size=20');
    expect(bills.status()).toBe(200);
    expect((await bills.json()).data.page.size).toBe(20);
    const endpoint = '/api/system/export-tasks';
    const headers = { Origin: baseURL! };
    const result = await page.request.post(endpoint, { headers, data: { kind: 'system.users' } });
    expect(result.status()).toBe(200);
    const { id } = (await result.json()).data;
    expect(id).toBeTruthy();
    await expect.poll(async () => {
      const tasks = await page.request.get(endpoint + '?page=1&size=20');
      const rows: { id: string; status: string }[] = (await tasks.json()).data.data;
      return rows.find(row => row.id === id)?.status;
    }, { timeout: 30000 }).toBe('success');
    const file = await page.request.get(`${endpoint}/${id}/download`);
    expect(file.status()).toBe(200);
    expect((await file.body()).subarray(0, 4).toString('hex')).toBe('504b0304');
    expect((await page.request.delete(`${endpoint}/${id}`, { headers })).status()).toBe(200);
    expect((await page.request.get(`${endpoint}/${id}/download`)).status()).toBe(404);
  });
}
