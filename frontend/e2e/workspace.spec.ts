// 使用隔离的浏览器上下文和模拟 API 验证工作空间，不提交真实账户或租户数据。
import { test, expect } from '@playwright/test';
import { mock, ok, start } from './system-mock';

test.use({ channel: process.env.E2E_CHANNEL || undefined });

test('星标同步到侧栏、工作台和快捷导航；切换语言不丢失，刷新清空', async ({ page }) => {
  const state = await mock(page, ['system:user:list']);
  await start(page);
  await page.getByRole('button', { name: '添加到常用' }).click();
  await expect(page.locator('.favorites a')).toHaveText('用户管理');
  await page.locator('.brand').click();
  await expect(page.locator('.shortcuts a')).toHaveText(['用户管理']);
  await page.keyboard.press('Control+k');
  await expect(page.locator('.results .label').first()).toHaveText('常用页面');
  await expect(page.getByRole('option')).toHaveCount(1);
  await page.locator('.find').press('Escape');
  await page.locator('.language').click();
  await expect(page.locator('.shortcuts a')).toHaveText(['Users']);
  await page.locator('.favorites a').click();
  await expect(page.locator('.star')).toHaveAttribute('aria-pressed', 'true');
  await page.locator('.star').click();
  await expect(page.locator('.favorites')).toHaveCount(0);
  await page.locator('.star').click();
  await page.reload();
  await expect(page.locator('.star')).toHaveAttribute('aria-pressed', 'false');
  expect(state.writes).toEqual([]);
});

test('窄屏折叠保留筛选、清除和刷新入口，切换桌面不丢值', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await mock(page);
  await start(page);
  const filter = page.locator('.filter-switch');
  const input = page.getByPlaceholder('搜索用户名 / 显示名');
  await expect(input).toBeHidden();
  await filter.click();
  await input.fill('sam');
  await expect(page.locator('.tools .count')).toContainText('1');
  await filter.click();
  await expect(input).toBeHidden();
  await expect(page.getByText('清除筛选')).toBeVisible();
  await expect(page.locator('.tools').getByRole('button', { name: '刷新' })).toBeVisible();
  await page.setViewportSize({ width: 1280, height: 820 });
  await expect(input).toBeVisible();
  await expect(input).toHaveValue('sam');
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(filter).toHaveAttribute('aria-expanded', 'true');
  await page.getByText('清除筛选').click();
  await expect(page.getByText('当前登录账号')).toBeVisible();
});

test('概览风控错误不显示假零，支持重试、切换天数并只请求一次插件清单', async ({ page }) => {
  await mock(page);
  let fail = true;
  let loads = 0;
  await page.route('**/api/system/plugins', route => { loads++; return ok(route, []); });
  await page.route('**/api/system/login-risk?*', route => {
    if (fail) return route.fulfill({ status: 503, json: { status: 503 } });
    const days = Number(new URL(route.request().url()).searchParams.get('days'));
    return ok(route, { days, success: days, failed: 1, locked: 0, newDevices: 2, topFailed: [],
      byDay: [{ day: '2026-12-22', success: days, failed: 1 }] });
  });
  await page.goto('/');
  await expect(page.locator('.risk-error')).toBeVisible();
  await expect(page.locator('.stat-value')).toHaveText(['—', '—', '—', '—']);
  fail = false;
  await page.locator('.risk-error button').click();
  await expect(page.locator('.stat-value')).toHaveText(['30', '1', '0', '2']);
  await page.getByText('7 天', { exact: true }).click();
  await expect(page.locator('.measure.success')).toHaveText('7');
  expect(loads).toBe(1);
});

test('登录页按租户开启验证码，失败后自动刷新并清空输入', async ({ page }) => {
  const state = await mock(page);
  let captchaSeq = 0;
  let loginBody: Record<string, unknown> | null = null;
  const tenantSeen: string[] = [];
  await page.route('**/api/auth/login-options*', route => {
    tenantSeen.push(new URL(route.request().url()).searchParams.get('tenant') ?? '');
    return ok(route, { captchaEnabled: true });
  });
  await page.route('**/api/auth/captcha*', route => {
    tenantSeen.push(new URL(route.request().url()).searchParams.get('tenant') ?? '');
    captchaSeq += 1;
    return ok(route, {
      id: 'c' + captchaSeq,
      image: 'data:image/svg+xml;base64,PHN2Zy8+',
      expiresAt: '2026-12-30T00:00:00Z',
    });
  });
  await page.route('**/api/auth/login', route => {
    loginBody = route.request().postDataJSON();
    return route.fulfill({ status: 422, json: { code: 'sys.validation.invalid', detail: '验证码错误或已过期', status: 422 } });
  });
  await page.goto('/login?tenant=example');
  await expect(page.locator('.captcha-img img')).toBeVisible();
  await page.locator('input[autocomplete=username]').fill('demo');
  await page.locator('input[autocomplete=current-password]').fill('placeholder');
  await page.locator('.captcha-input').fill('ABCD');
  await page.locator('button[type=submit]').click();
  await expect(page.locator('.error')).toContainText('验证码错误或已过期');
  await expect(page.locator('.captcha-input')).toHaveValue('');
  await expect.poll(() => captchaSeq).toBe(2);
  expect(loginBody?.captcha).toEqual({ id: 'c1', code: 'ABCD' });
  expect(tenantSeen[0]).toBe('example');
  expect(state.writes).toEqual([]);
});

test('登录切换语言保留输入；小屏不横向溢出，校验失败不提交', async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 720 });
  const state = await mock(page);
  await page.goto('/login?tenant=example');
  const username = page.locator('input[autocomplete=username]');
  await username.fill('demo');
  await page.locator('.language').click();
  await expect(page.locator('html')).toHaveAttribute('lang', 'en-US');
  await expect(username).toHaveValue('demo');
  await expect(page.getByPlaceholder('Enter your tenant code')).toHaveValue('example');
  await page.locator('button[type=submit]').click();
  await expect(page.locator('.ant-form-item-explain-error')).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(320);
  expect(state.writes).toEqual([]);
});

test('通知列表失败可重试，不展示空态；键盘可标记已读', async ({ page }) => {
  const state = await mock(page);
  let fail = true;
  await page.route('**/api/system/notices?*', route => fail
    ? route.fulfill({ status: 503, json: { status: 503 } })
    : ok(route, { data: [{ id: 'notice', title: '审批提醒', content: '请查看', publishedAt: '2026-12-22T00:00:00Z', isRead: false }] }));
  await start(page);
  await page.locator('.bell').click();
  const panel = page.locator('.notice-panel');
  await expect(panel.locator('.ant-alert')).toBeVisible();
  await expect(panel.locator('.ant-empty')).toHaveCount(0);
  fail = false;
  await panel.getByRole('button', { name: '刷新' }).click();
  await panel.getByRole('button', { name: /审批提醒/ }).press('Enter');
  await expect.poll(() => state.writes.length).toBe(1);
  expect(state.writes[0]).toContain('/api/system/notices/notice/read');
});


test('后台断连后重试原页面，登录时区分代理断连和真实的凭证错误', async ({ page }) => {
  await mock(page);
  await page.route('**/api/auth/me', route => route.fulfill({ status: 502, body: '' }), { times: 1 });
  await page.goto('/system/users');
  await expect(page.locator('.ant-result-subtitle')).toContainText('后端服务未连接');
  await page.getByRole('button', { name: '重新加载' }).click();
  await expect(page.getByText('当前登录账号')).toBeVisible();
  await page.goto('/login');
  await page.locator('input[autocomplete=username]').fill('demo');
  await page.locator('input[autocomplete=current-password]').fill('placeholder');
  for (const status of [500, 502, 401]) {
    await page.route('**/api/auth/login', route => route.fulfill({ status, contentType: 'text/plain', body: '' }), { times: 1 });
    await page.locator('button[type=submit]').click();
    await expect(page.locator('.error')).toContainText(status === 401 ? '用户名或密码错误' : '后端服务未连接');
  }
});
