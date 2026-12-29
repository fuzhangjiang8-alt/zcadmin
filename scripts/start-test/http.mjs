//! 启动检查共用的 HTTP 请求、Cookie 提取与结果记录。
//! 边界：只做无状态请求与断言，不处理业务数据、不管理进程。

export function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export function errorMessage(error) {
  if (error?.cause?.code) return `${error.message}（${error.cause.code}）`;
  return error?.message ?? String(error);
}

export function assert(condition, message) {
  if (!condition) throw new Error(message);
}

/** 创建检查结果收集器；单项失败不抛出，由入口统一决定退出码。 */
export function createReporter() {
  const results = [];
  return {
    results,
    async check(name, fn) {
      try {
        const detail = await fn();
        results.push({ name, ok: true, detail });
        console.log(`  [OK]   ${name}${detail ? ` — ${detail}` : ''}`);
        return true;
      } catch (error) {
        const message = errorMessage(error);
        results.push({ name, ok: false, error: message });
        console.log(`  [FAIL] ${name}：${message}`);
        return false;
      }
    },
  };
}

/** 发起 HTTP 请求并返回状态、原文、JSON 与 Set-Cookie 列表（非 2xx 不抛错）。 */
export async function httpRequest(method, url, { cookie, body, timeoutMs = 15000 } = {}) {
  const headers = {};
  if (cookie) headers.Cookie = cookie;
  if (body !== undefined) headers['Content-Type'] = 'application/json';
  const response = await fetch(url, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: AbortSignal.timeout(timeoutMs),
    redirect: 'manual',
  });
  const text = await response.text();
  let json = null;
  try {
    json = text ? JSON.parse(text) : null;
  } catch {
    // 非 JSON 响应保留原文供错误信息截断展示。
  }
  const rawCookies = typeof response.headers.getSetCookie === 'function'
    ? response.headers.getSetCookie()
    : (response.headers.get('set-cookie') ? [response.headers.get('set-cookie')] : []);
  return { status: response.status, text, json, setCookies: rawCookies };
}

export function extractCookie(setCookies) {
  const pairs = [];
  for (const raw of setCookies ?? []) {
    const first = String(raw).split(';')[0].trim();
    if (first && first.includes('=') && !first.startsWith('=')) pairs.push(first);
  }
  return pairs.join('; ');
}
