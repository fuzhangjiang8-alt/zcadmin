// 文档目录与后端嵌入边界保持一致，仅收录 docs 下的非隐藏普通 .md 文件。
import { readdirSync, readFileSync } from 'node:fs';
import { banner, text } from './markdown.mjs';

export const indexPath = 'docs/文档目录.md';
const groups = ['常用参考', '架构与开发', '架构决策 ADR', '分析与验收'];

// 同一份目录同时用于仓库 Markdown 阅读与后台目录导航。
function collect(folder, grouped, pending) {
  for (const entry of readdirSync(folder, { withFileTypes: true })) {
    const file = folder + '/' + entry.name;
    if (entry.name.startsWith('.') || file === indexPath) continue;
    if (entry.isDirectory()) collect(file, grouped, pending);
    if (!entry.isFile() || !file.endsWith('.md') || pending.has(file)) continue;
    add(grouped, file, readFileSync(file, 'utf8'));
  }
}

// 优先采用一级标题，历史同名分析报告追加日期，避免链接歧义。
function add(grouped, file, source) {
  const path = file.slice(5);
  const group = /^(数据库表文档|接口文档|企业级管理后台-架构设计)\.md$/.test(path) ? 0
    : /^\d\d-/.test(path) ? 1 : path.startsWith('adr/') ? 2 : 3;
  let title = source.match(/^#\s+(.+)$/m)?.[1]?.trim() || path.slice(0, -3);
  const date = path.match(/\d{4}-\d{2}-\d{2}/)?.[0];
  if (date && !title.includes(date)) title += ' · ' + date;
  grouped[group].push({ path, title });
}

/** 按主题为全部文档生成相对链接；使用本轮即将写入的两份文档，支持首次生成。 */
export function directory(outputs) {
  const grouped = groups.map(() => []);
  const pending = new Map(outputs.filter(([path]) => path.startsWith('docs/')));
  collect('docs', grouped, pending);
  for (const [file, source] of pending) add(grouped, file, source);
  const lines = [banner, '# 文档目录', '', '共 ' + grouped.flat().length + ' 篇文档。点击标题阅读，历史分析与验收记录以文内日期为准。', ''];
  grouped.forEach((items, i) => {
    lines.push('## ' + groups[i], '');
    for (const { path, title } of items.sort((a,b) => a.path < b.path ? -1 : 1)) {
      const target = path.replace(/[ #%()?]/g, c => '%' + c.charCodeAt(0).toString(16).toUpperCase());
      lines.push('- [' + text(title) + '](' + target + ')');
    }
    lines.push('');
  });
  return lines.join('\n');
}
