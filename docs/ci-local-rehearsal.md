# 验收记录

只记录执行时间、范围、结果与未测项；命令统一见[07开发流程](07-AI原生开发与持续迭代.md)，基础改动见[完善记录](基础功能分析与加固-2026-11-10.md)。历史全绿不继承为当前状态。

## 2026-12-29 小智实时通知

- 消息通道设计和启用方法见[小智接入说明](小智ESP32接入与定制开发.md)。新增 Rust 用例覆盖配置校验与脱敏、MQTT 客户端离线和入队、QoS、主题隔离、忽略本机回声以及 WebSocket 来源限制。MSVC 主机校验本机主题、非保留消息、载荷长度及内容。未连接 EMQX 或实体板卡，未测真实 MQTT TLS、跨实例分发和时延。
- Web 构建、88 项单测和 47 项 Chrome 模拟回归通过，包括 WebSocket 变更通知刷新和关闭时的轮询提示。Flutter 锁定依赖已核对摘要，Windows 目标资源包构建通过，定向静态分析有 6 条提示。Flutter 测试进程连接本机回环地址超时，Android 缺 SDK，未完成组件用例与 APK 验收。

## 2026-12-29 小智控制台

- IoT 插件 3 项单测和定向 Clippy 通过。临时 PostgreSQL 18 单用户实例执行 `node scripts/check-iot-control.mjs`，合成记录验证离线拒绝、语音审批、单次领取、超时和晚回执、升级版本及取消。切换至 NOSUPERUSER、NOBYPASSRLS 表所有者及普通角色，验证新表 RLS 生效、本人租户可见、其他租户查不到且更新不到。独立 HTTP 用例在连接本机测试库时超时（10060），未进入业务断言。
- Web lint、88 项单测、生产构建及 Chrome 46 项模拟回归通过。MSVC 主机覆盖请求组装和灯光、继电器、传感器、资源键分派。Flutter 定向静态分析有 4 条组件弃用提示，因缺少锁定依赖且下载站无法解析，未跑通组件测试和移动端构建。
- 未连接实机，未编译目标固件、刷写或实测对话、外设、签名升级及断电回滚。板级前提见[固件说明](../firmware/xiaozhi/README.md)。

## 2026-12-29 小智接入

[接入说明](小智ESP32接入与定制开发.md)。前端 lint、生产构建、88 项单测和 Chrome 44 项模拟回归通过，入口 gzip 413.3 KiB。串口测试覆盖日志分片、异常值、仅预览、登记、重试、拔线和释放锁。MSVC C11 主机测试通过，覆盖请求组装、路径与头部限制、UUID 和重试状态。未识别到目标串口，未取得设备原固件或对应 ESP-IDF 工具链。未编译目标固件、未刷写、未验证真机语音并发及服务端入库。

## 2026-12-29 平台专项

本轮范围见[优化清单](平台优化与验收清单-2026-12-29.md)。Windows，Rust 1.89 MSVC，Node 24，PostgreSQL 18 临时单用户实例。仅使用合成记录。

| 检查 | 结果与边界 |
|---|---|
| 后端 | `cargo xtask verify` 八步通过，Rust 144 项通过，0 失败，79 项标记忽略。包括格式、严格 Clippy、架构、权限、文档漂移及离线依赖门禁。两个存储实例在同一临时目录使用相同密钥，写入、读取、删除可互见。未覆盖多机挂载 |
| 数据与 SQL | 账单版本、两单独立金额、催收过滤、缺月补齐与过期执行者回写测试通过。1000 租户、24000 张账单、44000 笔流水、31000 条快照，分页 2.312 ms、对账 64.442 ms、估算 36.761 ms。单次本机热缓存计划，不代表吞吐或 P95。另用 5001 条客户数据重放导出查询，核对 5000 行边界、组合筛选和本人数据范围 |
| 契约与前端 | 参考文档生成器 6 项、Web 单测 85 项通过。生产构建和入口体积检查通过，静态 JS gzip 从约 467 KiB 降至 412.5 KiB，预算 440 KiB。Chrome 五组 42 项通过，使用本地拦截接口，不能证明真实后端可用 |
| 并发与隔离 | 独立临时库已启动，SQLx 3 个账单并发用例均在建测试库前连接超时，Windows 10060。独立复测本机环回连接仍超时，临时服务已关闭。新增账务双角色校验进入 CI，尚未验证。单用户实例无法替代双角色测试 |
| 移动端 | Dart 独立重试断言通过。Flutter 缺少本地依赖且联网下载未完成，完整测试、APK 与设备弱网测试未验证 |
| 发布 | 未接业务库，未进行生产迁移、跨节点故障恢复、外部投递或备份恢复演练 |

## 2026-12-04 功能优化验收

| 范围 | 本轮结果 |
|---|---|
| 后端与门禁 | `cargo xtask verify` 六项通过，新增下载 Range 与 HEAD 回归，迁移检查覆盖 43 张带策略的表 |
| PostgreSQL | 8 项内核事务回归通过。CRM 客户导入部分成功、来源/行业过滤和计数通过。Workflow 并发决议、审批历史、菜单幂等以及目标租户清理通过，均使用独立测试库 |
| RLS 角色 | 本机账号缺少建角色权限。Workflow 历史表的表所有者与普通角色用例已接入 CI 的独立 PostgreSQL 测试集群，CI 执行结果待验收 |
| 契约与 Web | OpenAPI 与 TypeScript 类型已生成。`npm test` 42 项通过，`npm run build` 通过 |
| 桌面 | `cargo check --locked --manifest-path apps/desktop/src-tauri/Cargo.toml` 在 Windows GNU 工具链下通过 |

移动端 Flutter 构建和真机操作、Web 浏览器交互、Tauri 安装包、生产备份恢复和多副本压测待验收。

## 0. 2026-11-27～12-04 文档审计与门禁复验

2026-11-27 先把长期未提交的一批改动（列表关键字过滤、字典种子、通知草稿态、前端布局拆分、CRM 来源/行业）验证后入库；11-30、12-02、12-04 在其上做文档与插件 CONTEXT 审计，只改文档，每轮复验门禁。

| 检查 | 本次结果/边界 |
|---|---|
| cargo xtask verify（11-27、11-30、12-02、12-04 各跑一次） | 四次均六步全过：fmt、clippy(`--all-targets -D warnings`)、workspace 29 个测试目标共 65 通过 0 失败、架构规则、RLS 42 张表全 FORCE、权限 64 个与 9 个错误码一致 |
| ignored 测试 | 36 项未执行（需独立真库与建库权限），本页不视为通过 |
| 契约 | 11-27 执行 `cargo xtask openapi`，连跑两次 hash 一致；该批次契约净增 223 行、无删除 |
| 前端 | 11-27 与 11-30 各跑一次 npm test（42/42）；11-27 执行 npm run build（vue-tsc + Vite）通过。12-02 与 12-04 未改前端源码故未重跑。均无浏览器实点结论 |
| 文档 | 37 份 Markdown 的本地链接与锚点全部可解析；`docs/10` 模块索引覆盖 crates/kernel/src 全部 113 个 `.rs`，`docs/02` 覆盖 frontend/src 全部顶层条目 |
| 文档一致性（12-02 第二轮） | 28 份维护中文档的 94 处内联路径全部可解析（12 处「找不到」经逐条核对为表头已声明的 `frontend/src/` 基准，或「尚不存在」的事实陈述，非笔误）；文档提到的 22 处 `/api/...` 与 `contracts/openapi.json`（135 条路径）对照，除挂载前缀、`EXPOSE_API_DOCS` 控管的 `/docs` 与 `/api/openapi.json`、以及刻意未入契约的 `/api/demo/ping` 外无真实不符 |
| 插件契约核对（12-04） | docs/04 按 `plugin.rs`/`app.rs` 逐条复核：修正启动装配顺序（内核迁移先于插件校验且不回滚、权限/菜单同步在插件循环内、补种子与陈旧导出恢复阶段），并区分「强制校验」与「仅约定」（id 由 `validate` 校验；schema 与路由前缀由 id 自动推导；权限前缀 `{id}:` 无任何运行时或门禁校验） |

审计范围：11-30 覆盖 docs/02、05、07、08、09、10、企业级管理后台-架构设计及本页（docs/06 未发现与代码冲突，未改）；12-02 覆盖 plugins/demo 与 plugins/workflow 的 CONTEXT；12-04 覆盖 docs/04 插件体系。核对依据包括 `crates/xtask/src/main.rs` 的子命令表、`crates/kernel/src/config/env.rs` 的 28 个键、`crates/kernel/src/plugin.rs` 与 `app.rs`、`scripts/check-perms*.mjs`、`.github/workflows/ci.yml`、`apps/mobile/README.md` 与三个插件的迁移和路由注册。

环境阻塞（如实记录，非代码缺陷）：Windows 需把 MinGW 加入 PATH，否则 clippy 阶段 cc-rs 找不到 gcc；此前遗留的 dev server 进程会锁住 `target\debug\server.exe`，导致测试链接失败；期间 `target/debug` 曾被外部清空，最终门禁为全量重建后执行。
`scripts/gen-perm-codes.mjs --check` 原先在 `core.autocrlf=true` 下必然误报「权限常量不是最新」（脚本写 LF、检出为 CRLF），已在比较前归一化行尾修复，CRLF/LF 两种工作区状态实测均通过。

本次未重跑真库、`rls_enforced` 真实角色隔离、浏览器/E2E 与部署验证；构建与静态门禁不代替上述验收。

## 1. 2026-11-10 AGENTS源码对照

对照workspace、xtask/生成器、后端身份/事务及前端请求/缓存重写AGENTS，保留此前版本于_archive/agents；同步07中的实际行数门禁说明，未修改实现代码或插件。
AGENTS的9个本地链接/锚点、18个实现入口、7个xtask命令及3个npm脚本已核对。
本次 `cargo xtask verify` 六步全部通过：44项内核单测、3项HTTP契约；架构/300行门禁、42张表RLS静态及权限/错误码一致性均通过。
ignored真库、前端构建、浏览器/部署未在本次重跑。以下失败属于各次历史快照，不覆盖本次结果。

## 2. 2026-11-10 文档精简

范围：README、Rust导览及docs主文档。旧版15份已归档并有SHA-256清单，ADR、AGENTS、规格及插件CONTEXT保留。
本次只改文档与归档，不修改实现、插件、迁移、配置或生成契约。

| 检查 | 本次结果 |
|---|---|
| 文档结构 | 15份主文档精简；部署变量集中05，命令集中07，结果集中本页 |
| 链接/锚点/编码/代码块 | 32份现行及引用文档、83个本地链接检查通过 |
| 配置覆盖 | Config解析的28个环境变量在05中均有记录 |
| 原文归档 | 15份SHA-256核对一致，清单和恢复说明见归档INDEX |
| cargo xtask verify | fmt阶段失败：system_depts.rs、system_roles.rs、system_users_create.rs存在格式差异 |

格式检查失败后未执行后续Clippy/测试/门禁；本次未重跑真库、浏览器、前端构建和部署验证，也未改动上述代码来消除差异。

## 3. 2026-11-10 上次文档同步

| 检查 | 当时结果 |
|---|---|
| Markdown | 8份、23个本地链接/编码/代码块通过 |
| cargo xtask verify | fmt阶段失败：kernel/src/ssrf.rs和plugins/crm/src/perm.rs格式差异 |
| 后续阶段 | 因首步退出未执行；未重跑真库、前端构建、生产验证 |

保留当时状态，不暗示当前仍有相同故障，也不以更早通过覆盖失败。

## 4. 2026-11-10 基础代码完善

环境：Windows GNU Rust、本机PostgreSQL；sqlx测试自动创建独立库，不复用业务账号。以下是该轮真实执行结果：

| 检查 | 结果/边界 |
|---|---|
| verify | 六步通过；43项内核单测、3项HTTP契约；ignored真库需另跑 |
| session_atomicity | 3项通过：8路并发、失败回滚、多端/租户边界 |
| file_atomicity | 3项通过：提交失败保留内容、正常删除、权限拒绝 |
| user_import_atomicity | 2项通过：异常行隔离、dryRun不新增用户 |
| OpenAPI/TS | 正式生成通过；退出契约204/503 |
| 前端 | 23项Node测试、vue-tsc/Vite构建通过，无浏览器实点结论 |
| 静态门禁 | 68权限/9错误码一致，42张有策略表均FORCE；不等于实际库已迁移/角色隔离通过 |

历史错误码demo.item.not_found保留为兼容性提示，不是失败。数字为该次快照，包含当时并行变更，不表示均由本轮新增。

## 5. 更早CI演练与未验证项

原记录环境为Windows 10、PostgreSQL 18、Node 22；曾运行smoke、RBAC/范围、会话、安全基线、导出维护等，具体日志与排查保存在[原记录](../_archive/docs/2026-11-10-before-simplify/docs/ci-local-rehearsal.md)。本次未将它们全部重跑。
Webhook delivery曾因本机回环连接超时未通过；历史exe/便携包不代表当前安装包生成成功。
Docker/compose交付、Flutter/设备、Tauri安装包、Linux SIGTERM/滚动发布、真实网关容量、生产RLS角色和灾备恢复均须按版本独立验收。

## 6. 2026-12-16 商业级优化方案落地演练（部分：无真库/容器/Flutter）

环境：Windows GNU Rust、无 PostgreSQL、无 Docker、无 Flutter SDK、无 `cargo-deny`。以下为该轮真实执行结果：

| 检查 | 结果/边界 |
|---|---|
| cargo xtask verify 1~7 | 格式/Clippy/单测/架构规则/RLS 静态（55 表全 FORCE）/权限与错误码/OpenAPI 漂移 全部通过 |
| cargo xtask verify 第 8 步 | **未通过**：本机缺 `cargo-deny` 命令（环境缺失，未安装，不宣称依赖门禁通过） |
| 新增架构门禁 | R4 unsafe 零容忍、R5 生产代码禁 unwrap/expect、R6 超长函数告警 已生效 |
| 前端 | `npm run lint`（oxlint）0 错误 2 警告；`npm test` 59 项通过；`npm run build` 通过；`npm run gen:api` 已同步 |
| 文档 | `node scripts/check-doc-links.mjs` 40 个文件通过 |
| 生成器 | `cargo xtask gen` 探针实体双文件（283 + 64 行）生成并编译通过，探针产物已清理 |
| 未执行 | 任何 `--ignored` 真库测试（P0-1~P0-6、P1-1~P1-5、P2-3/P2-4 真库验收）；Docker/compose 启动与 `/readyz` 探活；Flutter 构建与 `pubspec.lock` 生成；真实 IdP/网关联调；k6 压测与 PITR 恢复演练 |

结论边界：静态门禁与单测通过不等于真库角色隔离、容器可启动、移动端可用或容量验收通过；上述未执行项须在具备 PostgreSQL/Docker/Flutter 的环境按方案 §5 命令清单补跑。

### 2026-12-16 复审修正复验

- `cargo xtask verify` 1–7 步复跑通过（格式/Clippy/单测 108 项内核单测/架构/RLS 静态 55 表/权限与错误码/OpenAPI 无漂移）；第 8 步仍因本机无 `cargo-deny` 未执行。
- 新增 `tenant_export_stream` 空租户流 JSON 合法性单测通过；新增迁移 `0086_worker_wakeup_recompute.sql` 仅经静态 RLS/迁移一致性检查，**未在真库执行**。
- 上述 6 项修复均为未提交工作区改动；真库回归（Outbox 延后重试、导出流全量数据、CRM 公海列表、应用凭据越权用例）仍待具备 PostgreSQL 的环境补跑。
