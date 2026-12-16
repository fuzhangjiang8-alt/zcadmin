//! 文件静态加密格式（ADR-0010 / S4）：分块 AES-256-GCM，自带头部，兼容历史明文文件。
//!
//! # 文件格式
//!
//! ```text
//! magic "ZCE1"(4) | wrapped_len(u16 BE) | wrapped_dek(UTF-8, 主密钥包裹的 DEK) | nonce_prefix(4) |
//! 块 0 | 块 1 | ... | 末块
//! 每块 = AES-GCM(明文 ≤ 64 KiB) = 密文 + 16 字节 tag
//! ```
//!
//! - **nonce** = `nonce_prefix(4) ‖ 块序号(u64 BE)`：同一 DEK 下每块唯一；DEK 每文件随机，
//!   所以不同文件不会出现 (key, nonce) 重复。
//! - **AAD** = `存储 key ‖ 末块标记(1 字节)`：把密文绑定到文件，并让「截断到某个块边界」
//!   因末块标记不符而解密失败（防截断），块序号进 nonce 因此重排/复制块也会失败。
//! - **历史文件**：没有魔数头的文件视为明文，原样读取（升级无需迁移）。
//!
//! # Range 读取
//!
//! 明文偏移 `p` 对应块 `p / 64KiB`；每块密文长度固定（末块除外），可直接计算磁盘偏移，
//! 只读取并解密覆盖请求区间的那几块。
//!
//! # 边界
//!
//! 纯数据格式与编解码，不做磁盘 IO；磁盘读写、HTTP 响应在 `storage`。

use crate::crypto::Crypto;
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};

/// 魔数：同时是格式版本。
pub const MAGIC: &[u8; 4] = b"ZCE1";
/// 明文分块大小。
pub const CHUNK: usize = 64 * 1024;
/// 每块 GCM tag 长度。
const TAG: usize = 16;
/// 头部固定长度之外：魔数 + 长度字段。
const FIXED_HEAD: usize = 4 + 2;
/// nonce 前缀长度。
const PREFIX: usize = 4;

/// 解码错误：不区分篡改/截断/密钥不符，避免泄漏细节。
#[derive(Debug, thiserror::Error)]
pub enum FileCryptoError {
    /// 数据不是合法的加密文件或已被破坏。
    #[error("加密文件无效、被篡改或被截断")]
    Invalid,
    /// 加密失败。
    #[error("文件加密失败")]
    Seal,
    /// 主密钥处理失败（密钥版本缺失等）。
    #[error(transparent)]
    Key(#[from] crate::crypto::CryptoError),
}

/// 是否是本格式的加密文件（只看魔数）。
pub fn is_encrypted(head: &[u8]) -> bool {
    head.starts_with(MAGIC)
}

/// 解析后的头部信息。
#[derive(Debug)]
pub struct Header {
    /// 明文数据密钥。
    pub dek: [u8; 32],
    /// nonce 前缀。
    pub prefix: [u8; PREFIX],
    /// 头部总长度（块数据的起始偏移）。
    pub len: usize,
}

fn aad(key: &str, last: bool) -> Vec<u8> {
    let mut v = key.as_bytes().to_vec();
    v.push(u8::from(last));
    v
}

fn nonce(prefix: &[u8; PREFIX], index: u64) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[..PREFIX].copy_from_slice(prefix);
    n[PREFIX..].copy_from_slice(&index.to_be_bytes());
    n
}

fn cipher(dek: &[u8; 32]) -> Aes256Gcm {
    Aes256Gcm::new(dek.into())
}

/// 头部 AAD（包裹 DEK 时使用）：绑定存储 key。
fn dek_aad(key: &str) -> String {
    format!("file-dek|{key}")
}

/// 加密整个文件内容，返回可直接落盘的字节。
pub fn encrypt(crypto: &Crypto, key: &str, plain: &[u8]) -> Result<Vec<u8>, FileCryptoError> {
    use aes_gcm::aead::{rand_core::RngCore, OsRng};
    let dek = Crypto::new_dek();
    let wrapped = crypto.wrap_dek(&dek, &dek_aad(key))?;
    let wrapped = wrapped.as_bytes();
    let wrapped_len = u16::try_from(wrapped.len()).map_err(|_| FileCryptoError::Seal)?;
    let mut prefix = [0u8; PREFIX];
    OsRng.fill_bytes(&mut prefix);

    let mut out = Vec::with_capacity(
        FIXED_HEAD + wrapped.len() + PREFIX + plain.len() + TAG * (plain.len() / CHUNK + 1),
    );
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&wrapped_len.to_be_bytes());
    out.extend_from_slice(wrapped);
    out.extend_from_slice(&prefix);

    let cipher = cipher(&dek);
    // 空文件也写一个（仅 tag 的）末块，保证「截断为空」可被检测。
    let chunks: Vec<&[u8]> = if plain.is_empty() {
        vec![&[][..]]
    } else {
        plain.chunks(CHUNK).collect()
    };
    let total = chunks.len();
    for (i, chunk) in chunks.into_iter().enumerate() {
        let last = i + 1 == total;
        let n = nonce(&prefix, i as u64);
        let ct = cipher
            .encrypt(
                Nonce::from_slice(&n),
                Payload {
                    msg: chunk,
                    aad: &aad(key, last),
                },
            )
            .map_err(|_| FileCryptoError::Seal)?;
        out.extend_from_slice(&ct);
    }
    Ok(out)
}

/// 解析头部并解开 DEK。`data` 至少要包含完整头部。
pub fn parse_header(crypto: &Crypto, key: &str, data: &[u8]) -> Result<Header, FileCryptoError> {
    if !is_encrypted(data) || data.len() < FIXED_HEAD {
        return Err(FileCryptoError::Invalid);
    }
    let wrapped_len = usize::from(u16::from_be_bytes([data[4], data[5]]));
    let end = FIXED_HEAD + wrapped_len + PREFIX;
    if data.len() < end {
        return Err(FileCryptoError::Invalid);
    }
    let wrapped = std::str::from_utf8(&data[FIXED_HEAD..FIXED_HEAD + wrapped_len])
        .map_err(|_| FileCryptoError::Invalid)?;
    let dek = crypto
        .unwrap_dek(wrapped, &dek_aad(key))
        .map_err(|_| FileCryptoError::Invalid)?;
    let mut prefix = [0u8; PREFIX];
    prefix.copy_from_slice(&data[FIXED_HEAD + wrapped_len..end]);
    Ok(Header {
        dek,
        prefix,
        len: end,
    })
}

/// 检查并重包裹 `ZCE1` 文件头部中的 DEK（用于主密钥 KEK 轮换，无需重加密正文分块）。
///
/// - 明文文件返回 `Ok(None)`；
/// - 已是当前主密钥版本的合法密文文件在验真 DEK 后返回 `Ok(None)`；
/// - 旧版本密钥包裹的文件返回 `Ok(Some((原头部字节数, 新头部字节)))`；
/// - 头部损坏或 AAD 不匹配返回 `Err`。
pub fn rewrap_header_bytes(
    crypto: &Crypto,
    key: &str,
    data: &[u8],
) -> Result<Option<(usize, Vec<u8>)>, FileCryptoError> {
    if !is_encrypted(data) {
        return Ok(None);
    }
    if data.len() < FIXED_HEAD {
        return Err(FileCryptoError::Invalid);
    }
    let wrapped_len = usize::from(u16::from_be_bytes([data[4], data[5]]));
    let old_end = FIXED_HEAD + wrapped_len + PREFIX;
    if data.len() < old_end {
        return Err(FileCryptoError::Invalid);
    }
    let wrapped = std::str::from_utf8(&data[FIXED_HEAD..FIXED_HEAD + wrapped_len])
        .map_err(|_| FileCryptoError::Invalid)?;
    let dek = crypto
        .unwrap_dek(wrapped, &dek_aad(key))
        .map_err(|_| FileCryptoError::Invalid)?;
    if !crypto.needs_rotation(wrapped) {
        return Ok(None);
    }
    let new_wrapped = crypto.wrap_dek(&dek, &dek_aad(key))?;
    let new_bytes = new_wrapped.as_bytes();
    let new_len = u16::try_from(new_bytes.len()).map_err(|_| FileCryptoError::Seal)?;
    let prefix = &data[FIXED_HEAD + wrapped_len..old_end];
    let mut head = Vec::with_capacity(FIXED_HEAD + new_bytes.len() + PREFIX);
    head.extend_from_slice(MAGIC);
    head.extend_from_slice(&new_len.to_be_bytes());
    head.extend_from_slice(new_bytes);
    head.extend_from_slice(prefix);
    Ok(Some((old_end, head)))
}

/// 明文总长度（由密文总长度推算，不需要解密）。
pub fn plain_len(header_len: usize, file_len: u64) -> Option<u64> {
    let body = file_len.checked_sub(header_len as u64)?;
    let full = (CHUNK + TAG) as u64;
    let chunks = body.div_ceil(full).max(1);
    body.checked_sub(chunks * TAG as u64)
}

/// 解密一个块。`index` 为块序号，`last` 为是否末块。
pub fn decrypt_chunk(
    header: &Header,
    key: &str,
    index: u64,
    last: bool,
    ct: &[u8],
) -> Result<Vec<u8>, FileCryptoError> {
    let n = nonce(&header.prefix, index);
    cipher(&header.dek)
        .decrypt(
            Nonce::from_slice(&n),
            Payload {
                msg: ct,
                aad: &aad(key, last),
            },
        )
        .map_err(|_| FileCryptoError::Invalid)
}

/// 解密整个文件（头部 + 全部块）。
pub fn decrypt(crypto: &Crypto, key: &str, data: &[u8]) -> Result<Vec<u8>, FileCryptoError> {
    let header = parse_header(crypto, key, data)?;
    let body = &data[header.len..];
    if body.len() < TAG {
        return Err(FileCryptoError::Invalid);
    }
    let full = CHUNK + TAG;
    let total = body.len().div_ceil(full);
    let mut out = Vec::with_capacity(body.len());
    for (i, ct) in body.chunks(full).enumerate() {
        out.extend(decrypt_chunk(&header, key, i as u64, i + 1 == total, ct)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
