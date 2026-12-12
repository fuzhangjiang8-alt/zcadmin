//! 测试（子模块，原内联 tests 拆分）。

use super::*;

fn key_b64(byte: u8) -> String {
    STANDARD.encode([byte; 32])
}

fn crypto() -> Crypto {
    Crypto::from_config(Some(&format!("2:{}", key_b64(7)))).unwrap()
}

#[test]
fn roundtrip_and_ciphertext_is_randomized() {
    let c = crypto();
    let a = c.seal_str("topsecret", "t1|webhook.secret|r1").unwrap();
    let b = c.seal_str("topsecret", "t1|webhook.secret|r1").unwrap();
    assert_ne!(a, b, "相同明文每次密文必须不同（随机 nonce）");
    assert!(a.starts_with("v2:"));
    assert_eq!(c.open_str(&a, "t1|webhook.secret|r1").unwrap(), "topsecret");
}

#[test]
fn aad_binds_context_so_ciphertext_cannot_be_moved() {
    let c = crypto();
    let sealed = c.seal_str("x", "tenantA|file|1").unwrap();
    assert!(matches!(
        c.open_str(&sealed, "tenantB|file|1"),
        Err(CryptoError::Open)
    ));
    assert!(matches!(
        c.open_str(&sealed, "tenantA|file|2"),
        Err(CryptoError::Open)
    ));
}

#[test]
fn tampering_is_detected() {
    let c = crypto();
    let sealed = c.seal_str("x", "a").unwrap();
    let (head, body) = sealed.split_once(':').unwrap();
    let mut raw = STANDARD.decode(body).unwrap();
    let last = raw.len() - 1;
    raw[last] ^= 1;
    let bad = format!("{head}:{}", STANDARD.encode(raw));
    assert!(matches!(c.open_str(&bad, "a"), Err(CryptoError::Open)));
    assert!(matches!(c.open_str("garbage", "a"), Err(CryptoError::Open)));
    assert!(matches!(c.open_str("v2:AAAA", "a"), Err(CryptoError::Open)));
}

#[test]
fn rotation_keeps_old_ciphertext_readable() {
    let old = Crypto::from_config(Some(&format!("1:{}", key_b64(1)))).unwrap();
    let sealed = old.seal_str("legacy", "a").unwrap();
    let rotated = Crypto::from_config(Some(&format!("2:{},1:{}", key_b64(2), key_b64(1)))).unwrap();
    assert_eq!(rotated.current_version(), 2);
    assert!(rotated.needs_rotation(&sealed));
    assert_eq!(rotated.open_str(&sealed, "a").unwrap(), "legacy");
    let resealed = rotated.seal_str("legacy", "a").unwrap();
    assert!(!rotated.needs_rotation(&resealed));
    // 去掉旧密钥后旧密文不可读
    let only_new = Crypto::from_config(Some(&format!("2:{}", key_b64(2)))).unwrap();
    assert!(matches!(
        only_new.open_str(&sealed, "a"),
        Err(CryptoError::UnknownVersion(1))
    ));
}

#[test]
fn dek_wrap_roundtrip() {
    let c = crypto();
    let dek = Crypto::new_dek();
    let wrapped = c.wrap_dek(&dek, "file:1").unwrap();
    assert_eq!(c.unwrap_dek(&wrapped, "file:1").unwrap(), dek);
    assert!(c.unwrap_dek(&wrapped, "file:2").is_err());
}

#[test]
fn blind_index_is_deterministic_scoped_and_not_plaintext() {
    let c = crypto();
    let a = c.blind_index("customer.phone", "13812345678");
    assert_eq!(a, c.blind_index("customer.phone", "13812345678"));
    assert_ne!(a, c.blind_index("contact.phone", "13812345678"));
    assert_ne!(a, c.blind_index("customer.phone", "13812345679"));
    assert_eq!(a.len(), 64);
    assert!(!a.contains("138"));
}

#[test]
fn config_validation() {
    assert!(Crypto::from_config(Some("1:not-base64!!")).is_err());
    assert!(Crypto::from_config(Some(&format!("1:{}", STANDARD.encode([0u8; 16])))).is_err());
    assert!(Crypto::from_config(Some(&format!("0:{}", key_b64(1)))).is_err());
    assert!(Crypto::from_config(Some(&format!("1:{k},1:{k}", k = key_b64(1)))).is_err());
    assert!(Crypto::from_config(Some("nocolon")).is_err());
    assert!(Crypto::from_config(None).unwrap().is_dev_fallback());
    assert!(Crypto::from_config(Some("  ")).unwrap().is_dev_fallback());
}

#[test]
fn debug_output_never_contains_key_material() {
    let c = crypto();
    let dbg = format!("{c:?}");
    assert!(!dbg.contains(&key_b64(7)) && dbg.contains("versions"));
}

#[test]
fn random_tokens_are_long_unique_and_url_safe() {
    let a = random_token(32);
    assert_eq!(a.len(), 43);
    assert_ne!(a, random_token(32));
    assert!(a
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
}

#[test]
fn constant_time_eq_semantics() {
    assert!(constant_time_eq(b"abc", b"abc"));
    assert!(!constant_time_eq(b"abc", b"abd"));
    assert!(!constant_time_eq(b"abc", b"ab"));
}
