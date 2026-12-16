# demo 插件 · 领域上下文

> 本文件是给「人 + AI」看的业务内存。写代码前先读它，不要靠猜。
> 结构固定：术语 → 表 → 权限点 → 接口 → 事件 → 状态机 → 禁止事项。

---

## 1. 领域术语

| 术语 | 含义 |
|---|---|
| 示例项（Demo Item） | 仅用于验证插件契约的占位实体。注意 demo 默认参与编译（server 的 default features 含 `plugin-demo`），生产部署要用 `DISABLED_PLUGINS=demo` 或 `--no-default-features` 排除，否则 `/api/demo/*` 与示例表照常存在 |
| 软删 | 设置 `deleted_at`，查询默认过滤。**没有归档/物理清理任务**；目前唯一能物理删除示例数据的是租户级清理（`crates/kernel/src/tenant_purge.rs`，其 schema 白名单含 `demo`），或人工执行 SQL |

## 2. 数据表

| 表 | 说明 | 关键约束 |
|---|---|---|
| `demo.demo_item` | 示例实体 | `id` 主键（应用侧 `Uuid::now_v7()`）；`name` 1~64 字符（应用层校验，DB 为 `varchar(64) NOT NULL`）；`tenant_id NOT NULL`；ENABLE + **FORCE** RLS，策略 `tenant_isolation` 与 CRM 一致 |

已知差距（照抄模板时先补）：`demo_item` **没有 `version` 列**，也没有 `updated_at`——它是只增改软删的示例数据，没做并发覆盖检测。AGENTS.md §4 的业务表必备列里 `version` 仍要求补齐，新建真实业务表不要抄这个短板。

## 3. 权限点

| 权限点 | 说明 | 校验处 |
|---|---|---|
| `demo:item:list` | 列表查询 | `lib.rs` list_items / get_item |
| `demo:item:add` | 新增 | `lib.rs` create_item |
| `demo:item:delete` | 软删 | `lib.rs` delete_item |

权限点由 `DemoPlugin::permissions()` 声明，启动时由内核幂等 upsert 到 `sys_permission`。
**每个 handler 都显式校验**：`user.has_permission("demo:item:xxx")` 不通过直接返回 `403`，没有豁免路径。详情接口复用 `demo:item:list`，没有单独的 `:get`。早期文档曾写「M0 尚未接入 RBAC」，已不成立。

## 4. 接口

| 方法 | 路径 | 说明 | 权限点 |
|---|---|---|---|
| GET | `/api/demo/ping` | 连通性探测，**需要登录**；不在 OpenAPI 契约里（没有 utoipa 注解，不会出现在生成的类型/SDK 中） | 仅登录态，无功能权限 |
| GET | `/api/demo/items?page=1&size=20` | 分页列表 | `demo:item:list` |
| POST | `/api/demo/items` | 创建（`name` 1~64、`note` ≤500） | `demo:item:add` |
| GET | `/api/demo/items/{id}` | 详情，不存在返回 404 | `demo:item:list` |
| DELETE | `/api/demo/items/{id}` | 软删，影响 0 行返回 404 | `demo:item:delete` |

`ping` 刻意要求 `CurrentUser`：插件里没有「公开接口」先例，匿名可打的端点会成为探测放大面或信息收集入口。

## 5. 事件

| 方向 | 事件 | 说明 | 代码状态 |
|---|---|---|---|
| 发布 | `demo.item.created` | 计划中 | **未实现**：demo 插件未调用 `kernel::outbox::record`（事件总线本身已在内核落地） |
| 订阅 | 无 | — | — |

## 6. 状态机

```
（创建） → active → deleted（软删，不可逆）
```

## 7. 禁止事项

- 不得查询其他插件的 schema
- 不得在 handler 里直接写 SQL（应放 `repo/`）
- 不得把 `DemoItem` 直接用作创建请求体（防 mass assignment）
- 不得在日志里打印 `note` 全文（可能含用户敏感信息）
