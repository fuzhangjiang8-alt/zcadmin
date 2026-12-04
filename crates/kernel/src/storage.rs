//! 对象存储抽象（M3：本地磁盘实现）。
//!
//! # 为什么先做本地实现
//!
//! 私有化交付场景里，客户往往没有 S3/MinIO；本地磁盘 + 定期备份是最小可用方案。
//! 接口保持与对象存储一致（`save / load / remove` + 由服务端生成 key），
//! 后续接 S3 只需要替换本文件的实现，业务代码不动。
//!
//! # 安全约束
//!
//! 存储 key **必须由服务端生成**（`{tenant_id}/{file_id}`），
//! 且 `resolve` 会拒绝绝对路径与 `..`，防止路径穿越写到任意位置。

use anyhow::{bail, Context};
use std::path::{Path, PathBuf};

/// 本地磁盘存储。
#[derive(Debug, Clone)]
pub struct LocalStorage {
    /// 根目录。
    root: PathBuf,
}

impl LocalStorage {
    /// 创建存储实例（目录不存在时自动创建）。
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        if let Err(e) = std::fs::create_dir_all(&root) {
            // 这里不直接失败：首次写入时会给出更明确的错误
            tracing::warn!(dir = %root.display(), error = %e, "创建存储目录失败");
        }
        Self { root }
    }

    /// 把相对 key 解析为绝对路径，并做安全校验。
    fn resolve(&self, key: &str) -> anyhow::Result<PathBuf> {
        let path = Path::new(key);
        if key.is_empty() || path.is_absolute() || path.has_root() || key.contains("..") {
            bail!("非法的存储 key: {key}");
        }
        Ok(self.root.join(path))
    }

    /// 在同目录写临时文件，并通过 rename 发布完整文件（覆盖同 key）。
    pub async fn save(&self, key: &str, bytes: &[u8]) -> anyhow::Result<()> {
        let path = self.resolve(key)?;
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .with_context(|| format!("创建目录失败: {}", parent.display()))?;
        }
        let temporary = path.with_file_name(format!(".upload-{}.tmp", uuid::Uuid::now_v7()));
        let result = async {
            tokio::fs::write(&temporary, bytes).await?;
            tokio::fs::rename(&temporary, &path).await
        }
        .await;
        if let Err(error) = result {
            if let Err(cleanup) = tokio::fs::remove_file(&temporary).await {
                if cleanup.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!(%cleanup, "清理未发布的临时文件失败");
                }
            }
            return Err(error).with_context(|| format!("写入文件失败: {}", path.display()));
        }
        Ok(())
    }

    /// 将授权后的本地文件作为流响应，支持 GET、HEAD 和 Range。
    /// 不存在的文件由 HTTP 文件服务返回 404，其他打开错误交给调用方处理。
    pub(crate) async fn stream(
        &self,
        key: &str,
        method: axum::http::Method,
        headers: &axum::http::HeaderMap,
    ) -> anyhow::Result<axum::response::Response> {
        use axum::{
            body::Body,
            http::{header, Request},
        };
        let path = self.resolve(key)?;
        let mut request = Request::new(Body::empty());
        *request.method_mut() = method;
        if let Some(range) = headers.get(header::RANGE) {
            request.headers_mut().insert(header::RANGE, range.clone());
        }
        let response = tower_http::services::ServeFile::new(path)
            .try_call(request)
            .await
            .context("打开下载文件失败")?;
        Ok(response.map(Body::new))
    }

    /// 读取文件全部内容。
    pub async fn load(&self, key: &str) -> anyhow::Result<Vec<u8>> {
        let path = self.resolve(key)?;
        tokio::fs::read(&path)
            .await
            .with_context(|| format!("读取文件失败: {}", path.display()))
    }

    /// 删除文件（不存在视为成功，保证幂等）。
    pub async fn remove(&self, key: &str) -> anyhow::Result<()> {
        let path = self.resolve(key)?;
        match tokio::fs::remove_file(&path).await {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e).with_context(|| format!("删除文件失败: {}", path.display())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root() -> PathBuf {
        std::env::temp_dir().join(format!("zcadmin-test-{}", uuid::Uuid::new_v4()))
    }

    /// 路径穿越必须被拒绝（这是文件模块最重要的安全断言）。
    #[test]
    fn rejects_path_traversal() {
        let s = LocalStorage::new(temp_root());
        assert!(s.resolve("../etc/passwd").is_err());
        assert!(s.resolve("/etc/passwd").is_err());
        assert!(s.resolve("a/../../b").is_err());
        assert!(s.resolve("tenant/file").is_ok());
    }

    /// 流响应只返回请求区间，并支持仅请求元数据。
    #[tokio::test]
    async fn streams_range_and_head() {
        use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
        let root = temp_root();
        let storage = LocalStorage::new(&root);
        let key = "tenant/file";
        storage.save(key, b"0123456789").await.expect("save");
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=2-4"));
        let response = storage
            .stream(key, Method::GET, &headers)
            .await
            .expect("range");
        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(response.headers()[header::CONTENT_RANGE], "bytes 2-4/10");
        let bytes = axum::body::to_bytes(response.into_body(), 16)
            .await
            .expect("body");
        assert_eq!(bytes.as_ref(), b"234");
        let head = storage
            .stream(key, Method::HEAD, &HeaderMap::new())
            .await
            .expect("head");
        assert_eq!(head.headers()[header::CONTENT_LENGTH], "10");
        assert!(axum::body::to_bytes(head.into_body(), 0)
            .await
            .expect("empty body")
            .is_empty());
        std::fs::remove_dir_all(root).expect("clean test files");
    }

    /// 写入后能读回，删除后读不到。
    #[tokio::test]
    async fn save_load_remove_roundtrip() {
        let root = temp_root();
        let s = LocalStorage::new(&root);
        s.save("t1/f1", b"hello").await.expect("save");
        assert_eq!(s.load("t1/f1").await.expect("load"), b"hello");
        s.remove("t1/f1").await.expect("remove");
        assert!(s.load("t1/f1").await.is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
