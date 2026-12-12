//! 机密字段加密真库回归（ADR-0010 / S1）：
//! 1. 通过 HTTP 保存 Webhook 密钥后，库中是密文（`v{n}:`），明文不出现；
//! 2. 遗留明文行会被回填任务就地重加密，且重复执行幂等；
//! 3. 密文被搬到别的租户/行后无法使用（AAD 绑定）；
//! 4. 主密钥轮换后旧密文仍可读，并被重加密为新版本。
//!
//! 每个 sqlx 用例使用独立数据库。

use kernel::crypto::Crypto;
use kernel::secret_field::{aad, looks_sealed, open_value};
use sqlx::{migrate::Migrator, PgPool};
use uuid::Uuid;

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");
const KEY_A: &str = "QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUE=";
const KEY_B: &str = "QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI=";

async fn prepare(pool: &PgPool) -> Uuid {
    kernel::db::ensure_schema(pool, "sys")
        .await
        .expect("schema");
    kernel::db::run_migrations(pool, "sys", &MIGRATOR)
        .await
        .expect("migrate");
    let tenant = Uuid::now_v7();
    sqlx::query("INSERT INTO sys.sys_tenant (id, code, name) VALUES ($1, 'enc-test', 'enc test')")
        .bind(tenant)
        .execute(pool)
        .await
        .expect("tenant");
    tenant
}

/// 在租户上下文里写入一条 webhook 配置（可选明文/密文）。
async fn put_secret(pool: &PgPool, tenant: Uuid, value: &str) {
    let mut tx = kernel::tenant::TenantTx::begin_tenant(pool, tenant)
        .await
        .expect("tx");
    sqlx::query(
        "INSERT INTO sys.sys_audit_webhook (tenant_id, url, secret, enabled) VALUES ($1, 'https://example.com/h', $2, false)
         ON CONFLICT (tenant_id) DO UPDATE SET secret = EXCLUDED.secret",
    )
    .bind(tenant)
    .bind(value)
    .execute(&mut *tx)
    .await
    .expect("put");
    tx.commit().await.expect("commit");
}

async fn read_secret(pool: &PgPool, tenant: Uuid) -> String {
    let mut tx = kernel::tenant::TenantTx::begin_tenant(pool, tenant)
        .await
        .expect("tx");
    let v: String =
        sqlx::query_scalar("SELECT secret FROM sys.sys_audit_webhook WHERE tenant_id = $1")
            .bind(tenant)
            .fetch_one(&mut *tx)
            .await
            .expect("read");
    tx.commit().await.expect("commit");
    v
}

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 及创建测试数据库权限"]
async fn legacy_plaintext_is_rewrapped_and_idempotent(pool: PgPool) {
    let tenant = prepare(&pool).await;
    put_secret(&pool, tenant, "legacy-plain-secret").await;
    let crypto = Crypto::from_config(Some(&format!("1:{KEY_A}"))).unwrap();

    let s1 = kernel::secret_rewrap::rewrap_all(&pool, &crypto)
        .await
        .expect("rewrap");
    assert_eq!(s1.rewrapped, 1, "{s1:?}");
    let stored = read_secret(&pool, tenant).await;
    assert!(looks_sealed(&stored), "库中应为密文: {stored}");
    assert!(!stored.contains("legacy-plain-secret"), "明文不得残留");
    let a = aad(tenant, "sys_audit_webhook.secret", tenant);
    assert_eq!(
        open_value(&crypto, &stored, &a).unwrap(),
        "legacy-plain-secret"
    );

    let s2 = kernel::secret_rewrap::rewrap_all(&pool, &crypto)
        .await
        .expect("rewrap2");
    assert_eq!((s2.rewrapped, s2.failed), (0, 0), "幂等: {s2:?}");
    assert_eq!(read_secret(&pool, tenant).await, stored, "第二次不应改写");
}

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 及创建测试数据库权限"]
async fn key_rotation_reencrypts_old_ciphertext(pool: PgPool) {
    let tenant = prepare(&pool).await;
    let v1 = Crypto::from_config(Some(&format!("1:{KEY_A}"))).unwrap();
    put_secret(&pool, tenant, "rotate-me").await;
    kernel::secret_rewrap::rewrap_all(&pool, &v1)
        .await
        .expect("v1");
    assert!(read_secret(&pool, tenant).await.starts_with("v1:"));

    let v2 = Crypto::from_config(Some(&format!("2:{KEY_B},1:{KEY_A}"))).unwrap();
    let s = kernel::secret_rewrap::rewrap_all(&pool, &v2)
        .await
        .expect("v2");
    assert_eq!(s.rewrapped, 1, "{s:?}");
    let stored = read_secret(&pool, tenant).await;
    assert!(stored.starts_with("v2:"), "{stored}");
    let a = aad(tenant, "sys_audit_webhook.secret", tenant);
    assert_eq!(open_value(&v2, &stored, &a).unwrap(), "rotate-me");
}

#[sqlx::test(migrations = false)]
#[ignore = "需要 PostgreSQL 及创建测试数据库权限"]
async fn ciphertext_cannot_be_reused_in_another_tenant(pool: PgPool) {
    let t1 = prepare(&pool).await;
    let t2 = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO sys.sys_tenant (id, code, name) VALUES ($1, 'enc-test-2', 'enc test 2')",
    )
    .bind(t2)
    .execute(&pool)
    .await
    .expect("tenant2");
    let crypto = Crypto::from_config(Some(&format!("1:{KEY_A}"))).unwrap();
    put_secret(&pool, t1, "tenant-one-secret").await;
    kernel::secret_rewrap::rewrap_all(&pool, &crypto)
        .await
        .expect("rewrap");
    let stolen = read_secret(&pool, t1).await;

    // 攻击者（或脏数据）把 t1 的密文复制到 t2：必须无法解开，也不能被当成明文使用
    put_secret(&pool, t2, &stolen).await;
    let a2 = aad(t2, "sys_audit_webhook.secret", t2);
    assert!(open_value(&crypto, &stolen, &a2).is_err());

    // 回填任务遇到无法解开的行：记为 failed 并保持原样，不得破坏、不得中止
    let s = kernel::secret_rewrap::rewrap_all(&pool, &crypto)
        .await
        .expect("rewrap2");
    assert_eq!(s.failed, 1, "{s:?}");
    assert_eq!(read_secret(&pool, t2).await, stolen);
}
