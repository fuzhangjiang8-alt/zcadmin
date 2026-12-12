// =============================================================================
// 审计 detail 摘要（纯函数，便于单测）
//
// 审计 detail 是任意 JSON；列表直接 JSON.stringify 会出现大段 {"ip":"..","userAgent":".."}，
// 其中 ip / userAgent 已有独立列。这里把顶层字段转成 `字段: 值` 的短文本：
// - 跳过已单独成列的字段；
// - 字段名优先用调用方提供的本地化标签，未知字段保留原名；
// - 对象/数组值压缩为短 JSON，整体截断，完整内容仍由「详情」弹窗展示。
// =============================================================================

/** 已在审计表独立成列、摘要中不再重复的字段。 */
const HIDDEN_KEYS = new Set(['ip', 'userAgent', 'user_agent']);

/** 生成摘要；detail 为空或只含隐藏字段时返回 `-`。 */
export function summarizeDetail(
  detail: Record<string, unknown> | null | undefined,
  fieldLabels: Record<string, string>,
  maxLength = 80,
): string {
  if (!detail || typeof detail !== 'object') return '-';
  const parts: string[] = [];
  for (const [key, value] of Object.entries(detail)) {
    if (HIDDEN_KEYS.has(key) || value === null || value === undefined || value === '') continue;
    const text = typeof value === 'object' ? JSON.stringify(value) : String(value);
    parts.push(`${fieldLabels[key] ?? key}: ${text}`);
  }
  if (parts.length === 0) return '-';
  const joined = parts.join('；');
  return joined.length > maxLength ? `${joined.slice(0, maxLength)}…` : joined;
}
