//! 机密字段的「密文/遗留明文」兼容层（S1 迁移期使用）。
//!
//! # 为什么需要
//!
//! 历史行的 `secret` 列是明文。上线后写入一律加密，读取需同时兼容两种形态，
//! 再由后台任务把明文行逐步重加密（[`seal_value`]），全部回填后可收紧为「只接受密文」。
//!
//! # 判定规则（避免把「恰好长得像密文的明文」误当密文）
//!
//! 存储值只有同时满足 `v{数字}:` 前缀 **且** base64 部分可解码、长度 ≥ nonce+tag 才视为密文。
//! 一个以 `v1:` 开头的真实明文口令几乎不可能同时满足后两条；即便碰上，
//! 解密失败时 [`open_value`] 会**回退按明文处理**并记录告警，而不是让业务不可用。
//!
//! # AAD
//!
//! `AAD = {租户 id}|{表.列}|{行标识}`，密文不能被搬到其他租户/表/行。

use crate::crypto::{Crypto, CryptoError};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;

/// 构造 AAD：租户 + 表列 + 行标识（用户级配置用 user_id，租户级用 tenant_id）。
pub fn aad(tenant_id: impl std::fmt::Display, column: &str, row: impl std::fmt::Display) -> String {
    format!("{tenant_id}|{column}|{row}")
}

/// 值是否「形似」本系统密文（只做形状判断，不解密）。
pub fn looks_sealed(value: &str) -> bool {
    let Some(rest) = value.strip_prefix('v') else {
        return false;
    };
    let Some((ver, body)) = rest.split_once(':') else {
        return false;
    };
    ver.parse::<u32>().is_ok() && STANDARD.decode(body).is_ok_and(|raw| raw.len() >= 12 + 16)
}

/// 加密后写库的值；空串保持空串（表示「未设置」）。
pub fn seal_value(crypto: &Crypto, plaintext: &str, aad: &str) -> Result<String, CryptoError> {
    if plaintext.is_empty() {
        return Ok(String::new());
    }
    crypto.seal_str(plaintext, aad)
}

/// 读取库中的值：密文解密，遗留明文原样返回。
///
/// 形似密文但解密失败（篡改/AAD 不符/密钥缺失）时，**不回退为明文**——
/// 否则攻击者把密文搬到别处就能让系统把密文本身当成口令使用；返回错误，由调用方决定拒绝。
/// 只有**不形似密文**的值才被视为遗留明文。
pub fn open_value(crypto: &Crypto, stored: &str, aad: &str) -> Result<String, CryptoError> {
    if stored.is_empty() {
        return Ok(String::new());
    }
    if looks_sealed(stored) {
        return crypto.open_str(stored, aad);
    }
    Ok(stored.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c() -> Crypto {
        Crypto::from_config(None).expect("dev crypto")
    }

    #[test]
    fn sealed_roundtrip_and_empty_passthrough() {
        let crypto = c();
        let a = aad("t1", "sys_audit_webhook.secret", "t1");
        let s = seal_value(&crypto, "hook-secret", &a).unwrap();
        assert!(looks_sealed(&s));
        assert_eq!(open_value(&crypto, &s, &a).unwrap(), "hook-secret");
        assert_eq!(seal_value(&crypto, "", &a).unwrap(), "");
        assert_eq!(open_value(&crypto, "", &a).unwrap(), "");
    }

    #[test]
    fn legacy_plaintext_is_returned_as_is() {
        let crypto = c();
        let a = aad("t1", "col", "r");
        for plain in [
            "legacy-secret",
            "v1:short",
            "v:abc",
            "v99:not base64!!",
            "abc",
        ] {
            assert!(!looks_sealed(plain), "{plain}");
            assert_eq!(open_value(&crypto, plain, &a).unwrap(), plain);
        }
    }

    #[test]
    fn moved_ciphertext_is_rejected_not_treated_as_plaintext() {
        let crypto = c();
        let s = seal_value(&crypto, "x", &aad("tenantA", "col", "r")).unwrap();
        assert!(open_value(&crypto, &s, &aad("tenantB", "col", "r")).is_err());
    }
}
