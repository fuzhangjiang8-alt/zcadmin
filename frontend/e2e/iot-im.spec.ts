// 插件浏览器契约回归：真实 Vue、模拟 API，不作为 PG 或实际设备验收。
import { test, expect, type Page, type Route } from '@playwright/test';

test.use({ channel: process.env.E2E_CHANNEL || undefined });
const ok = (route: Route, data: unknown) => route.fulfill({ json: { data } });

// 仅模拟身份和插件装配。业务请求全部在本测试内响应，不写测试环境。
async function setup(page: Page, handle: (route: Route, url: URL) => Promise<void> | undefined) {
  await page.route('**/api/**', route => {
    const url = new URL(route.request().url());
    const result = handle(route, url);
    if (result) return result;
    switch (url.pathname) {
      case '/api/auth/me': return ok(route, { userId: 'u', username: 'test', tenantId: 't', permissions: ['*'], mustChangePassword: false });
      case '/api/system/plugins': return ok(route, [{ id: 'im' }, { id: 'iot' }]);
      case '/api/system/notices/unread-count': return ok(route, { count: 0 });
      default: return ok(route, []);
    }
  });
}

test('IoT：查看超限读数，按具体告警确认并刷新状态', async ({ page }) => {
  let ack: string | null = null;
  const at = '2026-12-01T04:00:00Z';
  await setup(page, (route, url) => {
    if (url.pathname === '/api/iot/devices') return ok(route, { has_next: false, items: [{
      id: 'd', code: 'A01', name: '仓库探头', metric: '温度', upper_limit: 80, unit: '℃',
      last_value: 86, alarm_id: 'a', raised_at: at, last_at: at, ack_at: ack,
    }] });
    if (url.pathname.endsWith('/d/readings')) return ok(route, [{ id: 'a', event: 'raised', value: 86, created_at: at }]);
    if (url.pathname.endsWith('/d/alarms/a/ack') && route.request().method() === 'POST') {
      ack = at;
      return ok(route, null);
    }
  });
  await page.goto('/iot/devices');
  await expect(page.getByText('仓库探头', { exact: true })).toBeVisible();
  await page.getByText('确认告警', { exact: true }).click();
  await page.locator('.ant-popconfirm .ant-btn-primary').click();
  await expect(page.getByText('已确认', { exact: true })).toBeVisible();
  await page.getByText('历史记录', { exact: true }).click();
  await expect(page.locator('.ant-drawer-body')).toContainText('86 ℃');
});

test('IM：只回执本页未读入站消息，发送失败不丢草稿且重用请求号', async ({ page }) => {
  const sends: Array<{ body: string; client_id: string }> = [];
  let ids: string[] = [];
  await setup(page, (route, url) => {
    if (url.pathname === '/api/im/peers') return ok(route, { items: [{ id: 'p', username: 'user', name: '同事甲', active: true, unread: 1 }] });
    if (url.pathname.endsWith('/p/read')) { ids = route.request().postDataJSON().ids; return ok(route, null); }
    if (url.pathname.endsWith('/p/messages')) {
      if (route.request().method() === 'POST') {
        sends.push(route.request().postDataJSON());
        if (sends.length === 1) return route.fulfill({ status: 409, json: { detail: '测试发送失败' } });
        return ok(route, 'saved');
      }
      return ok(route, { items: [
        { id: 'a', seq: 1, body: '发出的', mine: true },
        { id: 'b', seq: 2, body: '已读的', mine: false, read_at: '2026-12-01T04:00:00Z' },
        { id: 'c', seq: 3, body: '<b>新消息</b>', mine: false, read_at: ids.length ? '2026-12-01T05:00:00Z' : null },
      ] });
    }
  });
  await page.goto('/im/messages');
  await page.getByText('同事甲', { exact: true }).click();
  await expect(page.getByText('<b>新消息</b>', { exact: true })).toBeVisible();
  await page.getByText(/标记本页已读/).click();
  await expect.poll(() => ids).toEqual(['c']);
  const draft = page.getByRole('textbox', { name: /输入消息/ });
  await draft.fill('测试消息');
  await draft.press('Control+Enter');
  await expect(page.getByText('测试发送失败')).toBeVisible();
  await expect(draft).toHaveValue('测试消息');
  await draft.press('Control+Enter');
  await expect(draft).toHaveValue('');
  expect(sends).toHaveLength(2);
  expect(sends[0].client_id).toMatch(/^[a-f0-9-]{36}$/);
  expect(sends[0]).toEqual(sends[1]);
});

// 已撤回消息不再展示正文；切换未读筛选必须发送服务端条件。
test('IM：未读筛选和本人撤回', async ({ page }) => {
  let recalled = false;
  const now = new Date().toISOString();
  await setup(page, (route, url) => {
    if (url.pathname === '/api/im/peers') return ok(route, { items: url.searchParams.get('unread_only') === 'true'
      ? [{ id: 'p', username: 'operator', name: '值班员', active: true, unread: 1 }] : [] });
    if (url.pathname === '/api/im/messages/m/recall' && route.request().method() === 'POST') {
      recalled = true;
      return ok(route, null);
    }
    if (url.pathname.endsWith('/p/messages')) return ok(route, { items: [{ id: 'm', seq: 1,
      body: '待撤回内容', mine: true, created_at: now, recalled_at: recalled ? now : null }] });
  });
  await page.goto('/im/messages');
  await page.getByText('仅看未读').click();
  await page.getByText('值班员', { exact: true }).click();
  await expect(page.getByText('待撤回内容')).toBeVisible();
  await page.getByText('撤回', { exact: true }).click();
  await page.locator('.ant-popconfirm .ant-btn-primary').click();
  await expect(page.getByText('消息已撤回')).toBeVisible();
  await expect(page.getByText('待撤回内容')).toHaveCount(0);
});

test('IoT：告警中心可回溯已恢复事件且不能补确认', async ({ page }) => {
  await setup(page, (route, url) => {
    if (url.pathname === '/api/iot/devices') return ok(route, { items: [] });
    if (url.pathname === '/api/iot/alarms') return ok(route, { items: url.searchParams.get('status') === 'cleared'
      ? [{ alarm_id: 'a', name: '冷库', code: 'T01', active: false, value: 9, upper_limit: 8, unit: '℃',
        raised_at: '2026-12-01T04:00:00Z', cleared_at: '2026-12-01T05:00:00Z' }] : [] });
  });
  await page.goto('/iot/devices');
  await page.getByText('告警中心', { exact: true }).click();
  const panel = page.locator('.ant-drawer-body');
  await panel.locator('.ant-select-selector').click();
  await page.locator('.ant-select-item-option').filter({ hasText: '已恢复' }).click();
  await expect(panel).toContainText('冷库');
  await expect(panel).toContainText('已恢复 ·');
  await expect(panel.getByText('确认告警')).toHaveCount(0);
});

// 区分操作和会话。只在授权用户点开后才按资源 ID 查询，防止逐行加载全租户审计。
test('IoT：同一读数的录入和确认分端展示，错误关联不显示', async ({ page }) => {
  const calls: URL[] = [];
  const at = '2026-12-29T04:00:00Z';
  await setup(page, (route, url) => {
    if (url.pathname === '/api/iot/devices') return ok(route, { items: [
      { id: 'd', code: 'A01', name: '仓库探头', metric: '温度', upper_limit: 80, unit: '℃', last_value: 86, last_at: at },
    ] });
    if (url.pathname.endsWith('/d/readings')) return ok(route, [{ id: 'a', event: 'raised', value: 86, created_at: at }]);
    if (url.pathname === '/api/system/audit-logs') {
      calls.push(url);
      const base = { resourceType: 'iot_reading', resourceId: calls.length > 1 ? 'other' : 'a',
        userAgent: 'ZcDesktop/1 (Windows)', createdAt: at, result: 'success' };
      return ok(route, { page: { total: 2 }, data: [
        { ...base, id: '2', action: 'iot.alarm.ack', detail: { requestOrigin: 'browser' }, userId: 'operator-b' },
        { ...base, id: '1', action: 'iot.reading.add', detail: { requestOrigin: 'mobile' }, userId: 'operator-a' },
      ] });
    }
  });
  await page.goto('/iot/devices');
  await page.getByText('历史记录', { exact: true }).click();
  const button = page.locator('.ant-drawer-body').getByText('查看来源', { exact: true });
  await expect(button).toBeVisible();
  expect(calls).toHaveLength(0);
  await button.click();
  const events = page.locator('.ant-timeline-item');
  await expect(events).toHaveCount(2);
  expect(calls[0].searchParams.get('resourceType')).toBe('iot_reading');
  expect(calls[0].searchParams.get('resourceId')).toBe('a');
  await expect(events.first()).toContainText('网页浏览器');
  await expect(events.first()).toContainText('确认设备告警');
  await expect(events.last()).toContainText('手机端');
  await expect(events.last()).toContainText('录入读数');
  await expect(events.last()).toContainText('桌面端');
  await page.locator('.ant-drawer-body').filter({ has: events }).getByText('刷新', { exact: true }).last().click();
  await expect(page.getByText('无法加载操作记录')).toBeVisible();
  await expect(events).toHaveCount(0);
});

test('IoT：只有设备查看权限时不提供审计入口', async ({ page }) => {
  let queries = 0;
  await setup(page, (route, url) => {
    if (url.pathname === '/api/auth/me') return ok(route, { userId: 'u', username: 'test', tenantId: 't',
      permissions: ['iot:device:list'], mustChangePassword: false });
    if (url.pathname === '/api/iot/devices') return ok(route, { items: [
      { id: 'd', code: 'A01', name: '仓库探头', metric: '温度', upper_limit: 80, unit: '℃' },
    ] });
    if (url.pathname === '/api/system/audit-logs') queries++;
  });
  await page.goto('/iot/devices');
  await expect(page.getByText('仓库探头', { exact: true })).toBeVisible();
  await expect(page.getByText('查看来源')).toHaveCount(0);
  expect(queries).toBe(0);
});

test('小智串口先本地预览，登记后单独开始，重试不换号，关闭释放串口', async ({ page }) => {
  await page.addInitScript(() => {
    const port = {
      readable: new ReadableStream({ start(c) {
        c.enqueue(new TextEncoder().encode('I (1) Board: UUID=12345678-1234-1234-1234-123456789abc SKU=mock-s3\n' +
          'SystemInfo: free sram: 20000 minimal sram: 12345\n'));
      } }),
      async open() {},
      async close() { document.title = 'serial-closed'; },
    };
    Object.defineProperty(navigator, 'serial', { value: { requestPort: async () => port } });
  });
  const posts: Record<string, unknown>[] = [];
  await setup(page, (route, url) => {
    if (url.pathname === '/api/iot/devices' && route.request().method() === 'GET') return ok(route, { items: [], has_next: false });
    if (route.request().method() === 'POST') {
      posts.push(route.request().postDataJSON());
      if (url.pathname === '/api/iot/devices') return ok(route, 'registered-device');
      if (url.pathname === '/api/iot/devices/registered-device/readings') {
        if (posts.length === 2) return route.fulfill({ status: 503, json: { detail: '采样暂不可用' } });
        return ok(route, 'reading');
      }
    }
  });
  await page.goto('/iot/devices');
  await page.getByText('小智 ESP32 接入', { exact: true }).click();
  await page.getByText('选择 USB 串口').click();
  await expect(page.getByText('20000 B')).toBeVisible();
  await expect(page.getByText(/mock-s3/)).toBeVisible();
  expect(posts).toHaveLength(0);
  await page.getByText('登记小智设备').click();
  await expect(page.getByText('registered-device')).toBeVisible();
  expect(posts).toHaveLength(1);
  expect(posts[0]).toMatchObject({ metric: 'free_sram', unit: 'B', upper_limit: 1048576 });
  await page.getByText('开始上报').click();
  await expect(page.getByText('采样暂不可用')).toBeVisible();
  await page.getByText('重试上一条').click();
  await expect.poll(() => posts.length).toBe(3);
  expect(posts[1]).toEqual({ value: 20000, request_id: expect.any(String) });
  expect(posts[2]).toEqual(posts[1]);
  await page.locator('.ant-modal-close').click();
  await expect(page).toHaveTitle('serial-closed');
});

test('小智仅允许给字节口径的内存档案接入，拔线自动停止', async ({ page }) => {
  await page.addInitScript(() => {
    const port = {
      readable: new ReadableStream({ start(c) {
        c.enqueue(new TextEncoder().encode('SystemInfo: free sram: 30500 minimal sram: 12345\n'));
        window.addEventListener('simulate-unplug', () => c.close());
      } }),
      async open() {}, async close() {},
    };
    Object.defineProperty(navigator, 'serial', { value: { requestPort: async () => port } });
  });
  const posts: string[] = [];
  await setup(page, (route, url) => {
    if (url.pathname === '/api/iot/devices') return ok(route, { has_next: false, items: [
      { id: 'm', name: '小智一号', code: 's3-1', metric: 'free_sram', unit: 'B', upper_limit: 1048576 },
      { id: 's', name: '温度', code: 't', metric: 'temp', unit: '℃', upper_limit: 80 },
    ] });
    if (route.request().method() === 'POST') { posts.push(url.pathname); return ok(route, 'ok'); }
  });
  await page.goto('/iot/devices');
  await page.getByText('连接小智', { exact: true }).click();
  await page.getByText('选择 USB 串口').click();
  await page.getByText('开始上报').click();
  await expect.poll(() => posts).toEqual(['/api/iot/devices/m/readings']);
  await page.evaluate(() => window.dispatchEvent(new Event('simulate-unplug')));
  await expect(page.getByText('串口已断开，上报已停止。')).toBeVisible();
  await expect(page.getByRole('button', { name: '开始上报' })).toBeDisabled();
});

test('设备控制台按心跳和能力下发指令，语音审批与升级分别确认', async ({ page }) => {
  const calls: Array<{ path: string; body: Record<string, unknown> }> = [];
  let jobs: Record<string, unknown>[] = [];
  const d = { id: 'm', name: '小智一号', code: 'BOARD', metric: 'free_sram', unit: 'B', upper_limit: 1048576 };
  await setup(page, (route, url) => {
    if (url.pathname === '/api/iot/devices') return ok(route, { has_next: false, items: [d] });
    if (url.pathname.endsWith('/console')) return ok(route, {
      health: { online: true, heartbeat_at: '2026-12-29T04:00:00Z', board: 's3', firmware: '1.0', rssi: -58, battery: 78,
        capabilities: ['volume','expression','ota'] },
      jobs, releases: [{ id: 'release-id', board: 's3', target: '2.0', digest: 'c'.repeat(64) }],
    });
    if (route.request().method() === 'POST') {
      calls.push({ path: url.pathname + url.search, body: route.request().postDataJSON() });
      return ok(route, 'task');
    }
  });
  await page.goto('/iot/devices');
  await page.getByText('设备控制台', { exact: true }).click();
  const panel = page.locator('.ant-drawer-body');
  await expect(panel).toContainText('78%');
  await expect(panel).toContainText('-58 dBm');
  await expect(panel).not.toContainText('继电器');
  const confirm = async () => {
    await page.locator('.ant-modal-confirm .ant-btn-primary').click();
    await expect(page.locator('.ant-modal-confirm')).toHaveCount(0);
  };
  await panel.getByText('提交指令').click();
  expect(calls).toHaveLength(0);
  await confirm();
  expect(calls[0].body).toEqual({ request_id: expect.any(String), kind: 'volume', argument: '30' });
  jobs = [{ id: 'voice-id', status: 'review', kind: 'volume', argument: '15', voice: true }];
  await panel.locator('button').first().click();
  await panel.getByText('批准执行').click();
  jobs = [];
  await confirm();
  expect(calls[1].path).toBe('/api/iot/devices/m/commands/voice-id/decision?approve=true');
  await panel.getByText('提交升级').click();
  await confirm();
  expect(calls[2].body).toEqual({ request_id: expect.any(String), kind: 'ota', argument: 'release-id' });
});

test('手工读数和 USB 采样不显示为在线设备', async ({ page }) => {
  await setup(page, (route, url) => {
    if (url.pathname === '/api/iot/devices') return ok(route, { has_next: false,
      items: [{ id: 'm', name: '小智', code: 'BOARD', last_at: new Date().toISOString(), last_value: 33000 }] });
    if (url.pathname.endsWith('/console')) return ok(route, {
      health: { online: false, capabilities: [] }, jobs: [], releases: [],
    });
  });
  await page.goto('/iot/devices');
  await page.getByText('设备控制台', { exact: true }).click();
  const panel = page.locator('.ant-drawer-body');
  await expect(panel).toContainText('未收到心跳');
  await expect(panel.getByText('提交指令')).toHaveCount(0);
  await expect(panel.getByText('登记版本')).toBeDisabled();
});

test('控制台只接受 WebSocket 刷新提示，断开后继续定时读取', async ({page}) => {
  let battery = 47;
  let channel: import('@playwright/test').WebSocketRoute | undefined;
  await page.routeWebSocket('**/api/iot/devices/m/events', ws => { channel = ws; });
  await setup(page, (route, url) => {
    if (url.pathname === '/api/iot/devices') return ok(route, { has_next: false,
      items: [{ id: 'm', name: '小智', code: 'BOARD', metric: 'free_sram', unit: 'B', upper_limit: 99 }] });
    if (url.pathname.endsWith('/console')) return ok(route, {
      health: { online: true, capabilities: [], battery }, jobs: [], releases: [],
    });
  });
  await page.goto('/iot/devices');
  await page.getByText('设备控制台', { exact: true }).click();
  const panel = page.locator('.ant-drawer-body');
  await expect(panel).toContainText('实时通知已连接');
  await expect(panel).toContainText('47%');
  battery = 46;
  channel!.send('changed');
  await expect(panel).toContainText('46%', { timeout: 3500 });
  await channel!.close();
  await expect(panel).toContainText('定时刷新');
});
