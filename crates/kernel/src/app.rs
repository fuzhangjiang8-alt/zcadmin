//! 应用装配：校验插件 → 建池和迁移 → 种子与菜单 → 路由与中间件 → 后台任务。
//!
//! 关键约束：
//! - 插件迁移失败则整体启动失败（禁止带着未知 schema 状态半残启动）；
//! - 中间件从外到内：`DefaultBodyLimit` → `security::headers` → `client_ip` → `csrf` → `CORS`
//!   → `Compression` → `metrics` → `RequestId` → `Trace` → `CatchPanic` → `LoadShed/ConcurrencyLimit` → `Timeout`。

use crate::config::Config;
use crate::state::AppState;
use crate::{
    auth, configs, db, exports, files, health, notices, plugin, posts, system, user_import,
};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Router;
use std::time::Duration;
use tower::limit::ConcurrencyLimitLayer;
use tower::load_shed::LoadShedLayer;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::compression::predicate::{NotForContentType, Predicate, SizeAbove};
use tower_http::compression::CompressionLayer;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

pub use crate::app_migrate::migrate_only;
use crate::app_migrate::KERNEL_MIGRATOR;

/// 装配结果：可运行的路由 + 应用状态（状态可用于优雅停机）。
pub struct App {
    /// 已装配好的 axum 路由（状态已注入）。
    ///
    /// 生产入口必须用 `app.router.into_make_service_with_connect_info::<SocketAddr>()`
    /// 交给 `axum::serve`，否则拿不到 TCP 对端地址，可信代理判断会失效。
    pub router: Router,
    /// 应用状态，供 main 做停机清理等操作。
    pub state: AppState,
}

/// 构建应用。
pub async fn build(config: Config) -> anyhow::Result<App> {
    // 指标记录器必须在使用前安装（幂等）
    crate::metrics::install();
    crate::ratelimit::install(&config.rate_limit);
    let plugins = plugin::load_enabled_plugins(&config.plugins.disabled)?;
    plugin::validate(&plugins)?;
    // 1) 数据库（ADR-0012：强制模式下实测角色属性，超管/BYPASSRLS 拒绝承载流量）
    let pool = db::connect(&config.database).await?;
    if config.is_security_enforced() {
        db::verify_runtime_role(&pool).await?;
    }
    let state = AppState::new(pool, config.clone())?;

    // 2) 迁移：默认在启动时执行；RUN_MIGRATIONS_ON_BOOT=false 时由 initContainer/流水线先行
    //    以 DDL 角色（--migrate-only）执行，运行进程只持 DML 权限。
    let run_migrations = !matches!(
        std::env::var("RUN_MIGRATIONS_ON_BOOT").as_deref(),
        Ok("false") | Ok("0")
    );
    if run_migrations {
        let mut migration_cfg = config.database.clone();
        let mut own_pool = None;
        if let Ok(url) = std::env::var("MIGRATION_DATABASE_URL") {
            if !url.trim().is_empty() {
                migration_cfg.url = url;
                own_pool = Some(db::connect(&migration_cfg).await?);
            }
        }
        let mpool = own_pool.as_ref().unwrap_or(&state.db);
        db::ensure_schema(mpool, "sys").await?;
        db::run_migrations(mpool, "sys", &KERNEL_MIGRATOR).await?;
        for p in &plugins {
            let meta = p.meta();
            db::ensure_schema(mpool, meta.id).await?;
            if let Some(migrator) = p.migrations() {
                db::run_migrations(mpool, meta.id, migrator).await?;
            }
            tracing::info!(plugin = meta.id, version = meta.version, "插件迁移完成");
        }
        if let Some(p) = own_pool {
            p.close().await;
        }
    } else {
        tracing::warn!(
            "RUN_MIGRATIONS_ON_BOOT=false：跳过启动迁移，要求已由 --migrate-only 先行执行"
        );
    }

    tracing::info!(
        enabled = plugins.len(),
        disabled = ?config.plugins.disabled,
        "发现并启用插件"
    );

    // 4) 权限点由插件声明，内核负责落库（幂等；DML，运行角色可执行）
    for p in &plugins {
        let meta = p.meta();
        system::sync_plugin_permissions(&state.db, meta.id, &p.permissions()).await?;
    }

    // 4.5) 身份域种子数据：首次启动时创建默认租户与管理员
    system::ensure_seed(&state.db, &config.auth).await?;
    // 标准业务字典：按租户幂等补齐（见 system_dict_seed 为什么不能用迁移）
    system::ensure_default_dicts(&state.db).await?;
    // 参数配置目录：按租户补齐缺失键、刷新元数据，不覆盖已保存的值
    crate::config_catalog::sync_catalog(&state.db).await?;
    system::ensure_default_menus(&state.db).await?;
    for plugin in &plugins {
        system::sync_plugin_menus(&state.db, &plugin.menus()).await?;
    }
    system::ensure_default_alert_rules(&state.db).await?;

    // 5) 路由拼装：内核 + 插件（P1-4：/api/v1 镜像全部业务与系统接口，含 auth）
    let system_router = system::routes()
        .merge(files::routes())
        .merge(notices::routes())
        .merge(configs::routes())
        .merge(exports::routes())
        .merge(user_import::routes())
        .merge(posts::routes());
    let router = Router::new()
        .merge(health::routes())
        .nest("/api/auth", auth::routes())
        .nest("/api/v1/auth", auth::routes())
        .nest("/api/system", system_router.clone())
        .nest("/api/v1/system", system_router)
        .route(
            "/metrics",
            axum::routing::get(crate::metrics::metrics_handler),
        );

    // 契约文档默认开启；公网部署用 EXPOSE_API_DOCS=false（关闭时不注册路由，返回框架原生 404）。
    let mut router = if config.server.expose_api_docs {
        router
            .route(
                "/api/openapi.json",
                axum::routing::get(crate::openapi::serve),
            )
            .route("/docs", axum::routing::get(crate::openapi::docs))
    } else {
        tracing::warn!("接口文档已关闭（EXPOSE_API_DOCS=false）");
        router
    };

    for p in &plugins {
        let meta = p.meta();
        router = router
            .nest(&format!("/api/{}", meta.id), p.routes())
            .nest(&format!("/api/v1/{}", meta.id), p.routes());
        tracing::info!(plugin = meta.id, "插件路由已挂载: /api/{}", meta.id);
    }

    // 未知 /api/* 显式 404（problem+json），不被 SPA fallback 吞成 200 HTML（P1-4）。
    router = router
        .route("/api", axum::routing::any(api_not_found))
        .route("/api/{*unmatched}", axum::routing::any(api_not_found));

    // 6) 中间件
    let cors = crate::app_middleware::build_cors(&config)?;
    let max_concurrency =
        crate::app_middleware::effective_concurrency(config.server.max_concurrency);

    let router = router
        // 最内层：请求超时（超时预算应小于网关层）
        // 显式指定 408，避免上游拿到一个含义不明的错误。
        // 注意：只约束 handler future，不约束响应体传输。
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(config.server.request_timeout_secs),
        ))
        // 过载保护：并发满时立即 503，而不是排队。
        //
        // 三层必须用 ServiceBuilder 组合后再外层套一次：LoadShed 会把错误类型
        // 变成 `BoxError`，如果分开 `.layer()`，Router 会在中间那一步就拒绝编译。
        //
        // 组合顺序（ServiceBuilder 中先加的在外层）：
        // HandleError（把 BoxError 转成 503）→ LoadShed（检测内层是否就绪）
        // → ConcurrencyLimit（信号量）。
        .layer(
            tower::ServiceBuilder::new()
                .layer(axum::error_handling::HandleErrorLayer::new(
                    |error: tower::BoxError| async move {
                        tracing::warn!(%error, "并发上限已满，请求被快速拒绝");
                        crate::error::AppError::Unavailable
                    },
                ))
                .layer(LoadShedLayer::new())
                .layer(ConcurrencyLimitLayer::new(max_concurrency)),
        )
        // panic 隔离：handler 里任何 panic 只影响当前请求（500），进程继续服务。
        // 必须配合 Cargo.toml 的 `panic = "unwind"`，否则这一层永远不会生效。
        .layer(CatchPanicLayer::custom(handle_panic))
        // 访问日志与耗时（默认是 DEBUG，这里显式提到 INFO，否则生产看不到访问日志）
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(
                    tower_http::trace::DefaultMakeSpan::new()
                        .level(tracing::Level::INFO)
                        .include_headers(false),
                )
                .on_request(tower_http::trace::DefaultOnRequest::new().level(tracing::Level::INFO))
                .on_response(
                    tower_http::trace::DefaultOnResponse::new()
                        .level(tracing::Level::INFO)
                        .latency_unit(tower_http::LatencyUnit::Millis),
                ),
        )
        // 把 request-id 回写到响应头，便于前后端对账
        .layer(PropagateRequestIdLayer::x_request_id())
        // 为每个请求生成 request-id
        .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid))
        // 指标：记录每个请求的耗时与状态码
        .layer(axum::middleware::from_fn(crate::metrics::track))
        // 压缩：只压文本类且大于 1KB 的响应，避免浪费 CPU 压缩小 JSON / 已压缩的 xlsx
        .layer(
            CompressionLayer::new().compress_when(
                SizeAbove::new(1024)
                    .and(NotForContentType::GRPC)
                    .and(NotForContentType::IMAGES),
            ),
        )
        // CORS（预检请求不应该进入鉴权链）
        .layer(cors)
        // CSRF：不安全方法校验来源（在认证前，省一次会话查询）
        .layer(axum::middleware::from_fn(crate::csrf::guard))
        // AppCredential v2 签名：对真实请求体算 SHA-256 注入扩展（仅带 v2/nonce 头时生效）
        .layer(axum::middleware::from_fn(
            crate::auth_pat_hmac::inject_body_sha,
        ))
        // 解析客户端 IP（可信代理由配置决定）；必须在限流/审计之前
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::client_ip::inject,
        ))
        // 安全响应头：CSP / X-Frame-Options / Referrer-Policy / HSTS
        // 放在最外层：被 CSRF/限流拒绝的 4xx 响应也要带安全头。
        .layer(axum::middleware::from_fn(crate::security::headers))
        // 默认请求体上限 2MB。没有这道闸，攻击者可以用一个 Content-Length
        // 很大的请求把内存打满；上传/导入路由在自己的路由上单独放宽。
        .layer(axum::extract::DefaultBodyLimit::max(2 * 1024 * 1024))
        // 完成状态注入
        .with_state(state.clone());

    tracing::info!(
        max_concurrency,
        request_timeout_secs = config.server.request_timeout_secs,
        trusted_proxies = state.trusted_proxies.len(),
        "中间件链已装配"
    );

    // 前端静态托管：目录存在时启用（单二进制交付形态）
    let mut router = router;
    let web_dist = config.server.web_dist.clone();
    if std::path::Path::new(&web_dist).is_dir() {
        router = router.fallback_service(
            ServeDir::new(&web_dist)
                .not_found_service(ServeFile::new(format!("{web_dist}/index.html"))),
        );
        tracing::info!(dir = %web_dist, "已启用前端静态托管");
    }

    // 启动期先补齐未来 2 个月的审计分区，再统一派生全部后台周期任务（含分布式锁）
    crate::audit::ensure_partitions(&state.db, 2).await?;
    crate::jobs::spawn(state.clone(), &config);

    Ok(App { router, state })
}

/// 未知 API 路由兜底：统一 404 problem+json。
async fn api_not_found() -> axum::response::Response {
    crate::error::AppError::NotFound.into_response()
}

/// panic → 500 的转换器。
///
/// 只把 panic 消息写日志（含路由，便于定位），**不**回传给客户端：
/// panic 文本可能包含 SQL、路径或内存内容，属于内部信息。
/// 响应体与 [`crate::error::AppError`] 的 5xx 保持同一种格式，
/// 前端不需要为 panic 单独写分支。
fn handle_panic(err: Box<dyn std::any::Any + Send + 'static>) -> axum::response::Response {
    let detail = if let Some(s) = err.downcast_ref::<String>() {
        s.clone()
    } else if let Some(s) = err.downcast_ref::<&str>() {
        (*s).to_string()
    } else {
        "未知 panic".to_string()
    };
    tracing::error!(panic = %detail, "处理器发生 panic，已转换为 500");
    crate::error::AppError::Internal(anyhow::anyhow!("请求处理发生未预期错误")).into_response()
}
