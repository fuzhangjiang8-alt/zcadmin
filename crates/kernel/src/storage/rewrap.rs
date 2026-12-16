//! `ZCE1` 文件头 DEK 重包裹（KEK 轮换）：仅改头部，正文流式拷贝。
//!
//! 由 `LocalStorage::rewrap_key` 在受控阻塞池内调用；失败保留原文件。

use anyhow::{bail, Context};
use std::path::Path;

/// 在受控阻塞池内执行文件头重包裹（同步文件 IO，仅在该池内允许）。
pub(super) fn rewrap_file(
    crypto: &crate::crypto::Crypto,
    key: &str,
    path: &Path,
) -> anyhow::Result<bool> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let mut file =
        std::fs::File::open(path).with_context(|| format!("打开文件失败: {}", path.display()))?;
    let mut probe = vec![0u8; 8192];
    let n = file.read(&mut probe).context("读取文件头失败")?;
    probe.truncate(n);
    if !crate::file_crypto::is_encrypted(&probe) {
        return Ok(false);
    }
    if probe.len() < 6 {
        bail!("加密文件头损坏");
    }
    let wrapped_len = usize::from(u16::from_be_bytes([probe[4], probe[5]]));
    let old_end = 6 + wrapped_len + 4;
    if probe.len() < old_end {
        bail!("加密文件头不完整");
    }
    let Some((_, new_head)) = crate::file_crypto::rewrap_header_bytes(crypto, key, &probe)
        .map_err(|e| anyhow::anyhow!("{e}"))?
    else {
        return Ok(false);
    };
    let tmp = path.with_file_name(format!(".rewrap-{}.tmp", uuid::Uuid::now_v7()));
    let result = (|| -> anyhow::Result<()> {
        let mut out = std::fs::File::create(&tmp)?;
        out.write_all(&new_head)?;
        file.seek(SeekFrom::Start(old_end as u64))?;
        std::io::copy(&mut file, &mut out)?;
        out.sync_all()?;
        drop(out);
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result?;
    Ok(true)
}
