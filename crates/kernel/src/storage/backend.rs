//! 存储后端抽象（ADR-0015 / P2-3）：业务代码只依赖 [`StorageBackend`]，
//! `LocalStorage` 为默认实现；对象存储（S3/MinIO）后续按同一契约接入（含 ZCE1 客户端加密）。

use std::future::Future;
use std::pin::Pin;

use axum::http::{HeaderMap, Method};
use axum::response::Response;

use super::LocalStorage;

/// 异步 future 的装箱类型（dyn 兼容）。
pub(crate) type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 存储后端契约：所有路径均为服务端生成的相对 key。
pub trait StorageBackend: Send + Sync {
    /// 保存对象（加密由实现决定，LocalStorage 走 ZCE1）。
    fn save<'a>(&'a self, key: &'a str, bytes: &'a [u8]) -> BoxFuture<'a, anyhow::Result<()>>;
    /// 读取对象全部内容（解密后）。
    fn load<'a>(&'a self, key: &'a str) -> BoxFuture<'a, anyhow::Result<Vec<u8>>>;
    /// 删除对象（不存在视为成功）。
    fn remove<'a>(&'a self, key: &'a str) -> BoxFuture<'a, anyhow::Result<()>>;
    /// 删除前缀下全部内容（退租目录清理）。
    fn remove_prefix<'a>(&'a self, prefix: &'a str) -> BoxFuture<'a, anyhow::Result<()>>;
    /// 仅重包裹文件头 DEK 到当前 KEK 版本；无需轮换返回 false。
    fn rewrap_key<'a>(&'a self, key: &'a str) -> BoxFuture<'a, anyhow::Result<bool>>;
    /// 流式响应（Range/HEAD），解密对客户端透明。
    fn stream<'a>(
        &'a self,
        key: &'a str,
        method: Method,
        headers: &'a HeaderMap,
    ) -> BoxFuture<'a, anyhow::Result<Response>>;
}

impl StorageBackend for LocalStorage {
    fn save<'a>(&'a self, key: &'a str, bytes: &'a [u8]) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move { self.save(key, bytes).await })
    }
    fn load<'a>(&'a self, key: &'a str) -> BoxFuture<'a, anyhow::Result<Vec<u8>>> {
        Box::pin(async move { self.load(key).await })
    }
    fn remove<'a>(&'a self, key: &'a str) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move { self.remove(key).await })
    }
    fn remove_prefix<'a>(&'a self, prefix: &'a str) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move { self.remove_prefix(prefix).await })
    }
    fn rewrap_key<'a>(&'a self, key: &'a str) -> BoxFuture<'a, anyhow::Result<bool>> {
        Box::pin(async move { self.rewrap_key(key).await })
    }
    fn stream<'a>(
        &'a self,
        key: &'a str,
        method: Method,
        headers: &'a HeaderMap,
    ) -> BoxFuture<'a, anyhow::Result<Response>> {
        Box::pin(async move { self.stream(key, method, headers).await })
    }
}
