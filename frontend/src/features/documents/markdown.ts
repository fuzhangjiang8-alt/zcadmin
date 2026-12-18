// 仓库 Markdown 的块级解析：不执行 HTML、脚本或图表语法；仅识别生成器使用的空锚点。
export interface DocumentFile { path: string; content: string }
export interface Heading { kind: 'heading'; level: number; title: string; id: string }
export type Block = Heading | { kind: 'table'; rows: string[][] }
  | { kind: 'code'; language: string; text: string }
  | { kind: 'paragraph' | 'quote' | 'rule'; text: string }
  | { kind: 'list'; ordered: boolean; items: string[] };
const tick = String.fromCharCode(96);
const fence = new RegExp('^ *(' + tick + '{3,}|~{3,})(.*)$');
const list = /^(\s*)([-*+]|\d+\.)\s+(.+)/;
const anchor = /^<a\s+id="([\w.:-]+)"><\/a>$/;
const headingPattern = /^(#{1,6})\s+(.+)/;
const divider = /^\s*\|?\s*:?-{3,}:?\s*\|[\s:|-]*$/;

/** 去掉展示标记，供章节目录和全文检索使用；不读取 Markdown 链接中隐藏的路径。 */
export function plain(s: string): string {
  return s.replace(/\[([^\]]+)\]\([^)]+\)/g, '$1').replaceAll('**', '').replaceAll(tick, '')
    .replace(/&#(91|93|96|124);/g, (_, n) => String.fromCharCode(Number(n)))
    .replaceAll('&lt;', '<').replaceAll('&gt;', '>').replaceAll('&amp;', '&');
}

// 仅按未转义的竖线分列，保留行内代码里的竖线操作符。
function cells(line: string): string[] {
  return line.trim().replace(/^\||\|$/g, '').split(/(?<!\\)\|/).map(x => x.trim().replaceAll('\\|','|'));
}

// 显式锚点优先；普通标题使用可复现的章节名，并为重复标题编号。
function heading(match: RegExpMatchArray, explicit: string, ids: Set<string>): Heading {
  const name = plain(match[2].trim());
  const base = explicit || name.toLowerCase().replace(/[^\p{L}\p{N}\s_-]/gu, '').replace(/\s/g, '-') || 'section';
  let id = base, n = 0;
  while (ids.has(id)) id = base + '-' + ++n;
  ids.add(id);
  return { kind: 'heading', id, title: name, level: match[1].length };
}

// 普通段落到空行或新的块级语法结束，硬换行由阅读器保留。
function startsBlock(lines: string[], i: number): boolean {
  const s = lines[i];
  return !s?.trim() || headingPattern.test(s) || fence.test(s) || list.test(s) || /^\s*(>|---+$|<!--|<a |    )/.test(s)
    || divider.test(lines[i + 1] ?? '');
}

/** 解析正文并保留标题、代码、列表、引用、表格等块的顺序，代码中的标题不进入大纲。 */
export function parseMarkdown(content: string): Block[] {
  const lines = content.replace(/^\uFEFF/, '').split(/\r?\n/);
  const blocks: Block[] = [], ids = new Set<string>();
  let explicit = '', i = 0;
  while (i < lines.length) {
    const line = lines[i++], s = line.trim();
    if (!s || /^<!--.*-->$/.test(s)) continue;
    const mark = s.match(anchor), h = line.match(headingPattern), open = line.match(fence), item = line.match(list);
    if (mark) { explicit = mark[1]; continue; }
    if (h) { blocks.push(heading(h, explicit, ids)); explicit = ''; continue; }
    if (open || line.startsWith('    ') && !item) {
      const body = open ? [] : [line.slice(4)];
      while (i < lines.length && (open ? !lines[i].trim().startsWith(open[1]) : lines[i].startsWith('    '))) {
        body.push(lines[i++].slice(open ? 0 : 4));
      }
      if (open && i < lines.length) i++;
      blocks.push({ kind: 'code', language: open?.[2].trim() ?? '', text: body.join('\n') });
    } else if (line.includes('|') && divider.test(lines[i] ?? '')) {
      const rows = [cells(line)];
      i++;
      while (i < lines.length && lines[i].includes('|') && (lines[i].trimStart().startsWith('|') || !startsBlock(lines, i))) rows.push(cells(lines[i++]));
      blocks.push({ kind: 'table', rows });
    } else if (item) {
      const ordered = item[2].endsWith('.'), items = [item[3]];
      while (i < lines.length) {
        const next = lines[i].match(list);
        if (!next || next[2].endsWith('.') !== ordered) break;
        items.push(next[3]); i++;
      }
      blocks.push({ kind: 'list', ordered, items });
    } else if (s.startsWith('>')) {
      const body = [s.slice(1).trim()];
      while (lines[i]?.startsWith('>')) body.push(lines[i++].slice(1).trim());
      blocks.push({ kind: 'quote', text: body.join('\n') });
    } else if (/^---+$/.test(s)) blocks.push({ kind: 'rule', text: '' });
    else {
      const body = [line];
      while (!startsBlock(lines, i)) body.push(lines[i++]);
      blocks.push({ kind: 'paragraph', text: body.join('\n') });
    }
  }
  return blocks;
}

/** 只解析当前快照内的相对路径或页内锚点；拒绝目录外文件、外部协议及未知文档。 */
export function destination(current: string, href: string, paths: ReadonlySet<string>) {
  if (/^[a-z][\w+.-]*:|^\/|\\/i.test(href)) return;
  try {
    const [file, hash] = href.split('#');
    const parts = current.split('/');
    if (file) {
      parts.pop();
      for (const part of decodeURIComponent(file).split('/')) {
        if (part === '..') { if (!parts.length) return; parts.pop(); }
        else if (part && part !== '.') parts.push(part);
      }
    }
    const path = parts.join('/');
    if (paths.has(path)) return { path, id: decodeURIComponent(hash ?? '') };
  } catch { return; }
}

// 一个命中对应一节，保留原始可读片段和稳定锚点；长文档不按每次关键词出现重复列出。
interface Section { id: string; title: string; text: string; lower: string }
export interface Article { path: string; title: string; blocks: Block[]; headings: Heading[]; sections: Section[] }
export interface Hit { path: string; title: string; id: string; section: string; excerpt: string; rank: number }

/** 按文件建立非持久化的阅读模型，标题和全文索引共享一次解析，退出页面即释放。 */
export function article(file: DocumentFile): Article {
  const blocks = parseMarkdown(file.content);
  const headings = blocks.filter((b): b is Heading => b.kind === 'heading');
  const title = headings.find(h => h.level === 1)?.title || file.path.replace(/\.md$/, '');
  const sections: Section[] = [];
  let id = '', name = title, body: string[] = [];
  function flush() {
    const text = body.join(' ').replace(/\s+/g,' ').trim();
    sections.push({ id, title: name, text, lower: text.toLowerCase() });
    body = [];
  }
  for (const b of blocks) {
    if (b.kind === 'heading') {
      if (body.length || id) flush();
      id = b.id; name = b.title;
    } else if (b.kind === 'table') body.push(plain(b.rows.flat().join(' ')));
    else if (b.kind === 'list') body.push(plain(b.items.join(' ')));
    else body.push(b.kind === 'code' ? b.text : plain(b.text));
  }
  flush();
  return { path: file.path, title, blocks, headings, sections };
}

/** 以文档标题、章节标题、正文的顺序排序，摘取命中位置两侧内容。 */
export function searchArticles(articles: Article[], input: string): Hit[] {
  const term = input.trim().toLowerCase();
  if (!term) return [];
  const hits: Hit[] = [];
  for (const doc of articles) {
    const fileHit = (doc.title + ' ' + doc.path).toLowerCase().includes(term);
    doc.sections.forEach((s, i) => {
      const pos = s.lower.indexOf(term);
      const rank = i === 0 && fileHit ? 0 : s.title.toLowerCase().includes(term) ? 1 : 2;
      if (rank === 2 && pos === -1) return;
      const start = Math.max(0, pos - 22);
      const excerpt = (start ? '…' : '') + s.text.slice(start, start + 92) + (s.text.length > start + 92 ? '…' : '');
      hits.push({ path: doc.path, title: doc.title, id: s.id, section: s.title, excerpt, rank });
    });
  }
  return [0, 1, 2].flatMap(rank => hits.filter(hit => hit.rank === rank));
}

/** 从自动生成的目录取得分组和展示名；目录暂未同步的文档仍可在“其他”中找到。 */
export function categories(articles: Article[], other: string, directory: string) {
  const groups = new Map<string, { path: string; title: string }[]>();
  const remaining = new Set(articles.map(doc => doc.path));
  remaining.delete(directory);
  let group = other;
  for (const b of articles.find(d => d.path === directory)?.blocks ?? []) {
    if (b.kind === 'heading' && b.level === 2) group = b.title;
    if (b.kind !== 'list') continue;
    for (const item of b.items) {
      const match = item.match(/^\[(.+)\]\((.+)\)$/);
      if (!match) continue;
      const target = destination(directory, match[2], remaining);
      if (!target) continue;
      if (!groups.has(group)) groups.set(group, []);
      groups.get(group)?.push({ path: target.path, title: plain(match[1]) });
      remaining.delete(target.path);
    }
  }
  if (remaining.size) groups.set(other, articles.filter(d => remaining.has(d.path)));
  return [...groups].map(([name, files]) => ({ name, files }));
}
