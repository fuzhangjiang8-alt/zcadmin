# 卓才智能

Rust（Axum + sqlx）与 Vue 3 管理平台，采用模块化单体和编译期插件。PostgreSQL 是主存储，内核提供身份、权限、租户、审计、文件及公共运行能力。

## 快速开始

环境：Rust 1.89+、PostgreSQL 16+、Node 22 较新版本或 24。工具链锁定见 `rust-toolchain.toml`。Windows GNU Rust 需将已安装的 MinGW bin 加入 PATH，默认主机为 MSVC 时先执行 `$env:RUSTUP_TOOLCHAIN="1.89.0-x86_64-pc-windows-gnu"`；前端测试使用 Node 类型擦除与 registerHooks。

```bash
# 根目录；已有 PostgreSQL 时可跳过 compose，用 DATABASE_URL 指定开发库
docker compose up -d postgres
cargo run -p server

# 另开终端，在 frontend/ 中运行
cd frontend
npm ci
npm run dev
```

前端默认 `http://localhost:5173`，后端 `http://127.0.0.1:8080`。检查 `/healthz` 和 `/readyz`。
空库初始化账号来自 `config/default.toml`，仅供开发；生产通过 `AUTH_DEV_PASSWORD` 提供强口令，已有账号密码不会被覆盖。
Windows 也可用 `powershell -ExecutionPolicy Bypass -File scripts/dev.ps1` 启动后端。

### 本地启动自检

默认读取 `config/default.toml` 的本地 PostgreSQL（可用 `DATABASE_URL` 或 `--db-url` 覆盖），构建并启动后端与 Vite 前端，检查健康探针、登录、插件清单/路由/菜单、前端页面及插件模块，结束后自动停止本次启动的进程。日志写入已忽略的 `.run-logs/`。

```bash
node scripts/start-test.mjs                 # 前后端与插件加载全量自检（默认 8080/5173）
node scripts/start-test.mjs --skip-frontend # 只启动并检查后端与插件
node scripts/start-test.mjs --disabled-plugins demo --skip-frontend # 验证运行期禁用插件
node scripts/start-test.mjs --keep-running  # 检查通过后保留服务，之后用 --stop 停止
node scripts/start-test.mjs --attach --backend-url http://127.0.0.1:8080 --frontend-url http://127.0.0.1:5173
node scripts/start-test.mjs --stop
node scripts/start-test.mjs --help
```

Windows PowerShell 包装器：`powershell -ExecutionPolicy Bypass -File scripts/start-test.ps1`（参数同 Node 脚本）。Windows 上 MSVC 构建环境不完整且已安装 GNU 工具链时脚本会自动回退；也可用 `--toolchain` 或 `RUSTUP_TOOLCHAIN` 显式指定。

## 从哪里开始读

| 需求 | 文档 |
|---|---|
| 系统文档 | [文档目录](docs/文档目录.md) · 平台超级管理员在「系统管理 → 系统文档」阅读，输入 `/` 检索 |
| 表结构、字段、约束、接口及请求响应 | [数据库表文档](docs/数据库表文档.md) / [接口文档](docs/接口文档.md)（自动生成） |
| 全局边界、NFR、决策 | [架构总览](docs/企业级管理后台-架构设计.md) |
| 找代码、确认已实现/未实现 | [后端代码地图](docs/10-后端代码地图.md) |
| 修改后端 / 前端 / 数据 | [01 后端](docs/01-后端架构.md) / [02 前端](docs/02-前端架构.md) / [03 数据](docs/03-数据架构.md) |
| 开发插件 | [04 插件](docs/04-插件体系.md)及目标插件 CONTEXT.md |
| 部署、完整环境变量、故障处理 | [05 安全运维](docs/05-安全合规与运维.md) |
| 日常贡献、注释要求 | [07 开发流程](docs/07-AI原生开发与持续迭代.md) / [09 注释规范](docs/09-注释与文档规范.md) / [AGENTS.md](AGENTS.md) |
| 多产品 / 桌面与移动 | [06 平台演进](docs/06-平台化演进（中台+多产品）.md) / [08 多端](docs/08-多端架构（Web+Tauri+Flutter）.md) |
| 模块分析与改动记录 / 已执行验证 | [模块分析与优化方案（2026-12-04，含实施进展）](docs/功能模块分析与优化方案-2026-12-04.md) / [基础报告（2026-11-10）](docs/基础功能分析与加固-2026-11-10.md) / [验收记录](docs/ci-local-rehearsal.md) |
| Rust 入门 / 旧版详细资料 | [代码导览](RUST-新手导览.md) / [历史归档](_archive/docs/2026-11-10-before-simplify/INDEX.md) |

## 代码组织

| 目录 | 职责 |
|---|---|
| `crates/kernel/` | 内核及 `migrations/`、`tests/` |
| `crates/xtask/` | 开发与验收命令 |
| `apps/server/` | 装配入口、全链路集成测试 |
| `plugins/*` | 各业务域实现和独立迁移 |
| `frontend/src/` | 页面、features、请求客户端、共享查询缓存与前端插件 |
| `config/`、`contracts/`、`ops/` | 配置、生成契约、运维脚本 |

## 开发与验收

```bash
cargo xtask docs         # 同步 OpenAPI、两份参考文档和文档目录；开发时可用 --watch
cargo xtask verify       # 包含契约和文档只读检查，需本机 PostgreSQL 服务端工具
cargo xtask check-perms  # 单独检查跨端权限及错误码
cargo xtask docs --check # 单独检查契约和文档漂移

# frontend/ 内
npm run gen:api          # OpenAPI → TS，禁止手改生成物
npm test
npm run build           # 类型检查 + Vite 构建
```

`verify` 不包含前端构建、契约重新生成和 ignored 真库测试。真库/RLS 角色验证的完整命令只维护在[开发流程](docs/07-AI原生开发与持续迭代.md)，执行结果只维护在[验收记录](docs/ci-local-rehearsal.md)。

## 使用边界

- 会话撤销只清本实例缓存，其他实例最长有 30 秒窗口；登录限流也按实例计数。
- 文件和导出结果采用流式下载，支持区间读取。物理删除失败由回收队列重试，耗尽后需运维处理，用户同步导入最多 500 行。
- 平台导出采用持久租约，周期任务记录最近水位；非通用任务调度器。升级与回退按[安全合规与运维](docs/05-安全合规与运维.md)执行。
- 构建、静态门禁和 Router 测试不代表浏览器、生产角色隔离、容量或部署验收完成。
- 生产数据库禁止使用超级用户或 BYPASSRLS 角色；已有数据卷按 `ops/init-app-role.sql` 核对角色和授权，不以删除数据卷代替升级。
