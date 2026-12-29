//! 前端页面、代理与插件模块加载检查。
//! 边界：只发起 GET 请求验证 Vite 开发模块与插件注册，不启动浏览器、不写前端状态。

import { formatLogTail, isProcessAlive } from './processes.mjs';
import { assert, createReporter, errorMessage, httpRequest, sleep } from './http.mjs';

async function waitForFrontendHttp(config, proc, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  let last = '尚未收到响应';
  while (Date.now() < deadline) {
    if (proc && !isProcessAlive(proc.pid)) {
      const tail = formatLogTail(proc);
      throw new Error(`前端进程提前退出（pid ${proc.pid}）${tail ? `\n${tail}` : ''}`);
    }
    try {
      const response = await fetch(`${config.frontendUrl}/`, { signal: AbortSignal.timeout(3000) });
      const text = await response.text();
      if (response.status === 200 && text.includes('id="app"')) return;
      last = response.status === 200 ? '页面缺少 #app 挂载点' : `HTTP ${response.status}`;
    } catch (error) {
      last = errorMessage(error);
    }
    await sleep(500);
  }
  const tail = proc ? formatLogTail(proc) : '';
  throw new Error(`前端在 ${Math.round(timeoutMs / 1000)}s 内未就绪（${config.frontendUrl}/）：${last}${tail ? `\n${tail}` : ''}`);
}

/** 等待前端首页返回 200 且包含 Vue 挂载点。 */
export async function waitForFrontend(config, proc, timeoutMs = config.timeoutMs) {
  await waitForFrontendHttp(config, proc, timeoutMs);
}

async function probeDevModules(config) {
  if (config.startFrontend) return true;
  try {
    const response = await httpRequest('GET', `${config.frontendUrl}/src/main.ts`);
    if (response.status === 404) {
      console.log('  [INFO] 未检测到 Vite 开发模块（可能为构建产物托管），跳过源码模块与插件模块检查');
      return false;
    }
  } catch {
    // 后续正式检查会报告不可达错误。
  }
  return true;
}

async function checkFrontendPluginModule(config, reporter, id) {
  await reporter.check(`前端插件 ${id} 模块与懒加载组件`, async () => {
    const response = await httpRequest('GET', `${config.frontendUrl}/src/plugins/${id}/index.ts`);
    assert(response.status === 200, `入口 HTTP ${response.status} ${response.text.slice(0, 160)}`);
    assert(new RegExp(`id\\s*:\\s*["']${id}["']`).test(response.text), '插件入口 id 不匹配');
    const imports = new Set();
    for (const match of response.text.matchAll(/import\("([^"]+)"\)/g)) {
      if (match[1].startsWith('/src/plugins/')) imports.add(match[1]);
    }
    for (const spec of imports) {
      const mod = await httpRequest('GET', new URL(spec, config.frontendUrl).toString());
      assert(mod.status === 200, `${spec} HTTP ${mod.status} ${mod.text.slice(0, 120)}`);
    }
    return `${imports.size} 个懒加载模块`;
  });
}

async function checkFrontendRegistry(config, reporter) {
  let registry;
  try {
    registry = await httpRequest('GET', `${config.frontendUrl}/src/plugins/index.ts`);
  } catch (error) {
    registry = { status: 0, text: '', error: errorMessage(error) };
  }
  await reporter.check('前端插件注册表 /src/plugins/index.ts', async () => {
    if (registry.error) throw new Error(registry.error);
    assert(registry.status === 200, `HTTP ${registry.status} ${registry.text.slice(0, 120)}`);
    const missing = config.frontendPlugins.filter(
      (id) => !registry.text.includes(`/src/plugins/${id}/index.ts`),
    );
    assert(missing.length === 0, `未注册前端插件: ${missing.join(', ')}`);
    return config.frontendPlugins.join(', ');
  });
}

/** 执行前端页面、代理、注册表与插件模块检查；构建产物托管时自动跳过源码模块检查。 */
export async function runFrontendChecks(config) {
  const reporter = createReporter();
  await reporter.check('前端页面 /', async () => {
    const response = await httpRequest('GET', `${config.frontendUrl}/`);
    assert(response.status === 200, `HTTP ${response.status}`);
    assert(response.text.includes('id="app"'), '页面缺少 #app 挂载点');
  });
  await reporter.check('前端代理 /readyz → 后端', async () => {
    const response = await httpRequest('GET', `${config.frontendUrl}/readyz`);
    assert(response.status === 200, `HTTP ${response.status} ${response.text.slice(0, 120)}`);
    assert(response.json?.status === 'ready', `status=${response.json?.status ?? '未知'}`);
  });
  if (!(await probeDevModules(config))) return reporter.results;

  await reporter.check('前端入口 /src/main.ts', async () => {
    const response = await httpRequest('GET', `${config.frontendUrl}/src/main.ts`);
    assert(response.status === 200, `HTTP ${response.status} ${response.text.slice(0, 120)}`);
  });
  await checkFrontendRegistry(config, reporter);
  await reporter.check('前端路由模块 /src/router.ts', async () => {
    const response = await httpRequest('GET', `${config.frontendUrl}/src/router.ts`);
    assert(response.status === 200, `HTTP ${response.status} ${response.text.slice(0, 120)}`);
  });
  for (const id of config.frontendPlugins) {
    await checkFrontendPluginModule(config, reporter, id);
  }
  return reporter.results;
}
