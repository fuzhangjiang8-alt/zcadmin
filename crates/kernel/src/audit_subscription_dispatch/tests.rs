//! 测试（子模块，原内联 tests 拆分）。

use super::classify_error;
use crate::audit_notify::{render_template, sign_payload};
use uuid::Uuid;

#[test]
fn classify_error_buckets() {
    assert_eq!(classify_error("HTTP 500"), "http_5xx");
    assert_eq!(classify_error("HTTP 404"), "http_4xx");
    assert_eq!(classify_error("operation timed out"), "timeout");
    assert_eq!(classify_error("connection refused"), "network");
    assert_eq!(classify_error("something weird"), "other");
}

#[test]
fn render_template_replaces_all_placeholders() {
    let id = Uuid::nil();
    let out = render_template(
        r#"{"a":"{{action}}","n":{{count}},"s":"{{windowStart}}"}"#,
        id,
        "auth.login.failed",
        7,
        "2026-01-01",
        "2026-01-02",
    );
    assert_eq!(out, r#"{"a":"auth.login.failed","n":7,"s":"2026-01-01"}"#);
}

#[test]
fn sign_payload_matches_known_vector() {
    let sig = sign_payload("key", "The quick brown fox jumps over the lazy dog").unwrap();
    assert_eq!(
        sig,
        "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
    );
}
