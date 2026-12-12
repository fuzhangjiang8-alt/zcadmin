//! TOTP（RFC 6238）与一次性恢复码（纯函数，无 IO）。
//!
//! - 时间步长 30 秒，6 位动态截断码，时钟窗口 ±1 步；
//! - 防重放：只接受步号大于 `last_step` 的验证码（同一验证码用第二次必失败）；
//! - 恢复码：高熵随机串分组展示，存储为「盐 + SHA-256」摘要，校验恒定时间比较。

use crate::crypto::{constant_time_eq, random_bytes};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use hmac::{Hmac, Mac};
use sha1::Sha1;
use sha2::{Digest, Sha256};

/// 时间步长（秒）。
pub const PERIOD: i64 = 30;
/// 验证码位数。
pub const DIGITS: u32 = 6;
/// 恢复码个数（enrollment 时生成）。
pub const RECOVERY_CODE_COUNT: usize = 10;

type HmacSha1 = Hmac<Sha1>;

/// 生成 20 字节 TOTP 种子。
pub fn generate_secret() -> Vec<u8> {
    random_bytes(20)
}

/// RFC 4648 base32（无填充、大写），供 otpauth URL 与扫码录入。
pub fn base32_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut out = String::with_capacity(data.len() * 8 / 5 + 1);
    let mut bits: u32 = 0;
    let mut nbits: u32 = 0;
    for byte in data {
        bits = (bits << 8) | u32::from(*byte);
        nbits += 8;
        while nbits >= 5 {
            nbits -= 5;
            out.push(ALPHABET[((bits >> nbits) & 31) as usize] as char);
            bits &= (1 << nbits) - 1;
        }
    }
    if nbits > 0 {
        out.push(ALPHABET[((bits << (5 - nbits)) & 31) as usize] as char);
    }
    out
}

/// base32 解码（忽略大小写、空白与连字符）；非法字符返回 `None`。
pub fn base32_decode(text: &str) -> Option<Vec<u8>> {
    let cleaned: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect::<String>()
        .to_ascii_uppercase();
    let mut bits: u32 = 0;
    let mut nbits: u32 = 0;
    let mut out = Vec::with_capacity(cleaned.len() * 5 / 8);
    for ch in cleaned.chars() {
        let v = match ch {
            'A'..='Z' => ch as u32 - 'A' as u32,
            '2'..='7' => ch as u32 - '2' as u32 + 26,
            _ => return None,
        };
        bits = (bits << 5) | v;
        nbits += 5;
        if nbits >= 8 {
            nbits -= 8;
            out.push((bits >> nbits) as u8);
            bits &= (1 << nbits) - 1;
        }
    }
    Some(out)
}

/// 当前时间步。
pub fn counter_now(unix_secs: i64) -> i64 {
    unix_secs.div_euclid(PERIOD)
}

/// HOTP（RFC 4226）：8 字节计数器大端 + HMAC-SHA1 + 动态截断。
pub fn hotp(secret: &[u8], counter: i64) -> String {
    let mut mac = match <HmacSha1 as Mac>::new_from_slice(secret) {
        Ok(mac) => mac,
        Err(_) => return "000000".to_string(),
    };
    mac.update(&counter.to_be_bytes());
    let hash = mac.finalize().into_bytes();
    let offset = (hash[19] & 0x0f) as usize;
    let binary = (u32::from_be_bytes([
        hash[offset],
        hash[offset + 1],
        hash[offset + 2],
        hash[offset + 3],
    ]) & 0x7fff_ffff) as u64;
    let modulus = 10u64.pow(DIGITS);
    format!("{:0>width$}", binary % modulus, width = DIGITS as usize)
}

/// 校验验证码；成功返回命中的步号（调用方须把它写入 last_step 防重放）。
pub fn verify_code(
    secret: &[u8],
    code: &str,
    unix_secs: i64,
    last_step: Option<i64>,
) -> Option<i64> {
    let now = counter_now(unix_secs);
    for step in [now - 1, now, now + 1] {
        if last_step.is_some_and(|last| step <= last) {
            continue;
        }
        if constant_time_eq(hotp(secret, step).as_bytes(), code.trim().as_bytes()) {
            return Some(step);
        }
    }
    None
}

/// otpauth:// 订阅 URL（扫码录入）。
pub fn otpauth_url(issuer: &str, account: &str, secret_b32: &str) -> String {
    format!(
        "otpauth://totp/{}:{}?secret={}&issuer={}&digits={}&period={}",
        url_encode_component(issuer),
        url_encode_component(account),
        secret_b32,
        url_encode_component(issuer),
        DIGITS,
        PERIOD
    )
}

/// 百分号编码（路径/查询组件）；只放行 RFC 3986 unreserved 字符。
fn url_encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// 生成恢复码（分组展示，如 `abcd-efgh-2345`）：12 字符、字符集无歧义。
pub fn generate_recovery_code() -> String {
    // 31 字符无歧义表；每个字符取一个随机字节（模偏差可忽略，熵约 59 位）。
    const ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    let raw = random_bytes(12);
    let chars: String = raw
        .iter()
        .map(|b| ALPHABET[(*b as usize) % ALPHABET.len()] as char)
        .collect();
    format!("{}-{}-{}", &chars[0..4], &chars[4..8], &chars[8..12])
}

/// 生成一组恢复码及其存储摘要 `(明文, 盐(base64url), 哈希(hex))`。
pub fn generate_recovery_codes(count: usize) -> Vec<(String, String, String)> {
    (0..count)
        .map(|_| {
            let plain = generate_recovery_code();
            let (salt, hash) = hash_recovery_code(&plain);
            (plain, salt, hash)
        })
        .collect()
}

/// 恢复码规范化：去空白/连字符、转大写。
pub fn normalize_recovery_code(code: &str) -> String {
    code.chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect::<String>()
        .to_ascii_uppercase()
}

/// 计算恢复码摘要：`SHA256(salt_bytes ‖ normalized)` 十六进制，盐另行存储。
pub fn hash_recovery_code_with_salt(code: &str, salt: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt);
    hasher.update(normalize_recovery_code(code).as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// 新盐 + 摘要。
pub fn hash_recovery_code(code: &str) -> (String, String) {
    let salt = random_bytes(16);
    (
        URL_SAFE_NO_PAD.encode(&salt),
        hash_recovery_code_with_salt(code, &salt),
    )
}

/// 用存储的盐校验恢复码（恒定时间）。
pub fn verify_recovery_code(code: &str, salt_b64: &str, expected_hash_hex: &str) -> bool {
    let Ok(salt) = URL_SAFE_NO_PAD.decode(salt_b64) else {
        return false;
    };
    let computed = hash_recovery_code_with_salt(code, &salt);
    constant_time_eq(computed.as_bytes(), expected_hash_hex.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &[u8] = b"12345678901234567890";

    #[test]
    fn rfc4226_vectors() {
        let expected = [
            "755224", "287082", "359152", "969429", "338314", "254676", "287922", "162583",
            "399871", "520489",
        ];
        for (counter, code) in expected.iter().enumerate() {
            assert_eq!(hotp(SECRET, counter as i64), *code, "counter {counter}");
        }
    }

    #[test]
    fn totp_window_and_replay_guard() {
        // t=59 → counter 1 → 287082
        assert_eq!(verify_code(SECRET, "287082", 59, None), Some(1));
        // ±1 步容差
        assert_eq!(verify_code(SECRET, "755224", 59, None), Some(0));
        assert_eq!(verify_code(SECRET, "359152", 59, None), Some(2));
        // 已用步号不可重放
        assert_eq!(verify_code(SECRET, "287082", 59, Some(1)), None);
        assert_eq!(verify_code(SECRET, "287082", 59, Some(2)), None);
        // 错码
        assert_eq!(verify_code(SECRET, "000000", 59, None), None);
    }

    #[test]
    fn base32_roundtrip_and_tolerance() {
        for n in [1usize, 5, 20, 21] {
            let data = random_bytes(n);
            let encoded = base32_encode(&data);
            assert_eq!(base32_decode(&encoded).unwrap(), data);
            assert_eq!(base32_decode(&encoded.to_lowercase()).unwrap(), data);
        }
        assert_eq!(
            base32_encode(b"12345678901234567890"),
            "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"
        );
        assert!(base32_decode("not!base32").is_none());
    }

    #[test]
    fn otpauth_url_is_encoded() {
        let url = otpauth_url("ZC Admin", "user@example.com", "JBSWY3DPEHPK3PXP");
        assert!(
            url.starts_with("otpauth://totp/ZC%20Admin:user%40example.com?"),
            "{url}"
        );
        assert!(url.contains("secret=JBSWY3DPEHPK3PXP"));
    }

    #[test]
    fn recovery_codes_roundtrip_and_normalization() {
        let (salt, hash) = hash_recovery_code("abcd-efgh-2345");
        assert!(verify_recovery_code("ABCDEFGH2345", &salt, &hash));
        assert!(verify_recovery_code("abcd efgh 2345", &salt, &hash));
        assert!(!verify_recovery_code("wrong-code-9999", &salt, &hash));
        assert!(!verify_recovery_code("abcd-efgh-2345", "!!bad", &hash));
        let generated = generate_recovery_codes(RECOVERY_CODE_COUNT);
        assert_eq!(generated.len(), RECOVERY_CODE_COUNT);
        assert!(generated
            .iter()
            .all(|(p, _, _)| normalize_recovery_code(p).len() == 12));
        let (p, s, h) = &generated[0];
        assert!(verify_recovery_code(p, s, h));
    }
}
