// HTTP 客户端回归：覆盖网关错误、响应契约和三种 HeadersInit，使用真实 Response 模拟网络边界。
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { ApiError, http, isDisconnected, request, setServiceErrorText } from '../src/api/client.ts';

test('请求头合并保留自定义值，JSON 请求带 Cookie', async (t) => {
  for (const headers of [new Headers({ 'X-Test': 'ok' }), [['X-Test', 'ok']], { 'X-Test': 'ok' }]) {
    t.mock.method(globalThis, 'fetch', async (_path: string, init: RequestInit) => {
      const actual = new Headers(init.headers);
      assert.equal(actual.get('X-Test'), 'ok');
      assert.equal(actual.get('Content-Type'), 'application/json');
      assert.equal(init.credentials, 'include');
      return Response.json({ data: 1 });
    });
    assert.equal(await request('/api/test', { method: 'POST', body: '{}', headers }), 1);
    t.mock.restoreAll();
  }
});

test('FormData 由浏览器生成 boundary，显式 Content-Type 得到保留', async (t) => {
  t.mock.method(globalThis, 'fetch', async (_path: string, init: RequestInit) => {
    assert.equal(new Headers(init.headers).get('Content-Type'), null);
    return new Response(null, { status: 204 });
  });
  assert.equal(await request('/upload', { method: 'POST', body: new FormData() }), undefined);
  t.mock.restoreAll();
  t.mock.method(globalThis, 'fetch', async (_path: string, init: RequestInit) => {
    assert.equal(new Headers(init.headers).get('Content-Type'), 'text/plain');
    return Response.json({ data: null });
  });
  assert.equal(await request('/api/test', { body: 'text', headers: { 'Content-Type': 'text/plain' } }), null);
});

test('problem 错误保留业务码，非 JSON 错误保留 HTTP 状态且不展示 HTML', async (t) => {
  const problem = JSON.stringify({ code: 'sys.auth.unauthorized', detail: 'expired' });
  const malformed = JSON.stringify({ code: 123, detail: {} });
  for (const [status, body, code, message] of [
    [401, problem, 'sys.auth.unauthorized', 'expired'],
    [429, 'rate limited', 'sys.internal.unexpected', 'HTTP 429'],
    [502, '<html>private upstream address</html>', 'sys.internal.unexpected', 'HTTP 502'],
    [503, '', 'sys.internal.unexpected', 'HTTP 503'],
    [500, malformed, 'sys.internal.unexpected', 'HTTP 500'],
  ] as const) {
    t.mock.method(globalThis, 'fetch', async () => new Response(body, { status }));
    await assert.rejects(request('/api/test'), (error: unknown) => {
      assert.ok(error instanceof ApiError);
      assert.equal(error.status, status);
      assert.equal(error.code, code);
      assert.equal(error.message, message);
      return true;
    });
    t.mock.restoreAll();
  }
});

test('成功响应缺失 data 或无法解析时显式失败，避免把 undefined 当成功', async (t) => {
  for (const body of ['', '<html>SPA fallback</html>', '{}', 'null', '42']) {
    t.mock.method(globalThis, 'fetch', async () => new Response(body));
    await assert.rejects(request('/api/test'), ApiError);
    t.mock.restoreAll();
  }
});

test('Retry-After 头透传到 ApiError，且仅非负数生效', async (t) => {
  t.mock.method(globalThis, 'fetch', async () =>
    new Response(JSON.stringify({ code: 'sys.rate_limit.exceeded', detail: 'slow down' }), {
      status: 429,
      headers: { 'Retry-After': '12' },
    }),
  );
  await assert.rejects(request('/api/test'), (error: unknown) => {
    assert.ok(error instanceof ApiError);
    assert.equal(error.status, 429);
    assert.equal(error.retryAfter, 12);
    return true;
  });
  t.mock.restoreAll();

  t.mock.method(globalThis, 'fetch', async () =>
    new Response(JSON.stringify({ detail: 'invalid' }), {
      status: 503,
      headers: { 'Retry-After': 'not-a-number' },
    }),
  );
  await assert.rejects(http.downloadBlob('/api/download', { a: 1 }), (error: unknown) => {
    assert.ok(error instanceof ApiError);
    assert.equal(error.status, 503);
    assert.equal(error.message, 'invalid');
    assert.equal(error.retryAfter, undefined);
    return true;
  });
});

test('所有 vue-query queryFn 必须透传 AbortSignal（防止退出后旧请求回填缓存）', async () => {
  const { readdirSync, readFileSync } = await import('node:fs');
  const { join, relative } = await import('node:path');
  const { fileURLToPath } = await import('node:url');
  const srcRoot = fileURLToPath(new URL('../src', import.meta.url));
  const walk = (dir: string): string[] =>
    readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
      const full = join(dir, entry.name);
      return entry.isDirectory() ? walk(full) : entry.name.endsWith('.vue') || entry.name.endsWith('.ts') ? [full] : [];
    });
  const missing: string[] = [];
  for (const file of walk(srcRoot)) {
    const lines = readFileSync(file, 'utf8').split(/\r?\n/);
    lines.forEach((line, idx) => {
      if (/\bqueryFn:\s*(?:async\s*)?\(\s*\)\s*=>/.test(line)) {
        missing.push(`${relative(srcRoot, file)}:${idx + 1}`);
      }
    });
  }
  assert.deepEqual(missing, [], `以下 queryFn 缺少 AbortSignal：\n${missing.join('\n')}`);
});


test('区分网络断开、旧代理空 500、网关错误、业务 500 与用户主动取消', async (t) => {
  setServiceErrorText(reason => reason);
  for (const [status, body, expected] of [
    [500, '', 'disconnected'], [502, '<html>gateway</html>', 'disconnected'], [504, '', 'disconnected'],
    [500, 'internal', 'serverError'], [500, '{"detail":"business error"}', 'business error'],
    [503, '{"title":"busy"}', 'busy'],
  ] as const) {
    t.mock.method(globalThis, 'fetch', async () => new Response(body, { status }));
    await assert.rejects(request('/api/test'), (error: unknown) => {
      assert.ok(error instanceof ApiError);
      assert.equal(error.status, status);
      assert.equal(error.message, expected);
      assert.equal(isDisconnected(error), expected === 'disconnected');
      return true;
    });
    t.mock.restoreAll();
  }
  const failed = t.mock.method(globalThis, 'fetch', async () => { throw new TypeError('Failed to fetch'); });
  await assert.rejects(http.post('/api/test', {}), isDisconnected);
  await assert.rejects(http.getBlob('/api/file'), isDisconnected);
  assert.equal(failed.mock.callCount(), 2);
  t.mock.restoreAll();
  const abort = new DOMException('cancelled', 'AbortError');
  t.mock.method(globalThis, 'fetch', async () => { throw abort; });
  await assert.rejects(request('/api/test'), (error: unknown) => error === abort);
});
