//! 启动测试脚本的命令行参数与帮助文本。
//! 边界：只解析参数与 URL/列表等纯值，不读取配置、不启动进程、不访问网络。

export const DEFAULT_BACKEND_PORT = 8080;
export const DEFAULT_FRONTEND_PORT = 5173;
export const DEFAULT_TIMEOUT_SEC = 120;
export const DEFAULT_PASSWORD = 'admin123456';

const BOOLEAN_FLAGS = new Map([
  ['help', 'help'],
  ['h', 'help'],
  ['skipfrontend', 'skipFrontend'],
  ['skipbackend', 'skipBackend'],
  ['attach', 'attach'],
  ['keeprunning', 'keepRunning'],
  ['stop', 'stop'],
  ['install', 'install'],
  ['nobuild', 'noBuild'],
  ['skipdbcheck', 'skipDbCheck'],
]);

const VALUE_OPTIONS = new Map([
  ['dburl', 'dbUrl'],
  ['config', 'configPath'],
  ['configpath', 'configPath'],
  ['backendurl', 'backendUrl'],
  ['backendport', 'backendPort'],
  ['frontendurl', 'frontendUrl'],
  ['frontendport', 'frontendPort'],
  ['timeoutsec', 'timeoutSec'],
  ['username', 'username'],
  ['password', 'password'],
  ['tenant', 'tenant'],
  ['disabledplugins', 'disabledPlugins'],
  ['expectedplugins', 'expectedPlugins'],
  ['toolchain', 'toolchain'],
]);

export const HELP_TEXT = `zcadmin 启动测试脚本（默认连接本地 PostgreSQL）

用法：
  node scripts/start-test.mjs [选项]
  powershell -ExecutionPolicy Bypass -File scripts/start-test.ps1 [选项]

默认行为：
  读取 config/default.toml 的本地数据库，构建并启动后端与 Vite 前端，
  检查健康探针、登录、插件清单/路由/菜单、前端页面与插件模块，最后停止本次进程。

常用选项：
  --skip-frontend            只启动/检查后端
  --skip-backend             不启动后端，测试已有后端（仍检查插件）
  --attach                   不启动/停止任何进程，只检查已有前后端
  --keep-running             检查通过后保留服务，配合 --stop 停止
  --stop                     停止由 --keep-running 保留的服务
  --backend-port <端口>      后端监听端口（默认 ${DEFAULT_BACKEND_PORT}）
  --frontend-port <端口>     前端监听端口（默认 ${DEFAULT_FRONTEND_PORT}）
  --backend-url <URL>        --attach/--skip-backend 时指定后端地址
  --frontend-url <URL>       --attach 时指定前端地址
  --db-url <URL>             数据库连接串（默认 DATABASE_URL 或 config/default.toml）
  --config <路径>            配置文件（默认 config/default.toml）
  --username <用户名>        登录用户名（默认 AUTH_DEV_USERNAME 或 admin）
  --password <口令>          登录口令（默认 AUTH_DEV_PASSWORD 或 ${DEFAULT_PASSWORD}）
  --tenant <租户编码>        登录租户（单租户可省略）
  --disabled-plugins <列表>  运行时禁用插件，逗号分隔（覆盖 DISABLED_PLUGINS）
  --expected-plugins <列表>  预期启用插件，逗号分隔（默认取 server 默认 features）
  --toolchain <名称>         指定 rustup 工具链（等价 RUSTUP_TOOLCHAIN）
  --timeout-sec <秒>         等待服务就绪超时（默认 ${DEFAULT_TIMEOUT_SEC}）
  --no-build                 跳过后端 cargo build
  --install                  前端依赖缺失时自动 npm ci
  --skip-db-check            跳过启动前数据库预检
  --help                     显示帮助

示例：
  node scripts/start-test.mjs
  node scripts/start-test.mjs --skip-frontend --no-build
  node scripts/start-test.mjs --disabled-plugins demo --skip-frontend
  node scripts/start-test.mjs --keep-running
  node scripts/start-test.mjs --attach --backend-url http://127.0.0.1:8080 --frontend-url http://127.0.0.1:5173
  node scripts/start-test.mjs --stop

Windows 上 MSVC 构建环境不完整且已安装 GNU 工具链时会自动回退；
也可用 --toolchain 1.89.0-x86_64-pc-windows-gnu 或 RUSTUP_TOOLCHAIN 显式指定
（需已安装 MinGW 并加入 PATH）。
`;

/** 把 `--foo-bar` / `-FooBar` 统一成 `foobar`，兼容 PowerShell 与 Node 两种参数风格。 */
function normalizeKey(raw) {
  return raw.replace(/^-+/, '').replace(/[-_]/g, '').toLowerCase();
}

/** 解析命令行；未知参数直接报错，避免静默忽略导致测试目标不符。 */
export function parseArgs(argv) {
  const opts = {};
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (typeof arg !== 'string' || !arg.startsWith('-') || arg === '-') {
      throw new Error(`无法识别的参数: ${arg}`);
    }
    const eq = arg.indexOf('=');
    const key = normalizeKey(eq >= 0 ? arg.slice(0, eq) : arg);
    let value = eq >= 0 ? arg.slice(eq + 1) : undefined;
    if (BOOLEAN_FLAGS.has(key)) {
      const name = BOOLEAN_FLAGS.get(key);
      opts[name] = value === undefined ? true : !['false', '0', 'no', 'off'].includes(value.toLowerCase());
      continue;
    }
    if (VALUE_OPTIONS.has(key)) {
      const name = VALUE_OPTIONS.get(key);
      if (value === undefined) {
        i += 1;
        if (i >= argv.length) throw new Error(`参数 ${arg} 缺少值`);
        value = argv[i];
      }
      opts[name] = value;
      continue;
    }
    throw new Error(`未知参数: ${arg}（使用 --help 查看用法）`);
  }
  return opts;
}

/** 脱敏数据库连接串，日志和错误消息里只保留主机与库名。 */
export function maskUrl(raw) {
  return String(raw)
    .replace(/(postgres(?:ql)?:\/\/[^:/@\s]+:)[^@\s]*@/i, '$1***@')
    .replace(/([?&](?:password|pass)=)[^&\s]*/gi, '$1***');
}

/** 提取 PostgreSQL URL 的主机与端口；无法解析时返回 null，由后端 /readyz 做最终校验。 */
export function parsePostgresUrl(raw) {
  try {
    const url = new URL(raw);
    if (!['postgres:', 'postgresql:'].includes(url.protocol)) return null;
    const host = url.hostname.replace(/^\[|\]$/g, '');
    const port = Number(url.port || 5432);
    if (!host || !Number.isInteger(port) || port < 1 || port > 65535) return null;
    return { host, port };
  } catch {
    return null;
  }
}

export function parseList(value) {
  return String(value ?? '')
    .split(',')
    .map((item) => item.trim())
    .filter(Boolean);
}

export function parsePort(value, label, fallback) {
  if (value === undefined || value === null || String(value).trim() === '') return fallback;
  const port = Number(String(value).trim());
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    throw new Error(`${label} 必须是 1~65535 的整数`);
  }
  return port;
}

export function parseTimeoutMs(value) {
  if (value === undefined) return DEFAULT_TIMEOUT_SEC * 1000;
  const seconds = Number(String(value).trim());
  if (!Number.isFinite(seconds) || seconds <= 0) throw new Error('--timeout-sec 必须是正数');
  return Math.round(seconds * 1000);
}
