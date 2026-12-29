//! 使用专用测试库验证写入端与操作人归属，历史记录和幂等请求不能混淆来源。
use super::{call, call_from, login, prepare};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

const MOBILE: &str = "ZcMobile/1 (Android)";
const DESKTOP: &str = "ZcDesktop/1 (Windows)";
const WEB: &str = "Mozilla/5.0 Chrome/120.0";

/// 录入、重放、确认来自不同端，检查资源精确筛选、权限和租户边界。
#[sqlx::test(migrations = false)]
#[ignore = "需要专用 PG 测试库和建库权限"]
async fn reading_origin(pool: PgPool) {
    let (state, r, tenant, other) = prepare(&pool).await;
    let audit = kernel::system::routes().with_state(state.clone());
    let a = login(&state, tenant, Uuid::now_v7(), "all", &["iot:*"]).await;
    let b = login(&state, tenant, Uuid::now_v7(), "all", &["*"]).await;
    let outside = login(&state, other, Uuid::now_v7(), "all", &["*"]).await;
    let payload =
        json!({"code":"probe","name":"仓库","metric":"温度","unit":"°C","upper_limit":80});
    let id = call_from(&r, &a, "/iot/devices", payload, 200, DESKTOP).await;
    let device = format!("/iot/devices/{}", id.as_str().unwrap());
    let path = format!("{device}/readings");
    let sample = json!({"request_id":Uuid::now_v7(),"value":82});
    let x = call_from(&r, &a, &path, sample.clone(), 200, MOBILE).await;
    assert_eq!(call_from(&r, &a, &path, sample, 200, WEB).await, x);
    let reading = x.as_str().unwrap();
    let ack = format!("{device}/alarms/{reading}/ack");
    call_from(&r, &b, &ack, json!({}), 200, WEB).await;
    let logs = format!("/audit-logs?resourceType=iot_reading&resourceId={reading}");
    call(&audit, &a, &logs, Value::Null, 403).await;
    assert_eq!(
        call(&audit, &outside, &logs, Value::Null, 200).await["page"]["total"],
        0
    );
    assert_eq!(
        call(&audit, &b, &logs, Value::Null, 200).await["page"]["total"],
        2
    );
    for (origin, action) in [("mobile", "iot.reading.add"), ("browser", "iot.alarm.ack")] {
        let q = format!("{logs}&requestOrigin={origin}");
        let result = call(&audit, &b, &q, Value::Null, 200).await;
        assert_eq!(result["page"]["total"], 1);
        let row = &result["data"][0];
        assert_eq!(row["action"], action);
        assert_eq!(row["resourceId"], reading);
        assert!(row["userAgent"].is_null());
        assert_eq!(row["detail"], json!({"requestOrigin":origin}));
    }
    call(
        &audit,
        &b,
        "/audit-logs?requestOrigin=bad",
        Value::Null,
        422,
    )
    .await;
}

/// 审计摘要只含来源，不带消息、联系人等业务内容。
#[sqlx::test(migrations = false)]
#[ignore = "需要专用 PG 测试库和建库权限"]
async fn message_origin(pool: PgPool) {
    let (state, r, tenant, _) = prepare(&pool).await;
    let audit = kernel::system::routes().with_state(state.clone());
    let a = login(&state, tenant, Uuid::now_v7(), "all", &["*"]).await;
    let peer = Uuid::now_v7();
    login(&state, tenant, peer, "all", &["im:*"]).await;
    let path = format!("/im/peers/{peer}/messages");
    let msg = json!({"client_id":Uuid::now_v7(),"body":"不进入审计"});
    let id = call_from(&r, &a, &path, msg, 200, DESKTOP).await;
    let id = id.as_str().unwrap();
    call_from(
        &r,
        &a,
        &format!("/im/messages/{id}/recall"),
        json!({}),
        200,
        MOBILE,
    )
    .await;
    let logs = format!("/audit-logs?resourceType=im_message&resourceId={id}");
    let result = call(&audit, &a, &logs, Value::Null, 200).await;
    assert_eq!(result["page"]["total"], 2);
    for row in result["data"].as_array().unwrap() {
        let expected = match row["action"].as_str().unwrap() {
            "im.message.send" => "desktop",
            "im.message.recall" => "mobile",
            action => panic!("意外的消息动作 {action}"),
        };
        assert_eq!(row["detail"], json!({"requestOrigin":expected}));
    }
}
