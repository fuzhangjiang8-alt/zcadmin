//! 应用层加密底座（ADR-0010）：AES-256-GCM 信封加密、随机令牌、盲索引。
//!
//! # 职责
//!
//! - [`Crypto::seal`] / [`Crypto::open`]：字段级加密，密文 `v{ver}:{base64(nonce‖密文‖tag)}`，
//!   **AAD 绑定上下文**（租户/表列/行 id），密文被搬到别处会解密失败；
//! - [`Crypto::wrap_dek`] / [`Crypto::unwrap_dek`]：文件数据密钥（DEK）的包裹；
//! - [`Crypto::blind_index`]：机密字段的精确查询索引（HMAC，密钥与加密密钥分离）；
//! - [`random_token`]：256 位 CSPRNG 令牌（会话/PAT）。
//!
//! # 密钥管理
//!
//! `ZCADMIN_MASTER_KEYS=版本:base64key[,版本:base64key]`，**首项为当前写入密钥**，
//! 其余仅用于解密历史密文（轮换）。密钥必须是 32 字节。未配置时：
//! release 构建拒绝启动（由 `config::security` 校验），debug 构建使用固定开发密钥并告警。
//!
//! # 边界
//!
//! 不做存储与 SQL；调用方负责把密文写入 `*_enc` 列并传入正确的 AAD。
//! 轮换/重加密由 [`Crypto::needs_rotation`] 判定，具体回填任务在各业务模块。

use aes_gcm::aead::{rand_core::RngCore, Aead, KeyInit, OsRng, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use hmac::{Hmac, Mac};
use sha2::Sha256;

/// 96 位 nonce（GCM 推荐长度）。
const NONCE_LEN: usize = 12;
/// 开发回退密钥版本号。
const DEV_VERSION: u32 = 0;

/// 加密错误：不携带明文/密钥内容，避免写入日志泄漏。
#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    /// 主密钥配置格式不合法。
    #[error("主密钥配置不合法: {0}")]
    BadKeyConfig(String),
    /// 密文格式不合法或被篡改/上下文不匹配（二者无法区分，也不应区分）。
    #[error("解密失败：密文无效、被篡改或上下文不匹配")]
    Open,
    /// 密文使用的密钥版本不在当前配置中。
    #[error("未找到密钥版本 {0}")]
    UnknownVersion(u32),
    /// 加密失败（极少见，通常是内部错误）。
    #[error("加密失败")]
    Seal,
}

/// 一个版本化的主密钥。
#[derive(Clone)]
struct VersionedKey {
    version: u32,
    key: [u8; 32],
}

/// 加密服务：持有当前与历史主密钥。`Clone` 廉价，随 `AppState` 共享。
#[derive(Clone)]
pub struct Crypto {
    /// 第 0 项为当前写入密钥。
    keys: std::sync::Arc<Vec<VersionedKey>>,
    /// 是否为开发回退密钥（用于启动告警/基线校验）。
    dev_fallback: bool,
}

impl std::fmt::Debug for Crypto {
    /// 刻意不输出密钥内容。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Crypto")
            .field(
                "versions",
                &self.keys.iter().map(|k| k.version).collect::<Vec<_>>(),
            )
            .field("dev_fallback", &self.dev_fallback)
            .finish()
    }
}

impl Crypto {
    /// 解析 `ZCADMIN_MASTER_KEYS`；`None` 或空串时使用开发回退密钥。
    pub fn from_config(raw: Option<&str>) -> Result<Self, CryptoError> {
        let raw = raw.map(str::trim).filter(|s| !s.is_empty());
        let Some(raw) = raw else {
            return Ok(Self::dev_fallback());
        };
        let mut keys = Vec::new();
        for item in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let (ver, b64) = item
                .split_once(':')
                .ok_or_else(|| CryptoError::BadKeyConfig("每项须为 版本:base64".into()))?;
            let version: u32 = ver
                .trim()
                .parse()
                .map_err(|_| CryptoError::BadKeyConfig("版本号必须是正整数".into()))?;
            if version == DEV_VERSION {
                return Err(CryptoError::BadKeyConfig("版本号 0 保留给开发密钥".into()));
            }
            let bytes = STANDARD
                .decode(b64.trim())
                .map_err(|_| CryptoError::BadKeyConfig("密钥不是合法 base64".into()))?;
            let key: [u8; 32] = bytes
                .try_into()
                .map_err(|_| CryptoError::BadKeyConfig("密钥必须是 32 字节".into()))?;
            if keys.iter().any(|k: &VersionedKey| k.version == version) {
                return Err(CryptoError::BadKeyConfig(format!("版本 {version} 重复")));
            }
            keys.push(VersionedKey { version, key });
        }
        if keys.is_empty() {
            return Ok(Self::dev_fallback());
        }
        Ok(Self {
            keys: std::sync::Arc::new(keys),
            dev_fallback: false,
        })
    }

    /// 开发回退：固定派生密钥，**绝不可用于生产**。
    fn dev_fallback() -> Self {
        let key = hkdf_like(b"zcadmin-dev-only-master-key", b"dev");
        Self {
            keys: std::sync::Arc::new(vec![VersionedKey {
                version: DEV_VERSION,
                key,
            }]),
            dev_fallback: true,
        }
    }

    /// 是否使用了开发回退密钥。
    pub fn is_dev_fallback(&self) -> bool {
        self.dev_fallback
    }

    /// 当前写入密钥的版本号。
    pub fn current_version(&self) -> u32 {
        self.keys[0].version
    }

    /// 密文是否由旧版本密钥生成（需要重加密）。格式不合法按「需要」处理。
    pub fn needs_rotation(&self, sealed: &str) -> bool {
        parse_version(sealed).is_none_or(|v| v != self.current_version())
    }

    fn cipher(&self, version: u32) -> Result<Aes256Gcm, CryptoError> {
        let k = self
            .keys
            .iter()
            .find(|k| k.version == version)
            .ok_or(CryptoError::UnknownVersion(version))?;
        Ok(Aes256Gcm::new((&k.key).into()))
    }

    /// 加密字段。`aad` 须包含 租户/表列/行 标识，解密时必须一致。
    pub fn seal(&self, plaintext: &[u8], aad: &str) -> Result<String, CryptoError> {
        let cur = &self.keys[0];
        let cipher = self.cipher(cur.version)?;
        let mut nonce = [0u8; NONCE_LEN];
        OsRng.fill_bytes(&mut nonce);
        let ct = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: plaintext,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| CryptoError::Seal)?;
        let mut blob = Vec::with_capacity(NONCE_LEN + ct.len());
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ct);
        Ok(format!("v{}:{}", cur.version, STANDARD.encode(blob)))
    }

    /// 解密字段；任何格式错误/篡改/AAD 不一致都返回 [`CryptoError::Open`]。
    pub fn open(&self, sealed: &str, aad: &str) -> Result<Vec<u8>, CryptoError> {
        let version = parse_version(sealed).ok_or(CryptoError::Open)?;
        let body = sealed
            .split_once(':')
            .map(|x| x.1)
            .ok_or(CryptoError::Open)?;
        let blob = STANDARD.decode(body).map_err(|_| CryptoError::Open)?;
        if blob.len() < NONCE_LEN + 16 {
            return Err(CryptoError::Open);
        }
        let (nonce, ct) = blob.split_at(NONCE_LEN);
        self.cipher(version)?
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: ct,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| CryptoError::Open)
    }

    /// 加密 UTF-8 文本的便捷封装。
    pub fn seal_str(&self, text: &str, aad: &str) -> Result<String, CryptoError> {
        self.seal(text.as_bytes(), aad)
    }

    /// 解密为 UTF-8 文本的便捷封装。
    pub fn open_str(&self, sealed: &str, aad: &str) -> Result<String, CryptoError> {
        String::from_utf8(self.open(sealed, aad)?).map_err(|_| CryptoError::Open)
    }

    /// 生成随机 32 字节数据密钥（DEK）。
    pub fn new_dek() -> [u8; 32] {
        let mut k = [0u8; 32];
        OsRng.fill_bytes(&mut k);
        k
    }

    /// 用主密钥包裹 DEK，返回可存库的密文串。
    pub fn wrap_dek(&self, dek: &[u8; 32], aad: &str) -> Result<String, CryptoError> {
        self.seal(dek, aad)
    }

    /// 解开被包裹的 DEK。
    pub fn unwrap_dek(&self, wrapped: &str, aad: &str) -> Result<[u8; 32], CryptoError> {
        self.open(wrapped, aad)?
            .try_into()
            .map_err(|_| CryptoError::Open)
    }

    /// 盲索引：`HMAC-SHA256(blind_key, 规范化明文)`，十六进制。用于加密字段的精确匹配查询。
    /// blind_key 由当前主密钥派生，与加密密钥用途分离；**轮换主密钥会改变索引值**，需重建索引。
    pub fn blind_index(&self, scope: &str, normalized: &str) -> String {
        let key = hkdf_like(&self.keys[0].key, format!("blind:{scope}").as_bytes());
        hex(&hmac_sha256(&key, normalized.as_bytes()))
    }
}

/// HMAC-SHA256。HMAC 对任意长度密钥都成功，`Err` 分支不可达；
/// 仍按 AGENTS 规则不用 unwrap/expect，失败时返回全零而非 panic（调用方只用于派生/索引）。
fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    match <Hmac<Sha256> as Mac>::new_from_slice(key) {
        Ok(mut mac) => {
            mac.update(data);
            mac.finalize().into_bytes().into()
        }
        Err(_) => [0u8; 32],
    }
}

/// 进程级加密句柄：供只拿到 `&PgPool` 的后台任务（Webhook 投递、回填）使用。
///
/// 由 `AppState::new` 在启动时设置一次；请求路径应优先用 `state.crypto`。
/// 之所以不改后台函数签名：它们被 `audit::` 重导出并被多处测试调用，
/// 全局只读句柄能把改动面收敛在加密层。未初始化时返回 `None`，调用方须按「无法解密」处理。
static GLOBAL: std::sync::OnceLock<Crypto> = std::sync::OnceLock::new();

/// 设置进程级加密句柄；重复调用保留第一次的值（测试里多次建 AppState 不会冲突）。
pub fn install_global(crypto: &Crypto) {
    let _ = GLOBAL.set(crypto.clone());
}

/// 取进程级加密句柄。
pub fn global() -> Option<&'static Crypto> {
    GLOBAL.get()
}
/// 解析 `v{n}:...` 前缀里的版本号。
fn parse_version(sealed: &str) -> Option<u32> {
    sealed.strip_prefix('v')?.split_once(':')?.0.parse().ok()
}

/// 极简密钥派生：`HMAC-SHA256(ikm, info)`（单块 HKDF-Expand 等价，足够做用途分离）。
fn hkdf_like(ikm: &[u8], info: &[u8]) -> [u8; 32] {
    hmac_sha256(ikm, info)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 生成 `n` 字节 CSPRNG 随机字节（TOTP 种子、盐等）。
pub fn random_bytes(n: usize) -> Vec<u8> {
    let mut buf = vec![0u8; n];
    OsRng.fill_bytes(&mut buf);
    buf
}

/// 生成 `n` 字节 CSPRNG 随机令牌（base64url，无填充）。会话/PAT 统一使用，
/// 不再依赖 UUID 实现细节；`n` 建议 ≥ 32。
pub fn random_token(n: usize) -> String {
    let mut buf = vec![0u8; n];
    OsRng.fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

/// 恒定时间比较（防时序侧信道），用于校验 OTP/签名等。
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    use subtle::ConstantTimeEq;
    a.len() == b.len() && a.ct_eq(b).into()
}

#[cfg(test)]
mod tests;
