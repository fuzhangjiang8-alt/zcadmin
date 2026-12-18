// 只解析当前仓库的 Axum 字面量挂载约定；新写法要求扩展扫描器，不能默认漏过。
import { readFileSync, readdirSync } from 'node:fs';

// 非业务入口不并入业务契约，仍逐条核对实际注册的方法、路径和函数名。
export const infrastructure = {
  'get /healthz': ['liveness', '存活探针；200 JSON：status、version、uptimeSecs、shuttingDown。'],
  'get /readyz': ['readiness', '就绪探针；200 JSON：status=ready，停机或数据库不可用时 503。'],
  'get /metrics': ['metrics_handler', 'Prometheus 文本。设置 METRICS_TOKEN 时须使用 Bearer；否则仅允许回环访问。'],
  'get /docs': ['docs', '在线接口文档 HTML；受 EXPOSE_API_DOCS 控制。'],
  'get /api/openapi.json': ['serve', '当前启用插件的 OpenAPI JSON；受 EXPOSE_API_DOCS 控制。'],
  'any /api': ['api_not_found', 'API 根路径兜底，返回 404。'],
  'any /api/{*unmatched}': ['api_not_found', '未匹配 API 兜底，返回 404，不回退到前端页面。'],
};

// 从生产源码收集声明，统一路径分隔符以保证 Windows 和 Linux 输出相同。
function sources() {
  const files = new Map();
  function walk(dir) {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const p = dir + '/' + entry.name;
      if (entry.isDirectory()) walk(p);
      else if (p.endsWith('.rs')) files.set(p, readFileSync(p, 'utf8').replaceAll('\r\n', '\n'));
    }
  }
  walk('apps/server/src');
  walk('crates/kernel/src');
  for (const plugin of readdirSync('plugins', { withFileTypes: true })) {
    if (plugin.isDirectory() && !plugin.name.startsWith('.')) walk('plugins/' + plugin.name + '/src');
  }
  return files;
}

// 遍历每个 .route 调用，兼容多方法链和各方法的 .layer(...) 包装。
export function registrations(source, prefix) {
  const s = source.replace(/\/\/[^\n]*/g, '');
  const result = [];
  for (const m of s.matchAll(/\.route\s*\(/g)) {
    const start = m.index + m[0].length;
    let i = start, depth = 1;
    while (depth && i < s.length) {
      depth += s[i] === '(' ? 1 : s[i] === ')' ? -1 : 0;
      i++;
    }
    const chunk = s.slice(start, i - 1).replace(/\s+/g, ' ').trim();
    const path = /^"([^"]+)"\s*,/.exec(chunk)?.[1];
    const verbs = [...chunk.matchAll(/\b(get|post|patch|delete|put|options|head|trace|any)\s*\(\s*([\w:]+)\s*\)/g)];
    if (depth || !path || !verbs.length || verbs.length !== [...chunk.matchAll(/\b(get|post|patch|delete|put|options|head|trace|any)\s*\(/g)].length) {
      throw Error('无法识别路由，请扩展扫描规则：' + chunk);
    }
    for (const [, verb, target] of verbs) result.push([verb + ' ' + prefix + path, target.split('::').at(-1)]);
  }
  return result;
}

// 只显示处理器中能定位的检查，不把条件检查当成所有请求都必需的权限。
function guards(args, body, constants) {
  const notes = [/\bCurrentUser\b/.test(args) ? '需要登录身份' : '按认证流程校验（见处理器）'];
  if (/require_platform\(&user\)/.test(body)) notes.push('平台超级管理员');
  const fresh = /require_fresh_auth\((\d+)\)/.exec(body);
  if (fresh) notes.push('近期认证 ≤ ' + fresh[1] + ' 秒');
  for (const m of body.matchAll(/(require_perm\(&user, |perm::require\(&user, |has_permission\()([\w:"]+)\)/g)) {
    const token = m[2];
    const value = token.startsWith('"') ? token.slice(1,-1) : constants.get(token.split('::').at(-1));
    if (!value && token.includes('::')) throw Error('无法解析权限常量：' + token);
    notes.push((m[1].startsWith('has') ? '检查涉及 ' : '要求 ') + (value || '运行时权限'));
  }
  return [...new Set(notes)].join('；');
}

// 解析处理器位置、参数提取器和响应签名，按方法和完整路径索引（operationId 可能重名）。
function handlers(files) {
  const result = new Map();
  for (const [file, s] of files) {
    const plugin = file.split('/')[1];
    const perms = files.get(file.startsWith('plugins/') ? 'plugins/' + plugin + '/src/perm.rs' : 'crates/kernel/src/perms.rs') ?? '';
    const constants = new Map([...perms.matchAll(/pub const (\w+): &str = "([^"]+)"/g)].map(m => [m[1], m[2]]));
    const pattern = /#\[utoipa::path\(([\s\S]*?)\)\]\s*(?:#\[[^\]]+\]\s*)?(?:pub(?:\(crate\))?\s+)?async fn (\w+)\s*\(([\s\S]*?)\)\s*->([^\{]*)\{([\s\S]*?)\n\}/g;
    for (const [, attr, name, args, response, body] of s.matchAll(pattern)) {
      const key = attr.trim().split(',')[0] + ' ' + attr.match(/path\s*=\s*"([^"]+)"/)?.[1];
      if (result.has(key)) throw Error('重复处理器：' + key);
      result.set(key, { file, name, args, response: response.trim(), auth: guards(args, body, constants) });
    }
  }
  return result;
}

/** 核对路由、注解和导出结果。返回每个入口的源文件和鉴权提示，不连接运行中的服务。 */
export function trace(api) {
  const files = sources();
  const result = handlers(files);
  const auth = files.get('crates/kernel/src/auth.rs');
  // 路径和 v1 别名均来自应用装配；改为其他前缀时必须先更新文档与扫描规则。
  const app = files.get('crates/kernel/src/app.rs').replace(/\/\/[^\n]*/g, '');
  const mounts = [...app.matchAll(/\.nest\(\s*(?:&format!\()?"([^"]+)"/g)].map(m => m[1]);
  for (const path of ['auth', 'system', '{}']) {
    for (const prefix of ['/api/', '/api/v1/']) {
      if (!mounts.includes(prefix + path)) throw Error('未找到应用挂载：' + prefix + path);
    }
  }
  const found = new Set();
  for (const [file, s] of files) {
    const module = file.split('/').at(-1).slice(0, -3);
    const prefix = file.startsWith('plugins/') ? '/api/' + file.split('/')[1]
      : ['app','health'].includes(module) ? ''
      : auth.includes('crate::' + module + '::router()') ? '/api/auth' : '/api/system';
    for (const [key, name] of registrations(s, prefix)) {
      if (found.has(key)) throw Error('重复挂载：' + key);
      found.add(key);
      if (infrastructure[key]?.[0] === name) { result.set(key, { file, name }); continue; }
      const [method, url] = key.split(' ');
      const op = api.paths[url]?.[method], h = result.get(key);
      if (!op || op.operationId !== name || h?.name !== name) throw Error('路由与 OpenAPI 不一致：' + key + ' (' + file + ')');
      const params = op.parameters ?? [];
      for (const [, id] of url.matchAll(/\{(\w+)\}/g)) {
        if (!params.some(p => p.in === 'path' && p.name === id && p.required)) throw Error('缺少路径参数 ' + key + ': ' + id);
      }
      if (h.args.includes('Query<') && !params.some(p => p.in === 'query')) throw Error('缺少查询参数：' + key);
      if (/Json<|Multipart/.test(h.args) && !op.requestBody) throw Error('缺少请求体：' + key);
    }
  }
  const expected = Object.entries(api.paths).flatMap(([url, ops]) => Object.keys(ops).map(m => m + ' ' + url));
  for (const key of [...expected, ...Object.keys(infrastructure), ...result.keys()]) {
    if (!found.has(key)) throw Error('未找到实际路由：' + key);
  }
  return result;
}
