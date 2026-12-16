# ADR-0013：Outbox 多订阅者扇出、幂等消费契约与免全租户空扫调度

- 状态：已采纳（2026-12-16，用户已批准全量优化方案落地）
- 相关代码：`crates/kernel/src/outbox.rs`、`crates/kernel/src/notify_dispatch.rs`、`crates/kernel/migrations/0084_commercial_platform_hardening.sql`
- 相关文档：[商业级中台全面优化方案](../商业级中台全面优化方案-2026-12-16.md)（P1-1）、[ADR-0009](0009-可靠审计与Outbox演进边界.md)

## 背景

1. `OutboxHandlerRegistration` 原先只按 `topic` 精确查找首个订阅者（`Iterator::find`），当第二个插件订阅同一业务事件（如 `workflow.request.approved` 同时触发审计留痕与 CRM 合同激活）时会被静默忽略。
2. 通知中心在单条 `sys_notification` 内循环发送多渠道，任一渠道失败重投会导致已成功的邮件或付费短信被重复发送。
3. 后台 worker 每 30 秒串行遍历全量租户执行事务轮询，1000 租户空载即产生数百 QPS 无效查询，且单实例 `LOCK_OUTBOX` 限制了多副本水平扩展并带来最高 30 秒事件延迟。

## 决策

1. **多订阅者扇出契约**：`OutboxHandlerRegistration` 增加稳定标识 `subscriber: &'static str`；`find_handlers(topic)` 返回全部订阅者；内核提供 `sys.sys_outbox_inbox` 去重表与 `run_idempotent` 辅助函数，按 `(tenant_id, subscriber, event_id)` 保证至少一次投递下的精确一次业务副作用；单个订阅者失败仅记录并重试未完成订阅者，不重跑已成功订阅者。
2. **通知渠道级投递隔离**：新增 `sys.sys_notification_delivery` 按 `(notification_id, channel)` 独立记录投递状态、租约与退避，出站 HTTP 统一携带 `Idempotency-Key` 头并复用 `AppState` 全局 HTTP 客户端。
3. **活跃租户索引发现与即时唤醒**：通过 `SECURITY DEFINER` 只读函数（固定 `search_path = sys, pg_temp`）仅返回存在到期 `pending/processing` 任务的去重 `tenant_id`，结合 `FOR UPDATE SKIP LOCKED` + `lease_token` 移除全局 `LOCK_OUTBOX` 单点锁，并在进程内通过 `tokio::sync::Notify` 实现写后即时唤醒投递（<100ms）。

## 影响与回滚

- 插件事件订阅显式声明 `subscriber` 名称，启动与单测阶段即可校验无冲突；
- 新增表均为增量结构，回退时既有 `sys_outbox_event` 与 `sys_notification` 主表字段完全兼容。
