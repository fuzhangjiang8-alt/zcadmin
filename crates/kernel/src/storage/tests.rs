//! 测试（子模块，原内联 tests 拆分）。

use super::range::{parse_single_range, RangeOutcome};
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

fn crypto() -> crate::crypto::Crypto {
    crate::crypto::Crypto::from_config(None).expect("dev crypto")
}

/// 加密落盘：磁盘上看不到明文，load 解密还原，历史明文文件仍可读。
#[tokio::test]
async fn encrypted_save_hides_plaintext_and_load_restores() {
    let root = temp_root();
    let plain_store = LocalStorage::new(&root);
    let s = LocalStorage::new(&root).with_crypto(crypto());
    let secret = b"top-secret-document-body".repeat(10);
    s.save("t/enc", &secret).await.expect("save");
    let on_disk = std::fs::read(root.join("t/enc")).expect("raw");
    assert!(crate::file_crypto::is_encrypted(&on_disk));
    assert!(!on_disk.windows(10).any(|w| w == b"top-secret"));
    assert_eq!(s.load("t/enc").await.expect("load"), secret);
    // 历史明文文件（无魔数）：开启加密后照常读取
    plain_store
        .save("t/legacy", b"legacy plain")
        .await
        .expect("legacy");
    assert_eq!(
        s.load("t/legacy").await.expect("load legacy"),
        b"legacy plain"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// 加密文件的 Range/HEAD：只返回请求区间，跨块读取正确。
#[tokio::test]
async fn encrypted_stream_supports_range_across_chunks_and_head() {
    use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
    let root = temp_root();
    let s = LocalStorage::new(&root).with_crypto(crypto());
    let data: Vec<u8> = (0..(crate::file_crypto::CHUNK * 2 + 1000))
        .map(|i| (i % 251) as u8)
        .collect();
    s.save("t/big", &data).await.expect("save");

    let mut h = HeaderMap::new();
    let from = crate::file_crypto::CHUNK - 5; // 跨第 0/1 块边界
    h.insert(
        header::RANGE,
        HeaderValue::from_str(&format!("bytes={from}-{}", from + 9)).unwrap(),
    );
    let r = s.stream("t/big", Method::GET, &h).await.expect("range");
    assert_eq!(r.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        r.headers()[header::CONTENT_RANGE],
        format!("bytes {from}-{}/{}", from + 9, data.len())
    );
    let body = axum::body::to_bytes(r.into_body(), 1 << 20)
        .await
        .expect("body");
    assert_eq!(body.as_ref(), &data[from..from + 10]);

    // 无 Range：整文件 200 且内容一致
    let r = s
        .stream("t/big", Method::GET, &HeaderMap::new())
        .await
        .expect("full");
    assert_eq!(r.status(), StatusCode::OK);
    let body = axum::body::to_bytes(r.into_body(), 1 << 22)
        .await
        .expect("body");
    assert_eq!(body.as_ref(), data.as_slice());

    // HEAD：只有长度（明文长度，不是密文长度）
    let r = s
        .stream("t/big", Method::HEAD, &HeaderMap::new())
        .await
        .expect("head");
    assert_eq!(r.headers()[header::CONTENT_LENGTH], data.len().to_string());
    assert!(axum::body::to_bytes(r.into_body(), 0)
        .await
        .expect("empty")
        .is_empty());

    // 越界 Range：416
    let mut h = HeaderMap::new();
    h.insert(header::RANGE, HeaderValue::from_static("bytes=99999999-"));
    let r = s.stream("t/big", Method::GET, &h).await.expect("416");
    assert_eq!(r.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    let _ = std::fs::remove_dir_all(&root);
}

/// 被篡改的密文块：读取必须失败，不得返回脏数据。
#[tokio::test]
async fn tampered_encrypted_file_fails_to_load() {
    let root = temp_root();
    let s = LocalStorage::new(&root).with_crypto(crypto());
    s.save("t/x", b"important").await.expect("save");
    let path = root.join("t/x");
    let mut raw = std::fs::read(&path).unwrap();
    let last = raw.len() - 1;
    raw[last] ^= 1;
    std::fs::write(&path, raw).unwrap();
    assert!(s.load("t/x").await.is_err());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn range_parsing_covers_forms_and_edges() {
    use RangeOutcome::*;
    assert_eq!(
        parse_single_range("bytes=0-9", 100),
        Some(Satisfiable(0, 9))
    );
    assert_eq!(
        parse_single_range("bytes=90-", 100),
        Some(Satisfiable(90, 99))
    );
    assert_eq!(
        parse_single_range("bytes=-10", 100),
        Some(Satisfiable(90, 99))
    );
    assert_eq!(
        parse_single_range("bytes=5-500", 100),
        Some(Satisfiable(5, 99))
    );
    assert_eq!(parse_single_range("bytes=100-", 100), Some(Unsatisfiable));
    assert_eq!(parse_single_range("bytes=9-5", 100), Some(Unsatisfiable));
    assert_eq!(parse_single_range("bytes=0-1,5-6", 100), None);
    assert_eq!(parse_single_range("items=0-1", 100), None);
    assert_eq!(parse_single_range("bytes=0-0", 0), Some(Unsatisfiable));
}

/// 两个独立存储实例使用相同挂载路径与密钥时，生成、下载和回收应互相可见。
#[tokio::test]
async fn shared_directory_across_instances() {
    let root = temp_root();
    let master = crypto();
    let producer = LocalStorage::new(&root).with_crypto(master.clone());
    let consumer = LocalStorage::new(&root).with_crypto(master);
    let key = "export.xlsx";
    producer.save(key, b"fixture").await.expect("save");
    assert_eq!(consumer.load(key).await.expect("load"), b"fixture");
    consumer.remove(key).await.expect("remove");
    assert!(producer.load(key).await.is_err());
    std::fs::remove_dir(root).expect("empty test root");
}
