//! 单聊正文只接受平台密文，绑定租户、消息及双方账号；注册存量数据密钥轮换。
use crate::model::Stored;
use kernel::crypto::Crypto;
use kernel::prelude::*;
use kernel::secret_rewrap::{needs_rewrap, RewrapFuture, RewrapStats, SecretRewrapRegistration};

// 同一密文不能移动到别的用户、租户或记录。
fn aad(tenant: Uuid, id: Uuid, sender: Uuid, recipient: Uuid) -> String {
    kernel::secret_field::aad(
        tenant,
        "im.direct_message.body_enc",
        format!("{id}:{sender}:{recipient}"),
    )
}

/// 返回绑定双方的正文密文，失败不写入任何明文。
pub(super) fn seal(
    c: &Crypto,
    u: &CurrentUser,
    peer: Uuid,
    id: Uuid,
    body: &str,
) -> AppResult<String> {
    Ok(c.seal_str(body, &aad(u.tenant_id, id, u.user_id, peer))
        .map_err(anyhow::Error::from)?)
}

/// 对已授权的行解密；密钥缺失或校验失败时终止请求。
pub(super) fn open(c: &Crypto, tenant: Uuid, m: &Stored) -> AppResult<String> {
    Ok(c.open_str(
        &m.body_enc,
        &aad(tenant, m.id, m.created_by, m.recipient_id),
    )
    .map_err(anyhow::Error::from)?)
}

// 禁用插件仍处理存量数据；未安装表时不阻塞其他域。按序号分批提交，写入时核对旧密文。
fn rotate<'a>(pool: &'a PgPool, c: &'a Crypto, tenant: Uuid) -> RewrapFuture<'a> {
    Box::pin(async move {
        let mut stats = RewrapStats::default();
        if !sqlx::query_scalar::<_, bool>("SELECT to_regclass('im.direct_message') IS NOT NULL")
            .fetch_one(pool)
            .await?
        {
            return Ok(stats);
        }
        let mut cursor = 0_i64;
        loop {
            let mut tx = TenantTx::begin_tenant(pool, tenant).await?;
            let rows = sqlx::query_as::<_, Stored>(
                "SELECT id,seq,created_by,recipient_id,body_enc,created_at,read_at,recalled_at
              FROM im.direct_message WHERE tenant_id=$1 AND seq>$2 ORDER BY seq LIMIT 100",
            )
            .bind(tenant)
            .bind(cursor)
            .fetch_all(&mut *tx)
            .await?;
            for m in &rows {
                cursor = m.seq;
                if !needs_rewrap(c, &m.body_enc) {
                    stats.skipped += 1;
                    continue;
                }
                let binding = aad(tenant, m.id, m.created_by, m.recipient_id);
                let Ok(next) = c
                    .open_str(&m.body_enc, &binding)
                    .and_then(|plain| c.seal_str(&plain, &binding))
                else {
                    stats.failed += 1;
                    continue;
                };
                let n = sqlx::query(
                    "UPDATE im.direct_message SET body_enc=$1,version=version+1
                    WHERE tenant_id=$2 AND id=$3 AND body_enc=$4",
                )
                .bind(next)
                .bind(tenant)
                .bind(m.id)
                .bind(&m.body_enc)
                .execute(&mut *tx)
                .await?
                .rows_affected();
                stats.rewrapped += n;
                stats.skipped += 1 - n;
            }
            tx.commit().await?;
            if rows.len() < 100 {
                return Ok(stats);
            }
        }
    })
}

inventory::submit! {SecretRewrapRegistration{name:"im.direct_message",run_tenant:rotate}}

#[cfg(test)]
mod tests {
    use super::*;

    // 即使能取得密文，替换接收人或交换收发双方也不能读取正文。
    #[test]
    fn direct_message_is_bound_to_both_participants() {
        let c = Crypto::from_config(None).expect("test crypto");
        let (tenant, id, a, b) = (
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
        );
        let sealed = c.seal_str("测试消息", &aad(tenant, id, a, b)).unwrap();
        let mut row = Stored {
            id,
            seq: 1,
            created_by: a,
            recipient_id: b,
            body_enc: sealed,
            created_at: chrono::Utc::now(),
            read_at: None,
            recalled_at: None,
        };
        assert_eq!(open(&c, tenant, &row).unwrap(), "测试消息");
        assert!(open(&c, Uuid::now_v7(), &row).is_err());
        row.recipient_id = Uuid::now_v7();
        assert!(open(&c, tenant, &row).is_err());
        row.created_by = b;
        row.recipient_id = a;
        assert!(open(&c, tenant, &row).is_err());
    }
}
