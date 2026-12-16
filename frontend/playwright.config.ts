import { defineConfig } from '@playwright/test';

// 浏览器级 E2E（P2-1）：默认对准本地/预发栈（E2E_BASE_URL），不进普通 PR 门禁。
// 夜间/手动流水线（.github/workflows/e2e.yml）先拉起 compose 再执行本配置。
export default defineConfig({
  testDir: './e2e',
  timeout: 60_000,
  retries: 1,
  reporter: 'list',
  use: {
    baseURL: process.env.E2E_BASE_URL ?? 'http://127.0.0.1:8080',
    headless: true,
    trace: 'retain-on-failure',
  },
  projects: [{ name: 'chromium', use: { browserName: 'chromium' } }],
});
