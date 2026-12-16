//! 测试（子模块，原内联 tests 拆分）。

use super::*;

fn crypto() -> Crypto {
    Crypto::from_config(None).expect("dev crypto")
}

fn sample(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i % 251) as u8).collect()
}

#[test]
fn roundtrip_for_sizes_around_chunk_boundaries() {
    let c = crypto();
    for n in [
        0,
        1,
        100,
        CHUNK - 1,
        CHUNK,
        CHUNK + 1,
        2 * CHUNK,
        2 * CHUNK + 7,
        5 * CHUNK + 123,
    ] {
        let plain = sample(n);
        let enc = encrypt(&c, "t/f1", &plain).unwrap();
        assert!(is_encrypted(&enc));
        assert_eq!(decrypt(&c, "t/f1", &enc).unwrap(), plain, "size {n}");
        let h = parse_header(&c, "t/f1", &enc).unwrap();
        assert_eq!(
            plain_len(h.len, enc.len() as u64),
            Some(n as u64),
            "len {n}"
        );
    }
}

#[test]
fn ciphertext_does_not_contain_plaintext_and_differs_per_encryption() {
    let c = crypto();
    let plain = b"super-secret-content-super-secret-content".to_vec();
    let a = encrypt(&c, "t/f", &plain).unwrap();
    let b = encrypt(&c, "t/f", &plain).unwrap();
    assert_ne!(a, b);
    assert!(!a.windows(12).any(|w| w == b"super-secret"));
}

#[test]
fn wrong_key_path_cannot_decrypt() {
    let c = crypto();
    let enc = encrypt(&c, "tenantA/f1", b"data").unwrap();
    // 文件被复制到别的存储 key 下：头部 DEK 的 AAD 不符
    assert!(decrypt(&c, "tenantB/f1", &enc).is_err());
}

#[test]
fn tampering_reordering_and_truncation_are_detected() {
    let c = crypto();
    let plain = sample(3 * CHUNK + 10);
    let enc = encrypt(&c, "t/f", &plain).unwrap();
    let h = parse_header(&c, "t/f", &enc).unwrap();
    // 翻转一个密文字节
    let mut bad = enc.clone();
    let mid = h.len + CHUNK / 2;
    bad[mid] ^= 1;
    assert!(decrypt(&c, "t/f", &bad).is_err());
    // 截断到块边界（丢掉末块）
    let full = CHUNK + TAG;
    let truncated = &enc[..h.len + 2 * full];
    assert!(
        decrypt(&c, "t/f", truncated).is_err(),
        "截断必须被末块标记发现"
    );
    // 交换两个块
    let mut swapped = enc.clone();
    let (a, b) = (h.len, h.len + full);
    let first: Vec<u8> = swapped[a..a + full].to_vec();
    let second: Vec<u8> = swapped[b..b + full].to_vec();
    swapped[a..a + full].copy_from_slice(&second);
    swapped[b..b + full].copy_from_slice(&first);
    assert!(decrypt(&c, "t/f", &swapped).is_err());
}

#[test]
fn legacy_plaintext_is_not_mistaken_for_encrypted() {
    assert!(!is_encrypted(b"hello world"));
    assert!(!is_encrypted(b"ZCE"));
    assert!(parse_header(&crypto(), "k", b"hello world").is_err());
}

#[test]
fn single_chunk_decrypt_matches_range_math() {
    let c = crypto();
    let plain = sample(2 * CHUNK + 50);
    let enc = encrypt(&c, "t/f", &plain).unwrap();
    let h = parse_header(&c, "t/f", &enc).unwrap();
    let full = CHUNK + TAG;
    let c1 = &enc[h.len + full..h.len + 2 * full];
    assert_eq!(
        decrypt_chunk(&h, "t/f", 1, false, c1).unwrap(),
        plain[CHUNK..2 * CHUNK]
    );
    let c2 = &enc[h.len + 2 * full..];
    assert_eq!(
        decrypt_chunk(&h, "t/f", 2, true, c2).unwrap(),
        plain[2 * CHUNK..]
    );
}

#[test]
fn header_rewrap_rotates_kek_without_reencrypting_body() {
    let k1 = Crypto::from_config(Some("1:QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUE=")).unwrap();
    let k2_with_old = Crypto::from_config(Some(
        "2:QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI=,1:QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUE=",
    ))
    .unwrap();
    let k2_only =
        Crypto::from_config(Some("2:QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI=")).unwrap();

    let plain = sample(2 * CHUNK + 321);
    let enc_v1 = encrypt(&k1, "tenant1/file1", &plain).unwrap();
    let (old_end, mut rotated) = rewrap_header_bytes(&k2_with_old, "tenant1/file1", &enc_v1)
        .unwrap()
        .expect("v1 头部应被重包裹");
    rotated.extend_from_slice(&enc_v1[old_end..]);

    assert!(
        rewrap_header_bytes(&k2_with_old, "tenant1/file1", &rotated)
            .unwrap()
            .is_none(),
        "已是最新 KEK 版本时不应重复改写"
    );
    assert_eq!(decrypt(&k2_only, "tenant1/file1", &rotated).unwrap(), plain);
}
