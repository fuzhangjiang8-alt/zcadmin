# ADR-0009：可靠审计与事务 Outbox 演进边界

- 状态：待评审（Proposed，2026-12-10）
- 相关代码：`crates/kernel/src/audit.rs`、`crates/kernel/src/jobs.rs`、`crates/kernel/src/exports_runner.rs`
- 相关文档：[01 后端架构](../01-后端架构.md)、[03 数据架构](../03-数据架构.md)

## 背景

当前审计写入（`audit::record` / `audit::record_user`）在业务事务提交**之后**另起事务落库，若写入失败仅记录 `tracing::error!` 并吞掉错误（`crates/kernel/src/audit.rs:150-153`），保证不因审计故障拖垮主业务。但对于高合规审计要求（必须“业务成功则审计必达”），存在进程重启或瞬时连接故障导致的审计丢失窗口。

同理，后台周期任务（`jobs.rs`）采用进程内定时调度 + advisory lock 选主，导出任务（`exports_runner.rs`）依赖启动时 `recover_stale` 回收超过 15 分钟的 `pending/running` 记录，尚无通用的持久任务表与 Outbox 投递机制。

## 提案边界

1. **当前阶段显式边界（保持现状）**：
   - 未引入持久 Outbox 表与通用任务队列表之前，不宣称“强一致零丢失审计”或“通用持久队列”；
   - 现有 `audit_subscription_dispatch` 与 `exports_runner` 继续沿用各自专用状态表和启动恢复语义。
2. **引入 Outbox 的触发条件与最小设计（供评审批准后实施）**：
   - 触发条件：接入金融/政企等零审计丢失合规要求，或新增跨插件可靠异步事件（如 CRM 合同签约触发工作流/计费异步同步）；
   - 表结构：新增 `sys.sys_outbox`（`id`, `tenant_id`, `topic`, `payload_json`, `status`, `attempts`, `next_retry_at`, `created_at`），必须按标准租户表启用 `ENABLE + FORCE ROW LEVEL SECURITY`；
   - 写入约束：业务写事务提交前在同一 `TenantTx` 内插入 Outbox 行，由受控后台 worker + `FOR UPDATE SKIP LOCKED` 批量消费与幂等投递，外部 HTTP 投递严禁在业务事务内等待。

## 备选方案

| 方案 | 不选原因 |
|---|---|
| 让审计与业务严格同事务且放弃失败降级 | 审计分区或日志表偶发锁冲突会直接阻断核心业务，且跨插件事件仍缺统一载体 |
| 立即引入外部 MQ（RabbitMQ / Kafka） | 违反当前模块化单体零额外中间件依赖原则，增加部署与运维复杂度 |

## 影响与回滚

- 本 ADR 获批实施前，不更改现有 `audit.rs` 契约与表结构；
- 未来实施时通过新增迁移建表并双写灰度切换，回滚只需停止 worker 并恢复直接调用路径。
