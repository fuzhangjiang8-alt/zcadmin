//! 完整 Cookie 与应用凭据路径，限定临时数据库，检查同租户错误设备也不能领取。
use super::*;

/// 在专用租户创建带精确权限的设备身份，不写入固定凭据。
async fn credential(pool: &PgPool, t: Uuid, u: Uuid) -> String {
    let mut tx = TenantTx::begin_tenant(pool, t).await.unwrap();
    let role = Uuid::now_v7();
    sqlx::query("INSERT INTO sys.sys_role(id,tenant_id,code,name,data_scope) VALUES($1,$2,'test-board','test-board','self')")
        .bind(role).bind(t).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO sys.sys_user_role(user_id,role_id) VALUES($1,$2)")
        .bind(u)
        .bind(role)
        .execute(&mut *tx)
        .await
        .unwrap();
    let scopes = vec!["iot:device:list", "iot:device:sync"];
    for code in &scopes {
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO sys.sys_permission(id,plugin,code,name) VALUES($1,'iot',$2,$2)")
            .bind(id)
            .bind(code)
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("INSERT INTO sys.sys_role_permission(role_id,permission_id) VALUES($1,$2)")
            .bind(role)
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    let token = format!("zcapp.{t}.board-a.{}", Uuid::now_v7());
    sqlx::query("INSERT INTO sys.sys_app_credential(id,tenant_id,app_id,name,user_id,secret_hash,secret_enc,scopes,created_by)
     VALUES($1,$2,'board-a','fixture',$3,$4,'unused',$5,$3)").bind(Uuid::now_v7()).bind(t).bind(u)
        .bind(kernel::auth::hash_api_token(&token)).bind(scopes).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    token
}

/// 模拟设备同步请求，返回封装中的指令对象。
async fn pulse(router: &Router, token: &str, path: &str, p: Value, status: u16) -> Value {
    let req = Request::post(path)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(p.to_string()))
        .unwrap();
    let resp = router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), status);
    let bytes = to_bytes(resp.into_body(), 65536).await.unwrap();
    serde_json::from_slice::<Value>(&bytes).unwrap()["data"].clone()
}

#[sqlx::test(migrations = false)]
#[ignore = "需要独立 PostgreSQL 测试库和建库权限"]
async fn device_bound_commands(pool: PgPool) {
    let (state, r, t, other) = prepare(&pool).await;
    let u = Uuid::now_v7();
    let admin = login(&state, t, u, "self", &["iot:*"]).await;
    let viewer = login(&state, t, Uuid::now_v7(), "all", &["iot:device:list"]).await;
    let foreign = login(&state, other, Uuid::now_v7(), "all", &["iot:*"]).await;
    let token = credential(&pool, t, u).await;
    let form = |code: &str| json!({"code":code,"name":"board","metric":"free_sram","unit":"B","upper_limit":1048576});
    let id = call(&r, &admin, "/iot/devices", form("BOARD-A"), 200).await;
    let b = call(&r, &admin, "/iot/devices", form("BOARD-B"), 200).await;
    let base = format!("/iot/devices/{}", id.as_str().unwrap());
    let sync = format!("{base}/sync");
    let q = format!("{base}/commands");
    let console = format!("{base}/console");
    let p = json!({"board":"s3","firmware":"1.0","rssi":-66,"capabilities":["volume"]});
    let mut a = json!({"request_id":Uuid::now_v7(),"kind":"volume","argument":"30"});
    call(&r, &admin, &sync, p.clone(), 403).await;
    call(&r, &foreign, &console, Value::Null, 404).await;
    call(&r, &viewer, &q, a.clone(), 403).await;
    call(&r, &admin, &q, a.clone(), 409).await;
    pulse(
        &r,
        &token,
        &format!("/iot/devices/{}/sync", b.as_str().unwrap()),
        p.clone(),
        404,
    )
    .await;
    assert!(pulse(&r, &token, &sync, p.clone(), 200).await.is_null());
    let job = call(&r, &admin, &q, a.clone(), 200).await;
    assert_eq!(call(&r, &admin, &q, a.clone(), 200).await, job);
    a["argument"] = json!("60");
    call(&r, &admin, &q, a, 409).await;
    assert_eq!(pulse(&r, &token, &sync, p.clone(), 200).await["id"], job);
    assert!(pulse(&r, &token, &sync, p.clone(), 200).await.is_null());
    let mut reply = p;
    reply["receipt"] = json!({"id":job,"success":true,"result":"ok"});
    pulse(&r, &token, &sync, reply, 200).await;
    let view = call(&r, &viewer, &console, Value::Null, 200).await;
    assert_eq!(view["jobs"][0]["status"], "succeeded");
}
