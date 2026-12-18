//! 导出语法、批次完整性与并发修改快照回归；真库用例由 sqlx 创建隔离库。
use super::*;
use futures_util::StreamExt;

/// 无表无文件时也应输出完整合法 JSON（验证 tables/files 衔接与括号闭合）。
#[tokio::test]
async fn empty_export_stream_is_valid_json() -> anyhow::Result<()> {
    let storage: std::sync::Arc<dyn crate::storage::StorageBackend> = std::sync::Arc::new(
        crate::storage::LocalStorage::new(std::env::temp_dir().join("zcadmin-export-test")),
    );
    let crypto = crate::crypto::Crypto::from_config(None)?;
    let counts = std::collections::BTreeMap::new();
    let mut stream = Box::pin(build_stream(
        None,
        crypto,
        storage,
        Uuid::now_v7(),
        serde_json::json!({"id":"t"}),
        &counts,
        Vec::new(),
        "\"2026-12-16T00:00:00Z\"".to_string(),
    ));
    let mut out = Vec::new();
    while let Some(chunk) = stream.next().await {
        out.extend_from_slice(&chunk?);
    }
    let parsed: Value = serde_json::from_slice(&out)?;
    assert_eq!(parsed["format"], "zcadmin-tenant-export-v1");
    assert_eq!(parsed["tables"], json!({}));
    assert_eq!(parsed["files"], json!([]));
    Ok(())
}

/// 覆盖空表、跨批、脱敏以及预检后发生更新的情况。
#[sqlx::test(migrations = false)]
#[ignore = "需要可建库的测试 DATABASE_URL"]
async fn nonempty_snapshot(pool: sqlx::PgPool) -> anyhow::Result<()> {
    let tenant = Uuid::now_v7();
    sqlx::raw_sql("CREATE TABLE sample (tenant_id uuid, n int, password_hash text); CREATE TABLE empty_table (tenant_id uuid);
        CREATE SCHEMA sys;
        CREATE TABLE sys.sys_file (tenant_id uuid, name text, size_bytes bigint);").execute(&pool).await?;
    sqlx::query("INSERT INTO sample SELECT $1, n, 'omit' FROM generate_series(1,501) n")
        .bind(tenant)
        .execute(&pool)
        .await?;
    // 超限文件仅保留附件元信息，不读取物理存储。
    sqlx::query("INSERT INTO sys.sys_file VALUES ($1,'large',52428801)")
        .bind(tenant)
        .execute(&pool)
        .await?;
    let mut tx = TenantTx::export_snapshot(&pool, tenant).await?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM sample")
        .fetch_one(&mut *tx)
        .await?;
    sqlx::query("UPDATE sample SET n = 0")
        .execute(&pool)
        .await?;
    let counts = std::collections::BTreeMap::from([
        ("sample".to_owned(), count),
        ("empty_table".to_owned(), 0),
        ("sys.sys_file".to_owned(), 1),
    ]);
    let storage = std::sync::Arc::new(crate::storage::LocalStorage::new(std::env::temp_dir()));
    let mut stream = Box::pin(build_stream(
        Some(tx),
        crate::crypto::Crypto::from_config(None)?,
        storage,
        tenant,
        json!({}),
        &counts,
        counts.keys().cloned().collect(),
        "null".into(),
    ));
    let mut data = Vec::new();
    while let Some(chunk) = stream.next().await {
        data.extend_from_slice(&chunk?);
    }
    let result: Value = serde_json::from_slice(&data)?;
    let rows = result["tables"]["sample"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("缺少数据数组"))?;
    assert_eq!(rows.len(), 501);
    assert!(rows.iter().all(|row| row["password_hash"] == "***"));
    assert_eq!(
        rows.iter()
            .map(|row| row["n"].as_i64())
            .collect::<std::collections::BTreeSet<_>>(),
        (1..=501).map(Some).collect()
    );
    assert_eq!(result["tables"]["empty_table"], json!([]));
    assert_eq!(result["tableCounts"]["sample"], 501);
    assert_eq!(result["files"][0]["name"], "large");
    assert_eq!(result["files"][0]["contentOmitted"], true);
    Ok(())
}

/// 客户端在读取头部后断开，持有快照的连接应可重新获取且没有旧事务。
#[sqlx::test(migrations = false)]
#[ignore = "需要可建库的测试 DATABASE_URL"]
async fn cancelled_export(pool: sqlx::PgPool) -> anyhow::Result<()> {
    let single = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(std::time::Duration::from_secs(3))
        .connect_with((*pool.connect_options()).clone())
        .await?;
    let tenant = Uuid::now_v7();
    let tx = TenantTx::export_snapshot(&single, tenant).await?;
    let mut stream = Box::pin(build_stream(
        Some(tx),
        crate::crypto::Crypto::from_config(None)?,
        std::sync::Arc::new(crate::storage::LocalStorage::new(std::env::temp_dir())),
        tenant,
        json!({}),
        &Default::default(),
        vec![],
        "null".into(),
    ));
    assert!(matches!(stream.next().await, Some(Ok(_))));
    drop(stream);
    let read_only: String = sqlx::query_scalar("SHOW transaction_read_only")
        .fetch_one(&single)
        .await?;
    assert_eq!(read_only, "off");
    single.close().await;
    Ok(())
}
