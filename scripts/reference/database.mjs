// 表结构只取重放后的系统目录。正则仅用于建表迁移导航，不参与字段和约束推导。
import { createHash } from 'node:crypto';
import { tables, columns } from './labels.mjs';
import { text, code, row, header, link, heading, banner, finish } from './markdown.mjs';

const scope = t => t.namespace + '.' + t.name;
const id = t => 'table-' + t.namespace + '-' + t.name;
const rls = t => !t.rls ? '未开启' : t.force_rls ? '强制' : '开启';
const label = (item, labels) => text(item.description || (labels[item.name] ? labels[item.name] + ' ＊' : '未注释'));

// 为同名重建表指向最后一次建表声明，实际结构还可能受后续 ALTER 影响。
function origins(files) {
  const result = new Map();
  for (const {file, schema, sql} of files) {
    const pattern = /^\s*CREATE\s+(?:UNLOGGED\s+)?TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?(?:"?(\w+)"?\.)?"?(\w+)"?\s*\(/gim;
    for (const [, ns, name] of sql.matchAll(pattern)) result.set((ns || schema) + '.' + name, file);
  }
  return result;
}

// 区分数据库默认值、标识列和生成列，避免把表达式误写成固定值。
function expression(c) {
  if (c.identity) return code('IDENTITY ' + (c.identity === 'a' ? 'ALWAYS' : 'BY DEFAULT'));
  if (c.generated) return code('GENERATED ' + c.expr + (c.generated === 's' ? ' STORED' : ' VIRTUAL'));
  return c.expr == null ? '—' : code(c.expr);
}

// 一张表对应完整字段表以及数据库自身反解的约束、索引、行策略和触发器。
function detail(t, file) {
  const meta = [link('返回目录', 'index'), 'RLS：' + rls(t)];
  if (file) meta.push('[建表迁移 ' + file.split('/').at(-1) + '](../' + file + ')');
  if (t.partition_key) meta.push('分区：' + code(t.partition_key));
  const lines = [heading(3, id(t), code(scope(t)) + ' · ' + label(t, tables)), meta.join(' · '), '',
    header('字段', 'PostgreSQL 类型', '可空', '默认值 / 生成规则', '说明')];
  for (const c of t.columns) lines.push(row([code(c.name), code(c.type), c.required ? '否' : '是', expression(c), label(c, columns)]));
  for (const [title, list] of [['约束', t.constraints], ['索引', t.indexes], ['行策略', t.policies], ['触发器', t.triggers]]) {
    if (list.length) lines.push('', '**' + title + '（' + list.length + '）**', '', ...list.map(item => '- ' + code(item)));
  }
  return [...lines, ''];
}

/** 生成全量逻辑表字典，版本指纹只覆盖正向迁移的相对路径和统一换行后的内容。 */
export function database(files, catalog) {
  const sources = origins(files);
  const total = field => catalog.reduce((sum, t) => sum + t[field].length, 0);
  const hash = createHash('sha256');
  for (const f of files) hash.update(f.file + '\0' + f.sql + '\0');
  const lines = [banner, '# 数据库表文档', '',
    '**' + catalog.length + ' 张逻辑表 · ' + total('columns') + ' 个字段 · ' + total('indexes') + ' 个索引 · ' + total('policies') + ' 条行策略**', '',
    '[接口文档](接口文档.md) · [数据架构](03-数据架构.md) · 更新：' + code('cargo xtask docs'), '',
    '> 通过临时 PostgreSQL 重放内核及插件的 ' + files.length + ' 个正向迁移，不读取配置库或业务记录。只列最终结构；月分区归入父表，不含 sqlx 版本表、内部触发器及运行期额外对象。',
    '> ＊ 为中文速查释义，其余说明来自数据库注释。可空依据列 NOT NULL；主外键、唯一性和检查条件见约束。RLS 开启不等于已通过角色隔离测试。', '',
    '迁移指纹（SHA-256）：' + code(hash.digest('hex')), '', heading(2, 'index', '按模块查表')];
  const groups = [...new Set(catalog.map(t => t.namespace))];
  groups.sort((a,b) => a === 'sys' ? -1 : b === 'sys' ? 1 : 0);
  for (const ns of groups) {
    const entries = catalog.filter(t => t.namespace === ns);
    lines.push('### ' + ns + '（' + entries.length + '）', '', header('表名', '用途', '字段', '索引', 'RLS'));
    for (const t of entries) lines.push(row([link(code(t.name), id(t)), label(t, tables), t.columns.length, t.indexes.length, rls(t)]));
    lines.push('');
  }
  for (const ns of groups) {
    lines.push('## ' + ns + ' · 表结构', '');
    for (const t of catalog.filter(t => t.namespace === ns)) lines.push(...detail(t, sources.get(scope(t))));
  }
  return finish(lines);
}
