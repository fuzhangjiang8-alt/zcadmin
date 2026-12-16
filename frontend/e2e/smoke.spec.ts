import { expect, test } from '@playwright/test';

// 冒烟：登录页可达且渲染登录要素（不等同于真实登录旅程，旅程用例随环境夹具逐步补齐）。
test('login page renders', async ({ page }) => {
  await page.goto('/login');
  await expect(page).toHaveTitle(/zcadmin|卓才/i);
  await expect(page.getByText('登录').first()).toBeVisible();
});
