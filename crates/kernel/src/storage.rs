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
//!
//! # 静态加密（ADR-0010）
//!
//! 通过 [`LocalStorage::with_crypto`] 开启后，`save` 写入分块 AES-256-GCM 密文（格式见
//! `file_crypto`），`load`/`stream` 自动解密；没有魔数头的历史明文文件照常读取，无需迁移。
//! 磁盘被拷走、备份泄露时，没有主密钥无法还原内容。

use anyhow::{bail, Context};
use std::path::{Path, PathBuf};

/// 本地磁盘存储。
#[derive(Debug, Clone)]
pub struct LocalStorage {
    /// 根目录。
    root: PathBuf,
    /// 开启后新写入的文件加密落盘；读取始终按文件头自动识别。
    crypto: Option<crate::crypto::Crypto>,
}

impl LocalStorage {
    /// 创建存储实例（目录不存在时自动创建）。
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        if let Err(e) = std::fs::create_dir_all(&root) {
            // 这里不直接失败：首次写入时会给出更明确的错误
            tracing::warn!(dir = %root.display(), error = %e, "创建存储目录失败");
        }
        Self { root, crypto: None }
    }

    /// 开启静态加密：此后 `save` 写入密文。
    pub fn with_crypto(mut self, crypto: crate::crypto::Crypto) -> Self {
        self.crypto = Some(crypto);
        self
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
        // 加密是 CPU 密集操作（最大 25 MiB），走受控阻塞池，避免占住 async worker。
        let sealed;
        let bytes: &[u8] = match &self.crypto {
            Some(crypto) => {
                let (crypto, key_owned, plain) = (crypto.clone(), key.to_owned(), bytes.to_vec());
                sealed = crate::blocking::run(move || {
                    crate::file_crypto::encrypt(&crypto, &key_owned, &plain)
                })
                .await
                .map_err(|e| anyhow::anyhow!("文件加密调度失败: {e}"))?
                .map_err(|e| anyhow::anyhow!("文件加密失败: {e}"))?;
                &sealed
            }
            None => bytes,
        };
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
        // 加密文件：按块解密并自行构造响应（ServeFile 只会把密文原样吐出去）。
        if let Some(response) = self.stream_encrypted(&path, key, &method, headers).await? {
            return Ok(response);
        }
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

    /// 加密文件的流式响应；不是加密文件返回 `Ok(None)` 交给明文路径。
    ///
    /// 只读取并解密覆盖请求区间的块（每块 64 KiB），内存占用与区间大小成正比而非文件大小。
    /// 支持单区间 Range（`bytes=a-b` / `bytes=a-` / `bytes=-n`）；多区间退化为整文件 200。
    async fn stream_encrypted(
        &self,
        path: &Path,
        key: &str,
        method: &axum::http::Method,
        headers: &axum::http::HeaderMap,
    ) -> anyhow::Result<Option<axum::response::Response>> {
        use crate::file_crypto as fc;
        use axum::{
            body::Body,
            http::{header, HeaderValue, StatusCode},
            response::Response,
        };
        use tokio::io::AsyncReadExt;

        let mut file = match tokio::fs::File::open(path).await {
            Ok(f) => f,
            // 不存在交给明文路径，由 ServeFile 统一返回 404
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).context("打开下载文件失败"),
        };
        let file_len = file.metadata().await.context("读取文件元数据失败")?.len();
        let mut probe = vec![0u8; 4096.min(file_len as usize)];
        file.read_exact(&mut probe)
            .await
            .context("读取文件头失败")?;
        if !fc::is_encrypted(&probe) {
            return Ok(None);
        }
        let crypto = self
            .crypto
            .clone()
            .ok_or_else(|| anyhow::anyhow!("文件已加密但未配置主密钥"))?;
        let header = fc::parse_header(&crypto, key, &probe).map_err(|e| anyhow::anyhow!("{e}"))?;
        let plain_len = fc::plain_len(header.len, file_len)
            .ok_or_else(|| anyhow::anyhow!("加密文件长度异常"))?;

        let range = headers
            .get(header::RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| range::parse_single_range(v, plain_len));
        let (status, start, end) = match range {
            Some(range::RangeOutcome::Satisfiable(s, e)) => (StatusCode::PARTIAL_CONTENT, s, e),
            Some(range::RangeOutcome::Unsatisfiable) => {
                let mut r = Response::new(Body::empty());
                *r.status_mut() = StatusCode::RANGE_NOT_SATISFIABLE;
                r.headers_mut().insert(
                    header::CONTENT_RANGE,
                    HeaderValue::from_str(&format!("bytes */{plain_len}"))?,
                );
                return Ok(Some(r));
            }
            None => (StatusCode::OK, 0, plain_len.saturating_sub(1)),
        };
        let out_len = if plain_len == 0 { 0 } else { end - start + 1 };

        let mut response = if *method == axum::http::Method::HEAD || out_len == 0 {
            Response::new(Body::empty())
        } else {
            let first = start / fc::CHUNK as u64;
            let last = end / fc::CHUNK as u64;
            let total_chunks = plain_len.div_ceil(fc::CHUNK as u64).max(1);
            let skip = (start - first * fc::CHUNK as u64) as usize;
            // 分批流式解密（每批 8 块在阻塞池执行）：单连接内存恒定，不再整文件缓冲。
            let sync_file = std::fs::File::open(path).context("打开下载文件失败")?;
            Response::new(stream::decrypt_range_body(
                sync_file,
                &header,
                key,
                file_len,
                total_chunks,
                first,
                last,
                out_len,
                skip,
            ))
        };
        *response.status_mut() = status;
        let h = response.headers_mut();
        h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
        h.insert(header::CONTENT_LENGTH, HeaderValue::from(out_len));
        if status == StatusCode::PARTIAL_CONTENT {
            h.insert(
                header::CONTENT_RANGE,
                HeaderValue::from_str(&format!("bytes {start}-{end}/{plain_len}"))?,
            );
        }
        Ok(Some(response))
    }
    /// 读取文件全部内容。
    pub async fn load(&self, key: &str) -> anyhow::Result<Vec<u8>> {
        let path = self.resolve(key)?;
        let raw = tokio::fs::read(&path)
            .await
            .with_context(|| format!("读取文件失败: {}", path.display()))?;
        if !crate::file_crypto::is_encrypted(&raw) {
            return Ok(raw); // 历史明文文件
        }
        let crypto = self
            .crypto
            .clone()
            .ok_or_else(|| anyhow::anyhow!("文件已加密但未配置主密钥"))?;
        let key_owned = key.to_owned();
        crate::blocking::run(move || crate::file_crypto::decrypt(&crypto, &key_owned, &raw))
            .await
            .map_err(|e| anyhow::anyhow!("文件解密调度失败: {e}"))?
            .map_err(|e| anyhow::anyhow!("文件解密失败: {e}"))
    }

    /// 仅重包裹 `ZCE1` 头部 DEK 到当前 KEK 版本（KEK 轮换，ADR-0015）。
    /// 明文或已是当前版本返回 `Ok(false)`；完成重包裹返回 `Ok(true)`。
    /// 实现为“新临时文件 = 新头 + 原正文流式拷贝 → 原子 rename”，失败保留原文件。
    pub async fn rewrap_key(&self, key: &str) -> anyhow::Result<bool> {
        let path = self.resolve(key)?;
        let crypto = match &self.crypto {
            Some(c) => c.clone(),
            None => return Ok(false),
        };
        let key_owned = key.to_owned();
        crate::blocking::run(move || rewrap::rewrap_file(&crypto, &key_owned, &path))
            .await
            .map_err(|e| anyhow::anyhow!("文件头重包裹调度失败: {e}"))?
    }

    /// 删除前缀下全部内容（退租目录清理，ADR-0015）；不存在视为成功。
    pub async fn remove_prefix(&self, prefix: &str) -> anyhow::Result<()> {
        let root = self.resolve(prefix)?;
        match tokio::fs::metadata(&root).await {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(anyhow::Error::from(e)),
            Ok(m) if m.is_dir() => tokio::fs::remove_dir_all(&root).await?,
            Ok(_) => tokio::fs::remove_file(&root).await?,
        }
        Ok(())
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

mod backend;
mod range;
mod rewrap;
mod stream;

pub use backend::StorageBackend;

#[cfg(test)]
mod tests;
