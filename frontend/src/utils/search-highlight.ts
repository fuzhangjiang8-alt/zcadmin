// =============================================================================
// 关键字高亮切片（纯函数，列表搜索高亮共用）
//
// 职责：把文本按关键字切成「命中 / 未命中」片段供模板渲染。
// 边界：不生成 HTML；调用方用 v-for 渲染，避免 v-html 注入风险。
// =============================================================================

/** 高亮片段：hit 为 true 表示命中搜索关键字。 */
export interface HighlightPart {
  text: string;
  hit: boolean;
}

/**
 * 按关键字切分文本（大小写不敏感）。
 *
 * @param text 原始文本（空值按空串处理）
 * @param keyword 搜索关键字；为空时返回单个普通片段
 */
export function highlightParts(text: string | null | undefined, keyword: string): HighlightPart[] {
  const value = text ?? '';
  const kw = keyword.trim().toLowerCase();
  if (!kw) return [{ text: value, hit: false }];
  const parts: HighlightPart[] = [];
  const lower = value.toLowerCase();
  let start = 0;
  let pos = lower.indexOf(kw);
  while (pos >= 0) {
    if (pos > start) parts.push({ text: value.slice(start, pos), hit: false });
    parts.push({ text: value.slice(pos, pos + kw.length), hit: true });
    start = pos + kw.length;
    pos = lower.indexOf(kw, start);
  }
  if (start < value.length) parts.push({ text: value.slice(start), hit: false });
  return parts;
}
