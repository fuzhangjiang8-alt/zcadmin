//! 后端健康、登录、插件清单/路由/菜单检查。
//! 边界：只读查询与登录/注销会话，不创建业务数据；结果以列表返回。

import { formatLogTail, isProcessAlive } from './processes.mjs';
import {
  assert,
  createReporter,
  errorMessage,
  extractCookie,
  httpRequest,
  sleep,
} from './http.mjs';

const PLUGIN_PROBES = {
  demo: {
    path: '/api/demo/ping',
    detail: 'pong',
    validate: (json) => {
      if (json?.data !== 'pong') throw new Error(`返回 ${JSON.stringify(json?.data)}`);
    },
  },
  crm: { path: '/api/crm/customers?page=1&size=1', detail: '客户列表可读' },
  workflow: { path: '/api/workflow/requests?page=1&size=1', detail: '审批列表可读' },
};

const PLUGIN_MENUS = {
  crm: '/crm/customers',
  workflow: '/workflow/requests',
};

async function waitForHttp(name, url, validate, { timeoutMs, proc }) {
  const deadline = Date.now() + timeoutMs;
  let last = '尚未收到响应';
  while (Date.now() < deadline) {
    if (proc && !isProcessAlive(proc.pid)) {
      const tail = formatLogTail(proc);
      throw new Error(`${name} 进程提前退出（pid ${proc.pid}）${tail ? `\n${tail}` : ''}`);
    }
    try {
      const response = await fetch(url, { signal: AbortSignal.timeout(3000), redirect: 'manual' });
      const text = await response.text();
      const reason = validate(response.status, text);
      if (!reason) return;
      last = reason;
    } catch (error) {
      last = errorMessage(error);
    }
    await sleep(500);
  }
  const tail = proc ? formatLogTail(proc) : '';
  throw new Error(`${name} 在 ${Math.round(timeoutMs / 1000)}s 内未就绪（${url}）：${last}${tail ? `\n${tail}` : ''}`);
}

/** 等待后端 /readyz 返回 200 且数据库就绪；启动失败时附带日志尾部。 */
export async function waitForBackend(config, proc, timeoutMs = config.timeoutMs) {
  await waitForHttp(
    '后端',
    `${config.backendUrl}/readyz`,
    (status, text) => {
      if (status !== 200) return `HTTP ${status}`;
      try {
        const json = JSON.parse(text);
        return json.status === 'ready' ? null : `响应异常: ${text.slice(0, 120)}`;
      } catch {
        return `非 JSON 响应: ${text.slice(0, 120)}`;
      }
    },
    { timeoutMs, proc },
  );
}

async function checkHealthAndLogin(config, reporter, state) {
  await reporter.check('后端 /healthz 存活探针', async () => {
    const response = await httpRequest('GET', `${config.backendUrl}/healthz`);
    assert(response.status === 200, `HTTP ${response.status}`);
    assert(response.json?.status === 'ok', `status=${response.json?.status ?? '未知'}`);
    return `版本 ${response.json?.version ?? '未知'}`;
  });
  await reporter.check('后端 /readyz 数据库就绪', async () => {
    const response = await httpRequest('GET', `${config.backendUrl}/readyz`);
    assert(response.status === 200, `HTTP ${response.status} ${response.text.slice(0, 120)}`);
    assert(response.json?.status === 'ready', `status=${response.json?.status ?? '未知'}`);
  });
  state.loggedIn = await reporter.check(`登录（${config.username}）`, async () => {
    const body = { username: config.username, password: config.password, tenant: config.tenant || null };
    const response = await httpRequest('POST', `${config.backendUrl}/api/auth/login`, { body });
    assert(response.status === 200, `HTTP ${response.status} ${response.text.slice(0, 200)}`);
    const data = response.json?.data;
    assert(data?.user?.username === config.username, '响应缺少用户信息');
    assert(!data.requiresMfa, '账号启用了 MFA，脚本无法自动完成登录');
    assert(!data.user.mustChangePassword, '账号必须先修改密码（可设置 AUTH_FORCE_PASSWORD_CHANGE=false 或更换测试账号）');
    const cookie = extractCookie(response.setCookies);
    assert(cookie, '响应未下发会话 Cookie');
    state.cookie = cookie;
    return `租户 ${data.user.tenantId ?? '未知'}`;
  });
}

async function checkPluginList(config, reporter, state) {
  await reporter.check('当前用户 /api/auth/me', async () => {
    const response = await httpRequest('GET', `${config.backendUrl}/api/auth/me`, { cookie: state.cookie });
    assert(response.status === 200, `HTTP ${response.status}`);
    assert(response.json?.data?.username === config.username, '用户信息不匹配');
    const permissions = response.json?.data?.permissions;
    return `权限 ${Array.isArray(permissions) ? permissions.length : 0} 项`;
  });
  state.pluginListOk = await reporter.check('插件清单 /api/system/plugins', async () => {
    const response = await httpRequest('GET', `${config.backendUrl}/api/system/plugins`, { cookie: state.cookie });
    assert(response.status === 200, `HTTP ${response.status} ${response.text.slice(0, 160)}`);
    const list = Array.isArray(response.json?.data) ? response.json.data : [];
    assert(list.length > 0, '未返回任何插件');
    const ids = list.map((item) => String(item.id));
    state.pluginIds = ids;
    const missing = config.expectedEnabled.filter(
      (id) => !ids.some((actual) => actual.toLowerCase() === id.toLowerCase()),
    );
    assert(missing.length === 0, `缺少预期插件: ${missing.join(', ')}（实际: ${ids.join(', ') || '无'}）`);
    const stillEnabled = config.disabledPlugins.filter(
      (id) => ids.some((actual) => actual.toLowerCase() === id.toLowerCase()),
    );
    assert(stillEnabled.length === 0, `已禁用插件仍在启用列表: ${stillEnabled.join(', ')}`);
    return list.map((item) => `${item.id}@${item.version}`).join(', ');
  });
}

async function checkPluginRoutes(config, reporter, state) {
  for (const [id, probe] of Object.entries(PLUGIN_PROBES)) {
    const enabled = state.pluginIds.some((actual) => actual.toLowerCase() === id);
    const disabled = config.disabledPlugins.some((actual) => actual.toLowerCase() === id);
    if (enabled) {
      await reporter.check(`插件 ${id} 路由 ${probe.path}`, async () => {
        const response = await httpRequest('GET', `${config.backendUrl}${probe.path}`, { cookie: state.cookie });
        assert(response.status === 200, `HTTP ${response.status} ${response.text.slice(0, 160)}`);
        probe.validate?.(response.json);
        return probe.detail;
      });
    } else if (disabled) {
      await reporter.check(`禁用插件 ${id} 路由返回 404`, async () => {
        const response = await httpRequest('GET', `${config.backendUrl}${probe.path}`, { cookie: state.cookie });
        assert(response.status === 404, `期望 404，实际 HTTP ${response.status}`);
      });
    }
  }
}

async function checkPluginMenus(config, reporter, state) {
  const expectedMenus = config.expectedEnabled
    .map((id) => [id, PLUGIN_MENUS[id]])
    .filter(([, path]) => Boolean(path));
  if (expectedMenus.length === 0) return;
  await reporter.check('插件菜单同步 /api/system/menus', async () => {
    const response = await httpRequest('GET', `${config.backendUrl}/api/system/menus`, { cookie: state.cookie });
    assert(response.status === 200, `HTTP ${response.status}`);
    const paths = new Set();
    const visit = (nodes) => {
      if (!Array.isArray(nodes)) return;
      for (const node of nodes) {
        if (node?.path) paths.add(node.path);
        visit(node?.children);
      }
    };
    visit(response.json?.data);
    const missing = expectedMenus.filter(([, path]) => !paths.has(path)).map(([id, path]) => `${id}:${path}`);
    assert(missing.length === 0, `缺少菜单: ${missing.join(', ')}`);
    return expectedMenus.map(([, path]) => path).join(', ');
  });
}

/** 执行后端健康、登录、插件清单/路由/菜单检查，并注销脚本会话。 */
export async function runBackendChecks(config) {
  const reporter = createReporter();
  const state = { loggedIn: false, pluginListOk: false, cookie: '', pluginIds: [] };
  await checkHealthAndLogin(config, reporter, state);
  if (!state.loggedIn) {
    console.log('  [SKIP] 登录失败，跳过当前用户、插件与菜单检查');
    return reporter.results;
  }
  await checkPluginList(config, reporter, state);
  if (state.pluginListOk) {
    await checkPluginRoutes(config, reporter, state);
    await checkPluginMenus(config, reporter, state);
  }
  await reporter.check('退出登录 /api/auth/logout', async () => {
    const response = await httpRequest('POST', `${config.backendUrl}/api/auth/logout`, { cookie: state.cookie });
    assert(response.status === 204, `HTTP ${response.status} ${response.text.slice(0, 120)}`);
    const me = await httpRequest('GET', `${config.backendUrl}/api/auth/me`, { cookie: state.cookie });
    assert(me.status === 401, `注销后 /api/auth/me 仍返回 HTTP ${me.status}`);
  });
  return reporter.results;
}
