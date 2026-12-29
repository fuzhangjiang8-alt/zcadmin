// 依据正式 OpenAPI 和源码交叉索引渲染；接口由方法+完整路径唯一标识，模型按组件名链接。
import { infrastructure, trace } from './routes.mjs';
import { text, code, row, header, link, heading, banner, finish } from './markdown.mjs';

const modelLink = name => link(code(name), 'schema-' + name);
const titles = { auth: '身份认证', system: '系统管理', crm: '客户管理', demo: '示例', workflow: '工作流', iot: '设备监测', im: '站内聊天' };
const required = value => value ? '是' : '否';
const hasNull = schema => Array.isArray(schema.type) && schema.type.includes('null');

// 仅完全相同且唯一的内联模型折叠到命名组件，避免错误合并同形异义的 DTO。
function aliases(schemas) {
  const map = new Map();
  for (const [name, s] of Object.entries(schemas)) {
    const key = JSON.stringify(s);
    map.set(key, map.has(key) ? null : name);
  }
  return map;
}

// 递归展示数组、字典和组合结构；未命名对象由当前模型的子字段行补足。
function describe(s, names) {
  if (!s || s === true) return '任意 JSON';
  if (s.$ref) return modelLink(s.$ref.split('/').at(-1));
  const name = s.properties && names.get(JSON.stringify(s));
  if (name) return modelLink(name);
  const parts = [];
  for (const [key, label] of [['oneOf','择一'],['anyOf','至少一个'],['allOf','同时满足']]) {
    if (s[key]) parts.push(label + '（' + s[key].map(item => describe(item, names)).join('，') + '）');
  }
  if (s.items) parts.push('数组〈' + describe(s.items, names) + '〉');
  else if (s.additionalProperties) parts.push('字典〈' + describe(s.propertyNames ?? {type:'string'}, names) + ' → ' + describe(s.additionalProperties, names) + '〉');
  else if (s.type) parts.push(code([s.type].flat().filter(t => t !== 'null' || !hasNull(s)).join(' / ')));
  if (hasNull(s)) parts.push('或 null');
  if (s.format) parts.push(code(s.format));
  for (const key of ['enum','const','default','minimum','maximum','minLength','maxLength','minItems','maxItems','pattern','exclusiveMinimum','exclusiveMaximum']) {
    if (key in s) parts.push(key + '=' + code(JSON.stringify(s[key])));
  }
  return parts.join(' ') || '任意 JSON';
}

// 必填相对于直接父对象判断；必填与允许传 null 是两个独立维度。
function fields(s, names, prefix = '') {
  const lines = [];
  for (const [key, prop] of Object.entries(s.properties ?? {})) {
    const path = prefix + key;
    lines.push(row([code(path), required(s.required?.includes(key)), describe(prop, names), text(prop.description) || '—']));
    const child = prop.items ?? prop;
    if (!names.get(JSON.stringify(child))) lines.push(...fields(child, names, path + (prop.items ? '[].' : '.')));
  }
  for (const item of [...s.allOf ?? [], ...s.anyOf ?? [], ...s.oneOf ?? []]) lines.push(...fields(item, names, prefix));
  return lines;
}

// 生成请求/响应模型字典，保留 allOf 继承来源和本地扩展字段。
function models(schemas, names) {
  const lines = [heading(2, 'schemas', '数据模型'), '字段路径中的 [] 代表数组元素。必填指属性必须存在，不代表值一定非空；组合模型需一并查看引用部分。', ''];
  for (const [name, s] of Object.entries(schemas)) {
    lines.push(heading(3, 'schema-' + name, code(name)));
    if (s.description) lines.push(text(s.description), '');
    if (!s.properties) lines.push(describe(s, names), '');
    const rows = fields(s, names);
    if (rows.length) lines.push(header('字段', '必填', '类型 / 约束', '说明'), ...rows, '');
  }
  return lines;
}

// 无显式响应模型时只推导已知的 Rust 包装类型；重定向、下载不套 JSON 信封。
function resultType(response, status, signature, names) {
  if (response.content) return Object.entries(response.content).map(([type, value]) => code(type) + ' ' + describe(value.schema, names)).join('；');
  if (status === '101') return '切换通信协议';
  if (status === '204') return '无响应体';
  if (status === '200' && /Api(?:Response|Result)<\(\)>/.test(signature)) return code('{"data":null}');
  if (status === '200' && signature.includes('ApiResponse<HashMap<String, String>>')) return 'data 为字符串键值表';
  if (status === '302') return '重定向（Location）';
  if (status.startsWith('2') && signature.includes('Response')) return '文件流';
  return link('通用错误', 'errors');
}

// 逐操作展示调试所需的参数位置、认证、媒体类型和返回码。
function operation(item, names) {
  const { op, handler, label, id, group } = item;
  const lines = [heading(3, id, code(label)), text(op.summary), '', link('返回模块', 'group-' + group) +
    ' · [' + code(handler.name) + '](../' + handler.file + ') · ' + text(handler.auth), ''];
  if (op.description) lines.push(text(op.description), '');
  if (op.parameters?.length) {
    lines.push(header('参数', '位置', '必填', '类型 / 约束', '说明'));
    for (const p of op.parameters) lines.push(row([code(p.name), p.in, required(p.required), describe(p.schema, names), text(p.description) || '—']));
    lines.push('');
  }
  const body = op.requestBody;
  for (const [mime, value] of Object.entries(body?.content ?? {})) {
    const type = mime === 'multipart/form-data' ? '文件' : describe(value.schema, names);
    lines.push('**请求体（' + (body.required ? '必填' : '可选') + '）** ' + code(mime) + ' · ' + type + (body.description ? ' · ' + text(body.description) : ''), '');
  }
  lines.push(header('HTTP', '返回类型', '说明'));
  for (const [status, response] of Object.entries(op.responses)) {
    lines.push(row([status, resultType(response, status, handler.response, names), text(response.description)]));
  }
  return [...lines, ''];
}

// 业务入口按路由前缀归组，使用方法和路径生成可长期引用的锚点。
function groupsOf(api, traced) {
  const groups = new Map();
  for (const [path, ops] of Object.entries(api.paths)) {
    const group = path.split('/')[2];
    if (!groups.has(group)) groups.set(group, []);
    for (const [method, op] of Object.entries(ops)) {
      const label = method.toUpperCase() + ' ' + path;
      const id = method + path.replaceAll('/', '-').replaceAll('{', 'by-').replaceAll('}', '').replaceAll('.', '-');
      groups.get(group).push({ label, id, group, op, handler: traced.get(method + ' ' + path) });
    }
  }
  return [...groups].sort(([a],[b]) => Object.keys(titles).indexOf(a) - Object.keys(titles).indexOf(b));
}

/** 输出可独立阅读的接口索引、非契约路由、错误码和字段字典。路由或模型缺失直接失败。 */
export function interfaces(api, errors) {
  const traced = trace(api);
  const groups = groupsOf(api, traced);
  const schemas = api.components.schemas, names = aliases(schemas);
  const lines = [banner, '# 接口文档', '',
    '**' + groups.reduce((n,[,items]) => n + items.length, 0) + ' 个业务操作 · ' + Object.keys(api.paths).length + ' 条业务路径 · ' + Object.keys(schemas).length + ' 个模型**', '',
    '[数据库表文档](数据库表文档.md) · [OpenAPI ' + text(api.openapi) + '](../contracts/openapi.json) · [路由装配](../crates/kernel/src/app.rs) · 更新：' + code('cargo xtask docs'), '',
    ...groups.map(([group, items]) => '- ' + link(titles[group] || group, 'group-' + group) + '（' + items.length + '）'),
    '- ' + link('探针、监控、在线文档与兜底', 'infra') + ' · ' + link('错误码', 'errors') + ' · ' + link('数据模型', 'schemas'), '',
    '## 调用约定', '',
    '- 业务路径同时挂载在 /api 和 /api/v1 下，只列前者。按默认编译的插件生成，实际可用性以部署时启用的插件为准。',
    '- [身份提取](../crates/kernel/src/auth.rs)：会话 Cookie ' + code('zcadmin_token') + ' 或 ' + code('Authorization: Bearer <令牌>') + '。接口可能另有会话、租户、数据范围或近期认证要求。',
    '- 权限提示仅来自处理器直接调用；“检查涉及”可能是条件分支或脱敏判断，不等同于必须具备。点击函数名核对委托逻辑和业务校验。',
    '- 参数、请求体仅在声明时列出。JSON 成功响应通常为 ' + code('{"data":...}') + '；分页查看 data.data 与 data.page。上传使用 multipart，由客户端生成 boundary。',
    '- 使用 [PageQuery](../crates/kernel/src/response.rs) 时，page 默认 1，size 默认 20、上限 200；独立分页参数按接口说明。',
    '- 错误通常为 ' + code('application/problem+json') + '；响应表列出契约声明，通用错误见错误码。下载、重定向和 204 以各接口说明为准。', '',
    '示例：有用户列表权限时查询第一页（令牌占位符需替换，不要将实际凭据写入文档）。', '',
    '    GET /api/system/users?page=1&size=20 HTTP/1.1',
    '    Authorization: Bearer <令牌>', '',
    heading(2, 'infra', '探针、监控、在线文档与兜底'), header('方法与路径', '用途', '注册位置')];
  for (const [key, [name, note]] of Object.entries(infrastructure)) {
    lines.push(row([code(key.replace(/^\w+/, m => m.toUpperCase())), note, '[' + code(name) + '](../' + traced.get(key).file + ')']));
  }
  for (const [group, items] of groups) {
    lines.push('', heading(2, 'group-' + group, (titles[group] ?? group) + ' · ' + group), header('方法与路径', '功能'));
    for (const item of items) lines.push(row([link(code(item.label), item.id), text(item.op.summary)]));
    lines.push('');
    for (const item of items) lines.push(...operation(item, names));
  }
  lines.push(heading(2, 'errors', '错误码'), '[错误码契约](../contracts/errors.json) · [AppError 响应实现](../crates/kernel/src/error.rs)', '',
    '问题详情字段：type（类型 URI）、title（标题）、status（HTTP 状态码）、code（业务码）、detail（可公开的详情）。遇到 429 / 503 请遵守 Retry-After，不自动重放非幂等请求。', '', header('业务码', 'HTTP', '含义', '建议操作'));
  for (const [key, error] of Object.entries(errors)) {
    if (!key.startsWith('$')) lines.push(row([code(key), error.http, text(error['zh-CN']), text(error.action)]));
  }
  return finish([...lines, '', ...models(schemas, names)]);
}
