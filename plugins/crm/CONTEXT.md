# CRM 插件 · 领域上下文

> 给「人 + AI」看的业务内存。改代码前先读这里，不要靠猜。
>
> 行号约定：`src/*.rs` = `plugins/crm/src/`，`migrations/*.sql` = `plugins/crm/migrations/`，其余为仓库根相对路径。

---

## 1. 领域术语

| 术语 | 含义 | 依据 |
|---|---|---|
| 客户（Customer） | 签约主体，租户内 `code` 唯一；对应 `crm.customer` | migrations/0001_init.sql:33 |
| 负责人（owner） | 记录的销售负责人 `owner_id`，数据权限 `self` 的依据 | migrations/0001_init.sql:36 |
| 归属部门（dept） | 记录归属组织 `dept_id`，数据权限 `dept` / `dept_and_child` 的依据 | migrations/0001_init.sql:37 |
| 生命周期 | 客户状态 `potential` → `following` → `signed` / `lost`，受 CHECK 约束 | migrations/0001_init.sql:29-30、src/model.rs:107-108 |
| 客户等级 | 字典 `customer_level`（normal / important / strategic），仅展示与筛选 | crates/kernel/src/system_dict_seed.rs:29-38 |
| 客户来源 | 字典 `customer_source`（website / phone / referral / expo / partner）：客户进入渠道，用于来源分析；落库列 `customer.source`（可空） | crates/kernel/src/system_dict_seed.rs:39-50、migrations/0019_customer_source_industry.sql:15 |
| 所属行业 | 字典 `industry`（manufacturing / it / finance / education / healthcare / retail / other）：客户行业分类；落库列 `customer.industry`（可空） | crates/kernel/src/system_dict_seed.rs:51-64、migrations/0019_customer_source_industry.sql:16 |
| 联系人（Contact） | 客户下的联系人；`is_primary` 标主联系人，列表按其倒序优先 | migrations/0002_create_contact.sql:25、src/api_relations.rs:34 |
| 商机（Opportunity） | 客户下的销售机会：`stage` 阶段、`amount_cents` 金额（分） | migrations/0005_create_opportunity.sql:25、src/opportunity_types.rs:24-26 |
| 商机阶段历史 | 商机 `stage` 变更流水，触发器只增不改，用于停留时长与阶段转化率 | migrations/0016_opportunity_stage_history.sql:1-5,30-50 |
| 合同（Contract） | 客户合同：`contract_no` 编号、`status` 状态、`paid_cents` 已回款（触发器预聚合） | migrations/0006_create_contract.sql:26、migrations/0011_contract_paid_cents.sql:5-13 |
| 合同来源商机 | 合同可选关联转化它的商机；一个商机可转化多份合同（分期/续签） | migrations/0015_contract_opportunity.sql:2-10 |
| 回款（Payment） | 合同下的收款记录；`method` 取值来自字典 `payment_method` | migrations/0007_create_payment.sql:25、crates/kernel/src/system_dict_seed.rs:65-77 |
| 回款日汇总 | `payment_daily` 按 `(tenant_id, day)` 预聚合，供看板月度趋势 | migrations/0014_payment_daily.sql:1-11 |
| 金额单位 | 所有金额字段都是「分」（`*_cents`），只在展示层换算成元 | src/api_metrics.rs:5、src/export.rs:55 |
| 跟进记录（Activity） | 客户电话、拜访、邮件、会议、备注等跟进流水；可带下一次联系时间 | migrations/0022_activity.sql、src/activity_types.rs |

## 2. 数据表

`crm` schema 下共 8 张业务表，**全部启用行级安全（RLS）**。业务主表都带 `tenant_id / version / deleted_at` 与审计四件套；`payment_daily`、`opportunity_stage_history` 与 `activity` 的字段模型按各自流水语义定义。表内 `NNNN:行号` 指 `migrations/NNNN_*.sql`。

| 表 | 说明 | 关键约束 | RLS |
|---|---|---|---|
| `crm.customer` | 客户主数据 | `(tenant_id, code)` 部分唯一（未删除行，0001:48-50）；CHECK `ck_customer_status` 限定 4 个状态（0001:29-30）；列表索引 `(tenant_id, created_at DESC, id)`、负责人索引 `(tenant_id, owner_id)`（0001:40-46）；`is_public` 标记公海池；无外键 | ENABLE（0003:8-12）+ **FORCE**（0004:7） |
| `crm.contact` | 联系人 | 仅主键；`customer_id` 无外键（改用 `ensure_customer_visible` 校验可见性）；无唯一键、无 CHECK | ENABLE（0003:14-18）+ **FORCE**（0004:8） |
| `crm.opportunity` | 商机 | 仅主键；`stage` 有 `ck_opportunity_stage` CHECK（0021），无默认值；无业务唯一键；无外键 | ENABLE + **FORCE**（0005:32-39） |
| `crm.contract` | 合同 | 未删除行的 `(tenant_id, contract_no)` 部分唯一（0021）；`status` 有 `ck_contract_status` CHECK（0021）；`paid_cents bigint NOT NULL DEFAULT 0` 由触发器维护（0011:12-13）；`opportunity_id` → `opportunity(id) ON DELETE SET NULL`（0015:9-10） | ENABLE + **FORCE**（0006:32-37） |
| `crm.payment` | 回款 | 未删除行的 `(tenant_id, payment_no)` 部分唯一（0021）；`amount_cents` 有正数 CHECK（0021）；无外键 | ENABLE + **FORCE**（0007:31-36） |
| `crm.payment_daily` | 回款按日汇总（触发器增量维护） | PK `(tenant_id, day)`；`tenant_id` → `sys.sys_tenant ON DELETE CASCADE`（0014:14-18）；**不含 owner/dept**（0014:10） | ENABLE（0014:31-35）+ **FORCE**（0018:7） |
| `crm.opportunity_stage_history` | 商机阶段变更历史（只增） | PK `id`；`tenant_id` → `sys.sys_tenant CASCADE`、`opportunity_id` → `opportunity CASCADE`（0016:9-16） | ENABLE + **FORCE**（0016:52-57） |
| `crm.activity` | 客户跟进时间线与下一次联系 | `activity_type` 限定 phone / visit / email / meeting / note / system；`next_action_at` 与状态一致；租户内幂等键部分唯一；按客户时间线和待提醒索引 | ENABLE + **FORCE**（0022） |

客户本次新增的 `source` / `industry`（迁移 0019）：

- 两列均 `varchar(64)`、**可为空**、**不加 CHECK**：取值来自字典，运营增删字典项不应被约束卡住（0019:8-9,12-13）。
- `source` 有 `idx_customer_source`，`industry` 有 `idx_customer_industry`，均按租户和未删除行建立部分索引（0019:19-21、0021）。
- 两列不做后端逻辑分支（0019:8），仅展示与后续筛选；迁移头部注释里的编号仍写 `0008_…`，与文件名 0019 不一致（仅注释笔误）。

> 其余索引：0008 为 contact/opportunity/contract 的 `customer_id`、payment 的 `contract_id` 建 `(tenant_id, fk)` 部分索引；0013 重建 `idx_payment_contract (tenant_id, contract_id, paid_at DESC NULLS LAST, created_at DESC) INCLUDE (amount_cents)`；0010 新增 `idx_payment_tenant_amount (tenant_id) INCLUDE (amount_cents)`；0021 增加合同号、回款号唯一索引和行业索引。

## 3. 权限点

共 **27** 个，全部由 `CrmPlugin::permissions()` 声明（src/lib.rs → src/perm.rs），启动时由内核 upsert 到 `sys_permission`。常量由 `scripts/gen-perm-codes.mjs` 生成，勿手改（src/perm.rs）。

| 域 | 权限点 | 说明 | 校验处 |
|---|---|---|---|
| 客户（7） | `crm:customer:list` | 客户查询 | src/api_customers.rs:33 |
| | `crm:customer:get` | 客户详情 | src/api_customers.rs:116 |
| | `crm:customer:add` | 客户新增 | src/api_customer_write.rs:29 |
| | `crm:customer:edit` | 客户编辑 | src/api_customer_write.rs:105 |
| | `crm:customer:delete` | 客户删除（软删） | src/api_customer_write.rs:184 |
| | `crm:customer:export` | 客户导出 | src/excel.rs:63 |
| | `crm:customer:import` | 客户导入 | src/excel_import.rs:50 |
| 联系人（4） | `crm:contact:list` | 联系人查询 | src/contact_read.rs:29 |
| | `crm:contact:add` | 联系人新增 | src/contact.rs:39 |
| | `crm:contact:edit` | 联系人编辑 | src/contact.rs:92 |
| | `crm:contact:delete` | 联系人删除 | src/contact.rs:179 |
| 商机（4） | `crm:opportunity:list` | 商机查询 | src/opportunity_read.rs:29 |
| | `crm:opportunity:add` | 商机新增 | src/opportunity.rs:45 |
| | `crm:opportunity:edit` | 商机编辑 | src/opportunity.rs:97 |
| | `crm:opportunity:delete` | 商机删除 | src/opportunity.rs:184 |
| 合同（4） | `crm:contract:list` | 合同查询 | src/contract_read.rs:29 |
| | `crm:contract:add` | 合同新增 | src/contract.rs:42 |
| | `crm:contract:edit` | 合同编辑 | src/contract.rs:96 |
| | `crm:contract:delete` | 合同删除 | src/contract.rs:187 |
| 回款（4） | `crm:payment:list` | 回款查询 | src/payment_read.rs:29 |
| | `crm:payment:add` | 回款新增 | src/payment.rs:42 |
| | `crm:payment:edit` | 回款编辑 | src/payment.rs:94 |
| | `crm:payment:delete` | 回款删除 | src/payment.rs:181 |
| 跟进（4） | `crm:activity:list` | 客户跟进时间线查询 | src/activity_read.rs |
| | `crm:activity:add` | 新增跟进记录 | src/activity.rs |
| | `crm:activity:edit` | 完成下一次联系 | src/activity.rs |
| | `crm:activity:delete` | 删除跟进记录（软删） | src/activity.rs |

- 联系人/商机/合同/回款**没有单独的 `:get`**：详情接口复用各自的 `:list`（src/contact_read.rs:138、src/opportunity_read.rs:138、src/contract_read.rs:138、src/payment_read.rs:146）。
- 统计与关联接口复用 `:list` 类权限，没有单独的统计权限：看板与 TOP 客户用 `customer:list`（src/api_dashboard.rs:52、src/api_relations.rs:192），客户下子资源与「商机→合同」用对应子资源的 `:list`（src/api_relations.rs:27,59,91,124）。

## 4. 接口

商机列表支持同时传入 `customerId` 和 `keyword`，商机行与总数使用同一租户、数据范围和筛选条件。Web 关联表单使用客户、商机与合同原有列表和详情接口，每页 30 条。选择合同所属客户后，商机查询仅返回该客户下当前用户可见的商机。编辑表单按已有关联 ID 读取名称，详情接口继续使用各自的读取权限。

全部挂在 `/api/crm` 下（src/routes.rs），每个 handler 开头 `perm::require(...)`；列表统一 `page` / `size`（每页上限 200，见 src/api_customers.rs:19-20）。下表「权限点」省略公共前缀 `crm:`。

| 域 | 方法 | 路径（`/api/crm` 下） | 说明 | 权限点 |
|---|---|---|---|---|
| 客户 | GET / POST | `/customers` | 分页列表（`keyword`/`level`/`status` 过滤）／新建 | `customer:list` / `customer:add` |
| 客户 | GET / PATCH / DELETE | `/customers/{id}` | 详情／部分更新／软删 | `customer:get` / `:edit` / `:delete` |
| 客户 | GET | `/customers/{id}/contacts` | 客户下联系人 | `contact:list` |
| 客户 | GET | `/customers/{id}/opportunities` | 客户下商机 | `opportunity:list` |
| 客户 | GET | `/customers/{id}/contracts` | 客户下合同 | `contract:list` |
| 客户 | GET | `/customers/export` | 导出 xlsx（最多 5000 行） | `customer:export` |
| 客户 | POST | `/customers/import` | 导入 xlsx（最多 5000 行，逐行 SAVEPOINT） | `customer:import` |
| 联系人 | GET / POST | `/contacts` | 列表（`keyword` 匹配姓名）／新建 | `contact:list` / `:add` |
| 联系人 | GET / PATCH / DELETE | `/contacts/{id}` | 详情／更新／软删 | `contact:list` / `:edit` / `:delete` |
| 商机 | GET / POST | `/opportunities` | 列表（`keyword` 匹配名称）／新建 | `opportunity:list` / `:add` |
| 商机 | GET / PATCH / DELETE | `/opportunities/{id}` | 详情／更新／软删 | `opportunity:list` / `:edit` / `:delete` |
| 商机 | GET | `/opportunities/stats` | 阶段分布（漏斗：数量+金额） | `opportunity:list` |
| 商机 | GET | `/opportunities/stage-duration` | 各阶段平均停留天数 | `opportunity:list` |
| 商机 | GET | `/opportunities/stage-conversion` | 阶段转化次数与占比 | `opportunity:list` |
| 商机 | GET | `/opportunities/stuck` | 停留超时商机（`days` 默认 14，1~365，LIMIT 50） | `opportunity:list` |
| 商机 | GET | `/opportunities/{id}/stage-history` | 阶段变更历史 | `opportunity:list` |
| 商机 | GET | `/opportunities/{id}/contracts` | 该商机转化出的合同 | `contract:list` |
| 合同 | GET / POST | `/contracts` | 列表（`keyword` 匹配编号/名称）／新建 | `contract:list` / `:add` |
| 合同 | GET / PATCH / DELETE | `/contracts/{id}` | 详情／更新／软删 | `contract:list` / `:edit` / `:delete` |
| 合同 | GET | `/contracts/{id}/payments` | 回款汇总 + 明细分页（默认 50，最大 200） | `payment:list` |
| 回款 | GET / POST | `/payments` | 列表（`keyword` 匹配单号，`paidFrom`/`paidTo` 日期区间，src/payment_types.rs:74-83）／新建 | `payment:list` / `:add` |
| 回款 | GET / PATCH / DELETE | `/payments/{id}` | 详情／更新／软删 | `payment:list` / `:edit` / `:delete` |
| 看板 | GET | `/dashboard/summary` | 合同额/回款额/客户数/商机数 + 近 6 个月趋势 | `customer:list` |
| 看板 | GET | `/dashboard/top-customers` | TOP 客户（`limit` 默认 5，最大 20） | `customer:list` |
| 跟进 | GET | `/customers/{id}/activities` | 客户跟进时间线，最多 100 条 | `activity:list` |
| 跟进 | POST | `/activities` | 新增跟进记录，可设置下一次联系时间；`idempotencyKey` 保证重试不重复 | `activity:add` |
| 跟进 | POST / DELETE | `/activities/{id}/complete` / `/activities/{id}` | 完成下一次联系（重复调用返回当前状态；`expectedVersion` 不符返回 409）／软删跟进记录 | `activity:edit` / `activity:delete` |

路由注册见 src/routes.rs，各子路由见 src/contact.rs:19-23、src/opportunity.rs:22-29、src/contract.rs:22-26、src/payment.rs:22-26。

客户列表支持 `keyword`、`level`、`status`、`source`、`industry`，分页与计数共享过滤条件。Web 提供关键词、来源和行业筛选，来源与行业选项取自租户字典。依据 `src/api_customers.rs`、`src/model.rs` 和 `frontend/src/plugins/crm/CustomersView.vue`。

导出固定写 6 列（编码/名称/等级/状态/电话/邮箱，src/excel.rs:29-36）；导入按表头名匹配、只读 编码/名称/等级/电话/邮箱 5 列，`status` 一律写 `potential`（src/excel_import.rs:188-194,216）。两者都**不含** `source` / `industry`。

另有 4 类业务数据通过内核导出/导入框架注册，不是 `/api/crm` 路由：`crm.contracts` / `crm.payments` / `crm.contacts` / `crm.opportunities`（src/export.rs:133-147,274-288；src/import_contracts.rs:155-161、src/import_payments.rs:164、src/import_contacts.rs:117、src/import_opportunities.rs:160）。

## 5. 数据权限

条件统一由 `kernel::scope::condition` 生成，CRM 经 `api::scope_filter` 复用（src/api.rs:32-34、crates/kernel/src/scope.rs:16-60）。

角色 `data_scope` 取值：`all` / `dept_and_child` / `dept` / `custom` / `self`（crates/kernel/src/system_roles.rs:66-70）。登录时多角色合并：任一 `all` 即 `all`；否则并成标志串（`self` 恒含、`dept_and_child` → `child`），逗号拼接（crates/kernel/src/auth_identity.rs:112-131）；SQL 用 `LIKE '%flag%'` 匹配标志串（crates/kernel/src/scope.rs:34-55）。

```
all            不过滤
self           owner_id = 当前用户
dept           dept_id = 当前用户部门
custom         dept_id ∈ 角色授权部门（sys_role_dept）
child          dept_id ∈ 当前部门子树（递归 CTE；角色值 dept_and_child 合并后成为该标志）
```

注意：合并是**并集**语义，持 `dept` 角色的用户同样能看到自己负责的数据（`self` 恒含）。

越权与不存在统一返回 **404**（不泄漏资源是否存在）：src/api_customers.rs:136-137、src/api.rs:37-63、src/api_customer_write.rs:205-207。

写接口同样带 scope：客户更新 src/api_customer_write.rs:127-133、删除 `:185-192`；商机更新/删除 src/opportunity.rs:112-133,185-210。

关联读接口先校验父对象可见、再查子表：客户下联系人/商机/合同（src/api_relations.rs:28,60,92）、商机合同（src/api_relations.rs:125-143）、阶段历史（src/api_stage.rs:54-67）、合同回款（src/api_metrics.rs:111-127）。

看板回款趋势的例外：`data_scope == "all"` 走 `payment_daily`（该表不含 owner/dept），受限用户回退到 `payment` 明细聚合（src/api_dashboard.rs:135-169、migrations/0014_payment_daily.sql:10）。

## 6. 事件

CRM 已接入内核事务 Outbox（`src/outbox_handlers.rs`，ADR-0009/0013）：

| 方向 | 事件 | 说明 | 代码状态 |
|---|---|---|---|
| 发布 | `crm.customer.created` / `updated` / `deleted` | 客户写接口同事务记录 | 已实现（`api_customer_write.rs` / `api_customer_delete.rs`） |
| 发布 | `crm.customer.transferred` / `released` / `claimed` | 负责人转移、释放公海、认领 | 已实现（`customer_transfer.rs`） |
| 订阅 | `workflow.request.approved` / `rejected` | `bizType=contract` 时把 `draft/approving` 合同推进为 `active` 或回落 `draft` | 已实现（`subscriber = "crm.contract_activation"`） |
| 订阅 | `crm.customer.*` 自消费 | 落审计事件日志（`subscriber = "crm.audit_log"`） | 已实现 |
| 订阅 | `iam.user.disabled` | 负责人离职 → 客户回公海 | 未实现（待确认） |
| 任务 | `crm.activity.reminder` | 到期跟进写入内核通知；使用行级 claim 与通知幂等去重 | 已实现（`src/activity_reminder.rs`） |

## 7. 状态机

客户生命周期（箭头是业务意图，见下方约束）：

```
potential（潜在）
   ↓ 跟进
following（跟进中）
   ├─→ signed（已签约）
   └─→ lost（已流失）
```

规则（按代码核对）：

- 取值受 CHECK 约束 `status IN ('potential','following','signed','lost')`（migrations/0001_init.sql:29-30），更新时再校验一次（src/api_customer_write.rs:107-111、src/model.rs:107-108）。
- 新建固定写 `potential`，请求体没有 `status` 字段（src/api_customer_write.rs:45、src/model.rs:64-83）。
- 状态转移矩阵已落地（`business_values::validate_customer_transition`）：`signed` 仅可流向 `lost`，`lost` 仅可回到 `potential`，非法流转返回 422。`Update*Request` 支持可选 `expectedVersion`（失配 409）。
- 软删客户前校验名下无未删除商机/合同（409）；软删合同前校验名下无未删除回款（409）。
- 状态变更审计：更新接口在修改前后各取一次快照，记录 `crm.customer.update` 的 before/after（src/api_customer_write.rs:106,154,158-166）。

其余域的状态：

- 商机 `stage`：无 CHECK、无默认值、无枚举校验（migrations/0005_create_opportunity.sql:13、src/opportunity_types.rs:49-50）；在线写入与导入统一校验阶段取值，卡单查询排除的终态是 `won` / `lost`（卡单查询把它们排除，src/api_stage.rs:242），前端漏斗按 initial / proposal / negotiation / won / lost 展示（frontend/src/plugins/crm/PipelineView.vue:69-73）。阶段变更由触发器写入 `opportunity_stage_history`（migrations/0016_opportunity_stage_history.sql:37-41,46-50）。
- 合同 `status`：无 CHECK（migrations/0006_create_contract.sql:14）；在线写入与导入统一校验状态取值，`void` 从金额统计与排行中排除（src/api_dashboard.rs:58,75,119、src/api_relations.rs:205）；前端选项为 draft / active / completed / void（frontend/src/plugins/crm/ContractsView.vue:114-119）。
- 回款没有状态字段，只有软删（migrations/0007_create_payment.sql:7-23）；软删会冲减 `contract.paid_cents` 与 `payment_daily`（migrations/0017_payment_soft_delete_fix.sql:18-81）。

## 8. 禁止事项

- 不得查询其他插件的 schema。CRM 只读内核 `sys.*`：数据权限需要 `sys_role_dept` / `sys_user_role` / `sys_dept`（crates/kernel/src/scope.rs:40-53），外键需要 `sys_tenant`（migrations/0014:14、0016:10），不跨插件直接读表。
- 不得把数据库行直接序列化：对外一律经 `CustomerVo` / `ContactVo` / `OpportunityVo` / `ContractVo` / `PaymentVo` 投影（src/model.rs:15-46 等）。
- 不得在前端做数据权限过滤（后端负责，前端只展示）。
- 字典字段（`level` / `source` / `industry` / `method`）不写后端逻辑分支、不加 CHECK：取值由运营增删（migrations/0019:8-9、crates/kernel/src/system_dict_seed.rs:9-11）。
- 金额一律用「分」（`*_cents`），换算放展示层（src/export.rs:55）。
- 删除必须软删：写接口只置 `deleted_at`（src/api_customer_write.rs:187）。**现状**：没有 CRM 归档/物理清理任务，软删行长期保留；唯一物理删除 CRM 数据的路径是租户级清理（crates/kernel/src/tenant_purge.rs:33-95）。原文档「物理删除由归档任务统一处理」与代码不符。
- 跟进记录创建必须携带租户内幂等键；同一客户的下一次联系完成使用版本条件更新，避免并发覆盖。幂等键已用于**其他客户**时返回 409，不会把别的客户记录当成创建结果返回。提醒任务只负责本实例扫描，数据库 claim 和通知幂等用于降低重复发送；跨实例调度仍需后续统一任务中心接管。
- 跟进时间线除人工记录外，商机阶段变化由触发器（`0023_activity_system_events.sql`）写入 `activity_type = 'system'` 的业务事件；当前只覆盖商机阶段变更，合同/回款事件尚未写入时间线。
- 到期提醒目前**每个下一次联系只提醒一次**（`reminder_sent_at` 置位后不再重复）；多次催办与升级属于后续阶段能力，不在本插件内实现。
- 不得在 handler 里直接写 SQL（规范见 AGENTS.md §3：handler → service → repository）。**存量代码是 handler 内联 SQL**（src/api_customers.rs:40-55、src/api_customer_write.rs:41-48、src/opportunity.rs:47-51 等），改动遵照最小修改，不要再把新 SQL 扩散到更多文件。

## 9. 导出完整性

同步客户导出沿用关键字、来源、行业和原数据权限。匹配超过 5000 行时返回 422，先缩小筛选范围。合同、回款、商机、联系人异步任务按稳定顺序多查一行，最多 20000 行，超限任务失败且无下载文件。现有异步插件上下文不传业务筛选条件，禁止把当前页面的过滤结果当作实际导出范围。
