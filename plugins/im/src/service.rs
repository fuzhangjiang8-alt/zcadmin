//! 站内单聊：只解密参与者消息；发送防重和已读确认均在租户事务中执行。
use crate::cipher;
use crate::{model::*, repository as repo};
use kernel::crypto::Crypto;
use kernel::{audit::RequestOrigin, prelude::*};

/// 分页返回最近会话或联系人，限制搜索与分页开销。
pub(super) async fn peers(mut tx: TenantTx, u: &CurrentUser, q: ImFilter) -> AppResult<ImPeers> {
    if q.directory == Some(true) && q.unread_only == Some(true) {
        return Err(AppError::Validation("通讯录不支持未读筛选".into()));
    }
    let page = q.page.unwrap_or(1);
    if !(1..=5000).contains(&page) || q.q.as_ref().is_some_and(|s| s.chars().count() > 64) {
        return Err(AppError::Validation("无效页码或搜索词".into()));
    }
    let page_size =
        kernel::config_catalog::get_i64(&mut tx, u.tenant_id, "im.peer.page_size", 20, 1, 100)
            .await?;
    let mut items =
        repo::peers(&mut tx, u, &q, (page - 1) * page_size as i32, page_size + 1).await?;
    tx.commit().await?;
    let has_next = items.len() as i64 > page_size;
    items.truncate(page_size as usize);
    Ok(ImPeers { items, has_next })
}

/// 返回本页消息（从旧到新）；历史查询不自动把未展示的消息设为已读。
pub(super) async fn history(
    mut tx: TenantTx,
    u: &CurrentUser,
    peer: Uuid,
    q: ImCursor,
    c: &Crypto,
) -> AppResult<DirectHistory> {
    let before = q.before.unwrap_or(i64::MAX);
    if before <= 0 {
        return Err(AppError::Validation("无效历史游标".into()));
    }
    repo::check_peer(&mut tx, u, peer, false).await?;
    let page_size =
        kernel::config_catalog::get_i64(&mut tx, u.tenant_id, "im.message.page_size", 30, 1, 100)
            .await?;
    let mut rows = repo::history(&mut tx, u, peer, before, page_size + 1).await?;
    tx.commit().await?;
    let has_next = rows.len() as i64 > page_size;
    rows.truncate(page_size as usize);
    let mut items = Vec::with_capacity(rows.len());
    for m in rows.into_iter().rev() {
        items.push(DirectMessage {
            id: m.id,
            seq: m.seq,
            mine: m.created_by == u.user_id,
            body: if m.recalled_at.is_some() {
                String::new()
            } else {
                cipher::open(c, u.tenant_id, &m)?
            },
            recalled_at: m.recalled_at,
            created_at: m.created_at,
            read_at: m.read_at,
        });
    }
    Ok(DirectHistory { items, has_next })
}

// 只接受非空文本；HTML 在前端按纯文本展示。
fn text(raw: &str) -> AppResult<&str> {
    let body = raw.trim();
    if body.is_empty() || body.chars().count() > 2000 || body.contains('\0') {
        return Err(AppError::Validation("消息正文须为 1～2000 字".into()));
    }
    Ok(body)
}

/// 首次发送返回新 ID；同号相同内容和对象返回旧 ID，冲突时不覆盖旧消息。
pub(super) async fn send(
    mut tx: TenantTx,
    u: &CurrentUser,
    origin: RequestOrigin,
    peer: Uuid,
    input: SendDirect,
    state: &AppState,
) -> AppResult<Uuid> {
    let c = &state.crypto;
    let body = text(&input.body)?;
    repo::check_peer(&mut tx, u, peer, true).await?;
    let id = Uuid::now_v7();
    let sealed = cipher::seal(c, u, peer, id, body)?;
    let saved = match repo::insert(&mut tx, u, peer, input.client_id, id, &sealed).await? {
        None => id,
        Some(old) if old.recipient_id == peer && cipher::open(c, u.tenant_id, &old)? == body => {
            old.id
        }
        Some(_) => return Err(AppError::Conflict("消息请求号已使用".into())),
    };
    tx.commit().await?;
    // 重试不重复记账；日志仅增加请求来源，不记录明文、密文和对方身份。
    if saved == id {
        kernel::audit::record_user(
            &state.db,
            u,
            "im.message.send",
            "im_message",
            Some(&id.to_string()),
            Some(origin.detail()),
        )
        .await;
    }
    Ok(saved)
}

/// 仅确认指定消息，轮询途中收到的新消息继续保持未读。
pub(super) async fn mark(
    mut tx: TenantTx,
    u: &CurrentUser,
    peer: Uuid,
    input: MarkDirectRead,
) -> AppResult<()> {
    if !(1..=30).contains(&input.ids.len()) {
        return Err(AppError::Validation("每次确认 1～30 条消息".into()));
    }
    repo::check_peer(&mut tx, u, peer, false).await?;
    repo::mark(&mut tx, u, peer, &input.ids).await?;
    tx.commit().await?;
    Ok(())
}

/// 提交撤回事务后仅对首次成功记录消息 ID，不携带正文。
pub(super) async fn recall(
    mut tx: TenantTx,
    u: &CurrentUser,
    origin: RequestOrigin,
    id: Uuid,
    state: &AppState,
) -> AppResult<()> {
    let changed = repo::recall(&mut tx, u, id).await?;
    tx.commit().await?;
    if changed {
        kernel::audit::record_user(
            &state.db,
            u,
            "im.message.recall",
            "im_message",
            Some(&id.to_string()),
            Some(origin.detail()),
        )
        .await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_bounds() {
        assert!(text(" \n").is_err());
        assert!(text(&"字".repeat(2000)).is_ok());
        assert!(text(&"字".repeat(2001)).is_err());
    }
}
