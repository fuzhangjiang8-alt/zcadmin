// =============================================================================
// User-Agent 简化展示（纯函数，便于单测）
//
// 会话/审计列表直接展示原始 UA（Mozilla/5.0 (Windows NT 10.0; ...) ...）可读性很差，
// 这里只提取「浏览器 + 主版本 · 操作系统」用于列表，原文仍放 tooltip 供排查。
// 只做展示归类，不用于任何安全判断（UA 可被客户端伪造）。
// =============================================================================

/** 解析结果：浏览器与系统名称（未知时为空串）。 */
export interface UaSummary {
  browser: string;
  os: string;
}

// 与 Flutter 登录和二次验证使用的产品标识一致。旧 Dart UA 不能区分运行平台。
const NATIVE = /^Zc(Mobile|Desktop)\/1 \((Android|iOS|Windows|macOS|Linux)\)$/;
export const sourceKinds = ['mobile', 'desktop', 'browser', 'unknown'] as const;
export type SourceKind = typeof sourceKinds[number];

/** 只标识会话声明的客户端类型。手机浏览器不是手机 App，未知 UA 不兜底为管理端。 */
export function sessionSource(ua: string | null | undefined): SourceKind {
  const raw = ua?.trim() ?? '';
  const native = NATIVE.exec(raw);
  if (native) {
    const mobile = ['Android', 'iOS'].includes(native[2]);
    if (mobile !== (native[1] === 'Mobile')) return 'unknown';
    return mobile ? 'mobile' : 'desktop';
  }
  return raw.startsWith('Mozilla/') && BROWSERS.some(([pattern]) => pattern.test(raw)) ? 'browser' : 'unknown';
}

const BROWSERS: [RegExp, string][] = [
  [/Edg(?:e|A|iOS)?\/(\d+)/, 'Edge'],
  [/OPR\/(\d+)/, 'Opera'],
  [/HeadlessChrome\/(\d+)/, 'Headless Chrome'],
  [/(?:Chrome|CriOS)\/(\d+)/, 'Chrome'],
  [/(?:Firefox|FxiOS)\/(\d+)/, 'Firefox'],
  [/Version\/(\d+)[^ ]* (?:Mobile\/\S+ )?Safari\//, 'Safari'],
];

const SYSTEMS: [RegExp, string][] = [
  [/Windows NT 10\.0/, 'Windows 10/11'],
  [/Windows NT/, 'Windows'],
  [/iPhone|iPad|iPod/, 'iOS'],
  [/Android/, 'Android'],
  [/Mac OS X/, 'macOS'],
  [/Linux/, 'Linux'],
];

/** 解析 UA；非浏览器客户端（curl、node、脚本）返回首段产品名作为 browser。 */
export function parseUserAgent(ua: string | null | undefined): UaSummary {
  const raw = (ua ?? '').trim();
  if (!raw) return { browser: '', os: '' };
  const native = NATIVE.exec(raw);
  if (native && sessionSource(raw) !== 'unknown') return { browser: 'Flutter', os: native[2] };
  let browser = '';
  for (const [re, name] of BROWSERS) {
    const m = re.exec(raw);
    if (m) {
      browser = `${name} ${m[1]}`;
      break;
    }
  }
  const os = SYSTEMS.find(([re]) => re.test(raw))?.[1] ?? '';
  if (!browser && !os) {
    // 非浏览器：取首个产品标识（如 "curl/8.4.0" → "curl/8.4.0"，"node" → "node"）。
    browser = raw.split(/[\s(]/)[0].slice(0, 40);
  }
  return { browser, os };
}

/** 单行展示文本：`Chrome 120 · Windows 10/11`；空 UA 返回 `-`。 */
export function formatUserAgent(ua: string | null | undefined): string {
  const { browser, os } = parseUserAgent(ua);
  const text = [browser, os].filter(Boolean).join(' · ');
  return text || '-';
}

/** 操作来源只读本次请求审计摘要，不从登录环境或查看端推断。 */
export const operationKinds = [...sourceKinds, 'api', 'unrecorded'] as const;
export function operationSource(detail?: Record<string, unknown> | null) {
  return operationKinds.find(value => value === detail?.requestOrigin) ?? 'unrecorded';
}
