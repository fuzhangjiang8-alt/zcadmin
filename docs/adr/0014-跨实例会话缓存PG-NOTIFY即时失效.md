# ADR-0014：基于 PostgreSQL LISTEN/NOTIFY 的跨实例会话缓存即时失效

- 状态：已采纳（2026-12-16，用户已批准全量优化方案落地）
- 相关代码：`crates/kernel/src/session.rs`、`crates/kernel/src/session/cache.rs`
- 相关文档：[商业级中台全面优化方案](../商业级中台全面优化方案-2026-12-16.md)（P2-3）

## 背景

多副本部署下，`SessionStore` 使用 30 秒 TTL 的进程内内存缓存降低每次请求查库开销，但当实例 A 执行强制下线、重置密码、停用用户/租户或变更角色权限时，仅清除了实例 A 本地缓存，实例 B/C 最长存在 30 秒的权限与会话残留窗口。若直接强制绑定 Redis，则会破坏私有化单机/单 PG 零额外基础设施的交付优势。

## 决策

1. 利用唯一持久化真相源 PostgreSQL 自带的 `LISTEN / NOTIFY` 通道 `zcadmin_session_invalidation`：
   - 任何会话撤销（按 token 哈希、按用户、按租户）在数据库写操作成功后执行 `SELECT pg_notify('zcadmin_session_invalidation', payload)`；
   - 每个应用实例后台派生一条专用 `PgListener` 监听协程（自动重连；断线重连瞬间主动清空一次本实例会话缓存兜底防漏消息），收到通知后毫秒级驱逐本实例 `SessionCache` 对应条目并递增失效代次（防在途旧查询回填）。
2. 保持 30 秒本地缓存 TTL 作为网络抖动下的最终一致性上界，不将 PG NOTIFY 误用为持久化消息队列。

## 影响与回滚

- 零新增第三方 crate、零外部中间件依赖，每个实例仅增加 1 条空闲监听连接；
- 监听异常自动降级为既有 30 秒 TTL 本地缓存语义，不影响主业务请求可用性。
