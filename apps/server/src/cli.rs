//! 服务子命令（从 `main` 拆出，控制单文件行数）：容器健康检查与 OpenAPI 导出。

use std::time::Duration;

/// 容器健康检查模式：只做 TCP 连通性探测。
///
/// 为什么不用 `/readyz`：容器内没有 curl，而且探针不应依赖数据库——
/// 数据库故障时容器被反复重启只会让问题更糟。就绪判断交给负载均衡。
pub async fn healthcheck() -> anyhow::Result<()> {
    let addr = std::env::var("BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
    // 监听地址可能是 `[::]:8080` 或 `0.0.0.0:8080`，探测时统一改成回环地址。
    let target = addr
        .replace("[::]", "127.0.0.1")
        .replace("0.0.0.0", "127.0.0.1");
    match tokio::time::timeout(
        Duration::from_secs(2),
        tokio::net::TcpStream::connect(&target),
    )
    .await
    {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(error)) => {
            eprintln!("healthcheck failed: {error}");
            std::process::exit(1);
        }
        Err(_) => {
            eprintln!("healthcheck failed: 连接 {target} 超时");
            std::process::exit(1);
        }
    }
}

/// 导出 OpenAPI 契约到 stdout（不连库、不启服务）。
pub fn dump_openapi() -> anyhow::Result<()> {
    let plugins = kernel::plugin::load_plugins()?;
    let doc = kernel::openapi::build_with(&plugins);
    println!("{}", serde_json::to_string_pretty(&doc)?);
    Ok(())
}
