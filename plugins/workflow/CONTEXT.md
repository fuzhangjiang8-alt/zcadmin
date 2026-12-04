# Workflow 插件 · 领域上下文（可插拔企业审批流）

> 给「人 + AI」看的业务内存。改代码前先读这里，不要靠猜。
>
> **可插拔说明**：本插件面向需要内部流程管控的企业（合同特批、折扣审批、用印/退款申请等）。
> 若某内部系统无需审批模块，可通过编译期 Cargo feature（`--no-default-features`）或运行期配置
> `DISABLED_PLUGINS=workflow`（或 `config/default.toml` 中 `[plugins] disabled = ["workflow"]`）一键拔除。

---

## 1. 领域术语

| 术语 | 含义 |
|---|---|
| 审批单（WorkflowRequest） | 一次业务审批申请，租户内 `code` 唯一；对应 `workflow.workflow_request` |
| 业务类型（biz_type） | 审批单关联的业务分类，如 `contract`（合同审批）、`discount`（折扣特批）、`refund`（退款审批）、`general`（通用申请） |
| 发起人（created_by） | 提交审批单的用户，数据权限 `self` 的依据 |
| 归属部门（dept_id） | 发起时的归属组织，数据权限 `dept` / `dept_and_child` / `custom` 的依据 |
| 状态机（status） | `pending`（待审批）→ `approved`（已通过） / `rejected`（已驳回） / `cancelled`（已撤回） |

## 2. 数据表

| 表 | 说明 | 关键约束 |
|---|---|---|
| `workflow.workflow_request` | 审批单主表 | 含 `tenant_id, created_at, created_by, deleted_at, version`；`status` 有 CHECK；`(tenant_id, code)` 部分唯一；启用并 `FORCE ROW LEVEL SECURITY` |

租户清理范围：`workflow` schema 已纳入租户清理和 RLS 运维脚本。应用先按租户和表显示清理预览，再按确认的租户 ID 执行。

**历史差距**：此前白名单漏掉 `workflow`，涉及以下维护点：

- `crates/kernel/src/tenant_purge.rs`（`tenant_tables` 与 `fk_edges` 两处）
- `ops/force_rls.sql`、`ops/disable_rls.sql`

自迁移 `0002_request_decision_history.sql` 起，决议历史表和审批单状态同事务写入。历史记录保留来源状态、目标状态、审批单版本、意见、操作者与时间。旧终态审批单沿用主表中的决议字段。

## 3. 权限点

| 权限点 | 说明 |
|---|---|
| `workflow:request:list` | 审批单列表查询 |
| `workflow:request:get` | 审批单详情查看 |
| `workflow:request:add` | 发起审批申请 |
| `workflow:request:approve` | 审批处理（通过 / 驳回 / 撤回） |

> 权限点由 `WorkflowPlugin::permissions()` 自声明，启动时由内核幂等 upsert 到 `sys_permission`。

## 4. 接口

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/workflow/requests` | 分页列表（支持 `status` / `bizType` / `keyword` 过滤，带数据范围），权限 `workflow:request:list` |
| GET | `/api/workflow/requests/stats` | 按状态汇总（total / pending / approved / rejected / cancelled），供审批中心看板卡片，权限 `workflow:request:list` |
| GET | `/api/workflow/requests/{id}` | 审批单详情（越权或不存在均返回 404），权限 `workflow:request:get` |
| POST | `/api/workflow/requests` | 发起审批单（初始状态为 `pending`），权限 `workflow:request:add` |
| POST | `/api/workflow/requests/{id}/decide` | 审批决议流转（`approve` / `reject` / `cancel`），权限 `workflow:request:approve`；乐观锁递增版本并写审计日志 |

## 5. 状态机规则

```text
pending（待审批）
  ├─ approve ──▶ approved（已通过，终态）
  ├─ reject  ──▶ rejected（已驳回，终态）
  └─ cancel  ──▶ cancelled（已撤回，终态）
```

- 只有 `pending` 状态的审批单允许执行决议流转；已处于终态的审批单再次决议返回 `422 Validation`。客户端传入 `expectedVersion` 时，版本过期返回 `409 Conflict`。不可见或不存在的审批单返回 `404`。
- 每次决议更新均校验 `status = 'pending'` 并递增 `version = version + 1`，写入审计日志 `workflow.request.decide`。
