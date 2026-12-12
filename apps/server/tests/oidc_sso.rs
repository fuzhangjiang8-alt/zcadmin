//! OIDC 单点登录端到端回归（S8，真库）：独立进程 Mock IdP（发现/令牌/JWKS）、
//! 授权码+PKCE、RS256 验签、JIT 开通与身份复用、停用后拒绝。
//!
//! Mock IdP 用 Python 进程（本机同进程回环监听会被拦截，与 webhook 测试同因），
//! id_token 由 Python 调用 openssl dgst 签名；RSA 为一次性测试密钥分量。
//! 需要 PATH 中有 `python` 与 `openssl`；无则测试失败即环境缺失，非逻辑失败。
//!
//! 运行（专用测试库）：
//! ```powershell
//! $env:DATABASE_URL="postgres://zcadmin:zcadmin@127.0.0.1:5432/zcadmin_itest"
//! $env:AUTH_FORCE_PASSWORD_CHANGE="false"
//! cargo test -p server --test oidc_sso -- --ignored --test-threads=1
//! ```

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use serde_json::{json, Value};
use std::io::Write as _;
use std::process::{Child, Command, Stdio};
use tower::ServiceExt;

use plugin_crm as _;
use plugin_demo as _;

const TEST_N: &str = "tuD2s-i70KCSoYEUNEZae-BB5cGGpkfPYbCRLmZ3U03mCMHR-hc2fRm5mO7Ef1lpwjmEmdpCaDGABHmq_ML3gdDSeduCBhFqeMPTqNyfAwMpK5BGjMEguNyXFscPlWoZHMEBU-c1g_uQV5YuvPTednl-V4-fdhBy2bUESQL-8pob3x4WyX9aL3N66LMZp9tT7GK-pEq6GH_Nh7ulhFD2JwHA3BE-nEi7NykCQ_7Y9Pmve_VBTkuyZ0MbOpBvN3gUofCZc7o152xLN0etEufN60c-bGeX9pmaRr8iOsYyDSWyvnQ-JQ4vbNoUPztuxI8evaHucMy0P36gldTQsQ4ObQ";
const TEST_E: &str = "AQAB";
const TEST_PEM: &str = "-----BEGIN PRIVATE KEY-----\nMIIEvgIBADANBgkqhkiG9w0BAQEFAASCBKgwggSkAgEAAoIBAQC24Paz6LvQoJKh\ngRQ0Rlp74EHlwYamR89hsJEuZndTTeYIwdH6FzZ9GbmY7sR/WWnCOYSZ2kJoMYAE\near8wveB0NJ524IGEWp4w9Oo3J8DAykrkEaMwSC43JcWxw+VahkcwQFT5zWD+5BX\nli689N52eX5Xj592EHLZtQRJAv7ymhvfHhbJf1ovc3rosxmn21PsYr6kSroYf82H\nu6WEUPYnAcDcET6cSLs3KQJD/tj0+a979UFOS7JnQxs6kG83eBSh8JlzujXnbEs3\nR60S583rRz5sZ5f2mZpGvyI6xjINJbK+dD4lDi9s2hQ/O27Ejx69oe5wzLQ/fqCV\n1NCxDg5tAgMBAAECggEABxUadiMPhlfNo0kT3qa8htsgxN80PIN/8HqC04n0Lur6\nUMEBhYlkGr9bYiTvFw0qrMhcTmFhnIDm7RAcMzVGxMWGUoynJ16BzIMC/bbA8WrW\n1kEnEPjtcD4ExkT3zB4jh6r23EhnmMCuQ/dvlcb4SEd8wTMxUQR35N60jNz7ltVt\nragOpMDTC/oq6UClQy3vVwNPpO3pJLaNUceHYtEW8fNLFBkNbW5jwL/c3Ok/wpTC\nOjKVmr2BZS2Pwv1u8e6bPrS2Nes9Skz+vv3z5M6JZlFg6LTsICVftoIYsQEtEhaJ\nD7njDz1MP9TeXr0z+qpJcmke+6K/NTX17XzKjSGgAQKBgQD0UBYIVhodCu+hX9tf\nsuZuuZ2/T5GWe+KrocU9684IjsVKythds4m17hBn8ajGgJ/uYuBhPY/M/DqnFca9\n1FGrHd1HzvdVps2NrZ5AdOUtaWsWNXmMXCcr+57eTAzY3myGOkwWU8U7KKNBaJRZ\nIIeZQp7/AaTQAVF6rHShGNqgAQKBgQC/oIqJAJLxGEFbu2/TunPjkIYTicnmfAG7\naandv2nhDu/YE1gK9mXjoAdeeTmAhania8Q/Fow5eCZOlWp51V9uwSk9bJGIWq5r\ngN3cD+I+62+fMx9Z0xCqkkEIxjco2+umP7nmU9mxxqTctlXZv9/e6OMSujNHmyn3\nH+VFezfubQKBgQCVTA96vqssjk9LzVkwzRGWHmXwz/4G+OPWwH/ZTC1W+3BDOVwp\nPprsC3QJIRtjWpzhP5kgs08aFBT/oAYYYRQbPp/HzwlEVS+N4cgwWX7nVmFza/BA\nPtxNO3GlJNJBAQNOr3dpuX1wnm/Ne8wT/xX+KUEiUm3WEsgo8BRBkf+gAQKBgEZ/\nGzgXm/dSQwkqRZOQ7n1zd7/MWxiN2l1GHBXWC2+efSHyy9sMlqNNBij9U+gyRDNm\nDgZflyq1RvJ2CXvUwY0PRsqwHEIbijtGZ1hEB6m6F5Br0EbNXT5DG+XMdhJ0BZdd\nrlhL1LSQLap88cxvyD5LUu5aze6z6JZfh4suL39pAoGBAJeWILXZvyl7yzgxl46L\nPlRmFX1fVJjRwClMumQ/tmzBxylvdvE8CWK8GHi+jmWwjlwNKxi13cxcU5LGczBH\nw9WD2lxSKu+hgBlZsvD5tUJKrMRpAXqnZBHp1cVgEBA0x3c73vZmDk97et22dapD\nBC9ucur1bEuZx4wNnWPXsIpW\n-----END PRIVATE KEY-----";

const MOCK_SCRIPT: &str = r#"
import base64, json, subprocess, sys, time
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import parse_qs
PORT = int(sys.argv[1]); PEM = sys.argv[2]; NONCE_FILE = sys.argv[3]
N = "__TEST_N__"; E = "__TEST_E__"; ISSUER = f"http://127.0.0.1:{PORT}"
def b64u(b): return base64.urlsafe_b64encode(b).rstrip(b"=").decode()
class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def _json(self, obj):
        body = json.dumps(obj).encode()
        self.send_response(200); self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body)
    def do_GET(self):
        if self.path == "/.well-known/openid-configuration":
            self._json({"issuer": ISSUER, "authorization_endpoint": f"{ISSUER}/authorize", "token_endpoint": f"{ISSUER}/token", "jwks_uri": f"{ISSUER}/jwks"})
        elif self.path == "/jwks":
            self._json({"keys": [{"kid": "test-1", "kty": "RSA", "n": N, "e": E}]})
        else:
            self.send_response(404); self.end_headers()
    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        raw = self.rfile.read(length).decode()
        form = {k: v[0] for k, v in parse_qs(raw).items()}
        assert form.get("grant_type") == "authorization_code", form
        assert form.get("code") == "test-code", form
        assert form.get("code_verifier"), "missing code_verifier"
        with open(NONCE_FILE, encoding="utf-8") as f: nonce = f.read().strip()
        header = {"alg": "RS256", "typ": "JWT", "kid": "test-1"}
        payload = {"sub": "sso-user-1", "email": "sso@example.com", "email_verified": True, "name": "SSO User", "iss": ISSUER, "aud": "test-client", "exp": int(time.time()) + 3600, "nonce": nonce}
        signing = b64u(json.dumps(header, separators=(",", ":")).encode()) + "." + b64u(json.dumps(payload, separators=(",", ":")).encode())
        sig = subprocess.run(["openssl", "dgst", "-sha256", "-sign", PEM], input=signing.encode(), capture_output=True, check=True).stdout
        self._json({"id_token": signing + "." + b64u(sig), "access_token": "at", "token_type": "Bearer"})
HTTPServer(("127.0.0.1", PORT), H).serve_forever()
"#;

struct MockIdp {
    child: Child,
    nonce_file: std::path::PathBuf,
    issuer: String,
}

fn start_mock_idp() -> MockIdp {
    let dir = std::env::temp_dir().join(format!("zcadmin-oidc-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&dir).expect("mock dir");
    let pem_path = dir.join("key.pem");
    let script_path = dir.join("mock_idp.py");
    let nonce_file = dir.join("nonce.txt");
    std::fs::write(&pem_path, TEST_PEM).expect("write pem");
    let script = MOCK_SCRIPT
        .replace("__TEST_N__", TEST_N)
        .replace("__TEST_E__", TEST_E);
    std::fs::File::create(&script_path)
        .expect("script")
        .write_all(script.as_bytes())
        .expect("write script");
    std::fs::write(&nonce_file, "").expect("nonce file");
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind probe");
        listener.local_addr().expect("addr").port()
    };
    let child = Command::new("python")
        .arg(&script_path)
        .arg(port.to_string())
        .arg(&pem_path)
        .arg(&nonce_file)
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("spawn python mock idp (需要 PATH 有 python)");
    // 等待监听就绪
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "mock idp 未就绪");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    MockIdp {
        child,
        nonce_file,
        issuer: format!("http://127.0.0.1:{port}"),
    }
}

async fn call(
    router: &axum::Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value, Option<String>) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "localhost");
    if let Some(c) = cookie {
        builder = builder.header(header::COOKIE, c);
    }
    let req = match body {
        Some(v) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(v.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };
    let resp = router.clone().oneshot(req).await.expect("request");
    let status = resp.status();
    let set_cookie = resp
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        set_cookie,
    )
}

async fn login_cookie(router: &axum::Router) -> String {
    let (_, _, cookie) = call(
        router,
        "POST",
        "/api/auth/login",
        None,
        Some(json!({ "username": "admin", "password": "admin123456", "tenant": "default" })),
    )
    .await;
    cookie
        .and_then(|c| c.split(';').next().map(str::to_string))
        .expect("admin cookie")
}

fn query_param(url: &str, key: &str) -> String {
    let query = url.split('?').nth(1).unwrap_or("");
    for pair in query.split('&') {
        let mut it = pair.splitn(2, '=');
        if it.next() == Some(key) {
            return it.next().unwrap_or_default().to_string();
        }
    }
    String::new()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "需要真实 PostgreSQL（DATABASE_URL，专用测试库）、python 与 openssl"]
async fn oidc_login_jit_and_reuse() {
    let mut mock = start_mock_idp();
    let issuer = mock.issuer.clone();

    let url = std::env::var("DATABASE_URL").expect("必须设置 DATABASE_URL");
    std::env::set_var("DATABASE_URL", url);
    let config = kernel::config::Config::load("config/default.toml").expect("config");
    let app = kernel::app::build(config).await.expect("build app");
    let router = &app.router;
    let admin = login_cookie(router).await;

    let (s, created, _) = call(
        router,
        "POST",
        "/api/system/oidc-providers",
        Some(&admin),
        Some(json!({
            "name": "Test IdP",
            "issuer": issuer,
            "clientId": "test-client",
            "clientSecret": "test-secret",
            "enabled": true,
            "jitProvision": true
        })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{created}");
    let provider_id = created["data"]["id"]
        .as_str()
        .expect("provider id")
        .to_string();
    assert_eq!(created["data"]["hasSecret"], true);
    assert!(!created.to_string().contains("test-secret"));

    let mut first_user_id: Option<String> = None;
    for round in 0..2 {
        let (s, body, _) = call(
            router,
            "GET",
            "/api/auth/oidc/login-url?tenant=default",
            None,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{body}");
        let auth_url = body["data"]["authorizationUrl"]
            .as_str()
            .expect("auth url")
            .to_string();
        let state = query_param(&auth_url, "state");
        let nonce = query_param(&auth_url, "nonce");
        assert!(!state.is_empty() && !nonce.is_empty());
        assert!(!query_param(&auth_url, "code_challenge").is_empty());
        std::fs::write(&mock.nonce_file, &nonce).expect("write nonce");

        let (s, _, cookie) = call(
            router,
            "GET",
            &format!("/api/auth/oidc/callback?code=test-code&state={state}"),
            None,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::SEE_OTHER, "callback round {round}");
        let cookie = cookie
            .expect("session cookie")
            .split(';')
            .next()
            .unwrap()
            .to_string();
        let (s, me, _) = call(router, "GET", "/api/auth/me", Some(&cookie), None).await;
        assert_eq!(s, StatusCode::OK, "{me}");
        let uid = me["data"]["username"]
            .as_str()
            .expect("me username")
            .to_string();
        match &first_user_id {
            None => first_user_id = Some(uid),
            Some(prev) => assert_eq!(&uid, prev, "第二次登录应复用同一用户"),
        }
    }
    assert!(first_user_id.is_some());

    // state 一次性：重放同一 state 的回调应跳回登录错误页
    let (s, body, _) = call(
        router,
        "GET",
        "/api/auth/oidc/login-url?tenant=default",
        None,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let auth_url = body["data"]["authorizationUrl"]
        .as_str()
        .unwrap()
        .to_string();
    let state = query_param(&auth_url, "state");
    std::fs::write(&mock.nonce_file, query_param(&auth_url, "nonce")).expect("write nonce");
    let (s, _, _) = call(
        router,
        "GET",
        &format!("/api/auth/oidc/callback?code=test-code&state={state}"),
        None,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let req = Request::builder()
        .method("GET")
        .uri(format!(
            "/api/auth/oidc/callback?code=test-code&state={state}"
        ))
        .header(header::HOST, "localhost")
        .body(Body::empty())
        .unwrap();
    let resp = router.clone().oneshot(req).await.expect("replay");
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    let loc = resp
        .headers()
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(loc.contains("oidcError=1"), "重放应跳错误页: {loc}");

    // 停用提供方后 login-url 不再可用
    let (s, _, _) = call(
        router,
        "DELETE",
        &format!("/api/system/oidc-providers/{provider_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = call(
        router,
        "GET",
        "/api/auth/oidc/login-url?tenant=default",
        None,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let _ = mock.child.kill();
}
