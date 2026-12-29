// =============================================================================
// HTTP 客户端
//
// 设计要点：
// 1. 统一走 Cookie 会话（credentials: 'include'），前端不碰令牌 —— 防 XSS 窃取。
// 2. 统一解包 { data }，业务代码只拿数据。
// 3. 统一把 problem+json 转成 ApiError，页面只需 catch 后展示 message。
// 4. 401 统一跳登录（由 router 处理，这里只抛错）。
// =============================================================================

/** 后端统一成功响应结构。 */
interface ApiResponse<T> {
  data: T;
}

/** 后端 problem+json 错误结构（RFC 9457）。 */
interface ProblemDetails {
  type?: string;
  title?: string;
  status?: number;
  code?: string;
  detail?: string;
}

/** 业务侧统一异常。 */
export class ApiError extends Error {
  readonly code: string;
  readonly status: number;
  /** 服务端 Retry-After（秒）；429/503 时有值，供调用方退避而不是立即重试。 */
  readonly retryAfter?: number;
  /** 传输失败标记，不改变既有 HTTP 状态和业务码。 */
  readonly disconnected: boolean;

  /** 保留 HTTP 状态和机器码，供页面决定提示或跳转。 */
  constructor(
    /** 机器可读错误码，例如 sys.auth.unauthorized */
    code: string,
    /** 人类可读描述 */
    message: string,
    /** HTTP 状态码 */
    status: number,
    /** Retry-After 秒数（可选） */
    retryAfter?: number,
    disconnected = false,
  ) {
    super(message);
    this.name = 'ApiError';
    this.code = code;
    this.status = status;
    this.retryAfter = retryAfter;
    this.disconnected = disconnected;
  }
}

/** 解析 Retry-After 头（秒数形式；HTTP-date 形式由浏览器 fetch 归一为字符串，此处只处理秒数）。 */
function parseRetryAfter(response: Response): number | undefined {
  const raw = response.headers.get('retry-after');
  if (!raw) return undefined;
  const seconds = Number(raw);
  return Number.isFinite(seconds) && seconds >= 0 ? seconds : undefined;
}

/** problem+json 的 detail/title/code 宽松读取（payload 未知形状时回退到状态码）。 */
function problemFields(payload: unknown): ProblemDetails {
  return payload && typeof payload === 'object' ? (payload as ProblemDetails) : {};
}

// 注入展示文案，不让底层客户端反向依赖 Vue；无 UI 的调用方仍可依据状态码处理。
let errorText: ((reason: 'disconnected' | 'serverError') => string) | undefined;

/** 注册当前语言的连接与服务错误文案，切换语言后下一次请求立即生效。 */
export function setServiceErrorText(format: NonNullable<typeof errorText>): void {
  errorText = format;
}

/** 判断是否为后端连接失败；真实应用错误、过载和用户取消不属于此类。 */
export function isDisconnected(error: unknown): boolean {
  return error instanceof ApiError && error.disconnected;
}

/** 仅将网络层的 fetch 失败转换为连接提示，保留主动取消，不自动重发写请求。 */
async function send(path: string, init: RequestInit): Promise<Response> {
  try {
    return await fetch(path, { ...init, credentials: 'include' });
  } catch (error) {
    if (init.signal?.aborted || !(error instanceof TypeError)) throw error;
    throw new ApiError('client.disconnected', errorText?.('disconnected') ?? error.message, 0, undefined, true);
  }
}

/** 错误响应统一转 ApiError（JSON 错误与下载错误共用，避免各页面重复解析）。 */
function toApiError(response: Response, payload: unknown, empty = false): ApiError {
  const problem = problemFields(payload);
  // 旧版 Vite 代理断连时返回空的 text/plain 500；新版代理明确返回 502。
  const legacyProxy = response.status === 500 && empty
    && response.headers.get('content-type')?.startsWith('text/plain');
  if (legacyProxy || (payload === null && [502, 504].includes(response.status))) {
    return new ApiError('sys.internal.unexpected', errorText?.('disconnected') ?? `HTTP ${response.status}`,
      response.status, parseRetryAfter(response), true);
  }
  return new ApiError(
    typeof problem.code === 'string' ? problem.code : 'sys.internal.unexpected',
    typeof problem.detail === 'string' ? problem.detail
      : typeof problem.title === 'string' ? problem.title
      : (response.status >= 500 ? errorText?.('serverError') : undefined) ?? `HTTP ${response.status}`,
    response.status,
    parseRetryAfter(response),
  );
}

/** 全局 401 处理器（由 router 注册：清会话并跳登录）；避免 client 反向依赖 session/router 形成循环。 */
let unauthorizedHandler: (() => void) | null = null;
export function setUnauthorizedHandler(handler: () => void): void {
  unauthorizedHandler = handler;
}

/** 登录/me 接口的 401 由调用方（守卫/登录页）处理，不走全局跳转，避免重复导航。 */
function notifyUnauthorized(path: string, status: number): void {
  if (status !== 401) return;
  if (path.includes('/api/auth/login') || path.includes('/api/auth/me')) return;
  unauthorizedHandler?.();
}

/** 发起 Cookie 请求；代理错误和异常响应均保留 HTTP 状态，不向页面泄漏 HTML。 */
export async function request<T>(path: string, init: RequestInit = {}): Promise<T> {
  // HeadersInit 还可能是 Headers 或元组数组，直接展开会丢失调用方请求头。
  const headers = new Headers(init.headers);
  if (typeof init.body === 'string' && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json');
  }
  const response = await send(path, { ...init, headers });

  // 204 No Content：没有响应体，直接返回 undefined
  if (response.status === 204) {
    return undefined as T;
  }

  const text = await response.text();
  let payload: unknown = null;
  try {
    payload = text ? JSON.parse(text) : null;
  } catch {
    // 网关的 HTML / 纯文本错误没有 problem 结构，仍需保留 429/502/503 等状态。
  }

  if (!response.ok) {
    notifyUnauthorized(path, response.status);
    throw toApiError(response, payload, !text.trim());
  }

  if (!payload || typeof payload !== 'object' || !Object.hasOwn(payload, 'data')) {
    throw new ApiError('sys.internal.unexpected', `HTTP ${response.status}`, response.status);
  }
  return (payload as ApiResponse<T>).data;
}

/** multipart 上传（FormData 交浏览器生成 boundary）；成功返回解包后的 data。 */
async function upload<T>(path: string, formData: FormData, signal?: AbortSignal): Promise<T> {
  return request<T>(path, { method: 'POST', body: formData, signal });
}

/**
 * POST JSON 并下载二进制响应（导出错误报告等）。
 * 失败时按 problem+json 转 ApiError（保留 detail），成功返回 Blob 交调用方保存。
 */
async function downloadBlob(path: string, body?: unknown, signal?: AbortSignal): Promise<Blob> {
  return fetchBlob(path, {
    method: 'POST', signal,
    headers: { 'Content-Type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
}

/** GET 导出与 POST 报告共用错误和身份处理，禁止把错误 JSON 保存成文件。 */
async function fetchBlob(path: string, init: RequestInit): Promise<Blob> {
  const response = await send(path, init);
  if (!response.ok) {
    notifyUnauthorized(path, response.status);
    const payload: unknown = await response.json().catch(() => null);
    throw toApiError(response, payload);
  }
  return response.blob();
}

/** 便捷方法。写方法均可选带 AbortSignal（vue-query mutation/组件卸载时可取消）。 */
export const http = {
  get: <T>(path: string, signal?: AbortSignal) => request<T>(path, { signal }),
  post: <T>(path: string, body?: unknown, signal?: AbortSignal) =>
    request<T>(path, { method: 'POST', body: body === undefined ? undefined : JSON.stringify(body), signal }),
  put: <T>(path: string, body?: unknown, signal?: AbortSignal) =>
    request<T>(path, { method: 'PUT', body: body === undefined ? undefined : JSON.stringify(body), signal }),
  patch: <T>(path: string, body?: unknown, signal?: AbortSignal) =>
    request<T>(path, { method: 'PATCH', body: body === undefined ? undefined : JSON.stringify(body), signal }),
  delete: <T>(path: string, signal?: AbortSignal) => request<T>(path, { method: 'DELETE', signal }),
  upload,
  downloadBlob,
  getBlob: (path: string, signal?: AbortSignal) => fetchBlob(path, { method: 'GET', signal }),
};
