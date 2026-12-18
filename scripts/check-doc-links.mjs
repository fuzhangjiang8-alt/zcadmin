#!/usr/bin/env node
// =============================================================================
// 文档相对链接检查：防止代码文件拆分/移动后文档链接悄然失效。
//
// 检查范围：README.md、AGENTS.md、docs/*.md、docs/adr/*.md、plugins/*/CONTEXT.md。
// 跳过代码块、外部 URL（http/https/mailto）和纯页内锚点（#...）。
// =============================================================================

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

const files = [
  path.join(root, 'README.md'),
  path.join(root, 'AGENTS.md'),
];

for (const dir of [path.join(root, 'docs'), path.join(root, 'docs', 'adr')]) {
  if (!fs.existsSync(dir)) continue;
  for (const name of fs.readdirSync(dir)) {
    if (name.endsWith('.md')) files.push(path.join(dir, name));
  }
}

const pluginsDir = path.join(root, 'plugins');
if (fs.existsSync(pluginsDir)) {
  for (const name of fs.readdirSync(pluginsDir)) {
    const ctx = path.join(pluginsDir, name, 'CONTEXT.md');
    if (fs.existsSync(ctx)) files.push(ctx);
  }
}

const broken = [];
for (const file of files) {
  if (!fs.existsSync(file)) continue;
  const raw = fs.readFileSync(file, 'utf8').replace(/```[\s\S]*?```/g, '');
  const re = /\[[^\]]*\]\(([^)]+)\)/g;
  let match;
  while ((match = re.exec(raw)) !== null) {
    const targetRaw = match[1].trim().replace(/^<|>$/g, '');
    if (/^(https?:|mailto:|#)/.test(targetRaw)) continue;
    const [rel] = targetRaw.split('#');
    if (!rel) continue;
    // 目录链接中的空格、括号等使用 URL 转义；仓库文件名按解码后的路径核对。
    const resolved = path.resolve(path.dirname(file), decodeURIComponent(rel));
    if (!fs.existsSync(resolved)) {
      broken.push(`${path.relative(root, file)} -> ${targetRaw}`);
    }
  }
}

if (broken.length > 0) {
  console.error('❌ 发现失效文档链接：\n' + broken.map((b) => `  - ${b}`).join('\n'));
  process.exit(1);
}

console.log(`✅ 文档相对链接检查通过（共检查 ${files.length} 个 Markdown 文件）`);
