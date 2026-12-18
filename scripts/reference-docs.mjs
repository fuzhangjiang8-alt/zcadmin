#!/usr/bin/env node
// xtask 传入当前服务导出的 OpenAPI。先完整计算、校验，再按需更新；--check 从不改仓库文件。
import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync, watch, writeFileSync } from 'node:fs';
import { directory, indexPath } from './reference/directory.mjs';
import { database } from './reference/database.mjs';
import { interfaces } from './reference/api.mjs';
import { migrations, catalog } from './reference/postgres.mjs';

const read = file => readFileSync(file, 'utf8').replaceAll('\r\n', '\n');

// 同一批使用相同输入；没有变更时不重写，便于编辑器和版本控制识别真实变化。
function generate(check) {
  const contract = read(0);
  const api = interfaces(JSON.parse(contract), JSON.parse(read('contracts/errors.json')));
  const files = migrations('.');
  const db = database(files, catalog(files));
  const outputs = [['contracts/openapi.json', contract], ['docs/数据库表文档.md', db], ['docs/接口文档.md', api]];
  outputs.push([indexPath, directory(outputs)]);
  const changed = outputs.filter(([path, value]) => !existsSync(path) || read(path) !== value);
  if (check && changed.length) throw Error('以下文件缺失或过期，运行 cargo xtask docs 并提交：' + changed.map(([path]) => path).join('、'));
  for (const [path, content] of changed) {
    writeFileSync(path, content, 'utf8');
    console.log('  已更新 ' + path);
  }
  if (!changed.length) console.log('  OpenAPI、数据库表文档、接口文档和文档目录均与源码一致');
}

// 初次立即生成；保存事件合并后串行处理。编译错误保留上一版，等待开发者继续修改。
function observe() {
  let timer;
  function update() {
    const child = spawnSync('cargo', ['xtask', 'docs'], { stdio: 'inherit', windowsHide: true });
    if (child.status !== 0) console.error('文档更新失败，修复后保存可重试。', child.error?.message ?? '');
  }
  for (const dir of ['crates/kernel', 'apps/server', 'plugins', 'scripts', 'contracts', 'docs', '.']) {
    watch(dir, { recursive: dir !== '.' }, (_, file) => {
      if (!file) return;
      const path = file.replaceAll('\\', '/');
      const relevant = dir === '.' ? /^Cargo\.(toml|lock)$/.test(path)
        : dir === 'docs' ? path.endsWith('.md') && !['接口文档.md', '数据库表文档.md', '文档目录.md'].includes(path)
        : dir === 'contracts' ? path === 'errors.json'
        : dir === 'scripts' ? /^reference(\/.*|-docs\.mjs)$/.test(path)
        : /\.(rs|sql|toml)$/.test(path);
      if (!relevant) return;
      clearTimeout(timer);
      timer = setTimeout(update, 800);
    });
  }
  console.log('监听文档输入，按 Ctrl+C 退出。');
  update();
}

try {
  const mode = process.argv[2];
  if (mode === '--watch') observe();
  else if (mode === '--write' || mode === '--check') generate(mode === '--check');
  else throw Error('请从仓库根执行 cargo xtask docs [--check|--watch]');
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
