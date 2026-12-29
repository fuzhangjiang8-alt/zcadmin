//! 单聊数据模型。持久化密文和对外明文分离，不让客户端指定发送者。
use chrono::{DateTime, Utc};
use kernel::prelude::*;
use utoipa::ToSchema;

/// 会话与联系人分页，每页 20 人。
#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub(super) struct ImFilter {
    /// 页码，从 1 起。
    pub page: Option<i32>,
    /// 按显示名或账号搜索，最多 64 字。
    pub q: Option<String>,
    /// 为真时查找数据范围内的在职联系人，否则只显示本人会话。
    pub directory: Option<bool>,
    /// 仅返回有未读消息的会话，不可用于通讯录。
    pub unread_only: Option<bool>,
}

/// 本人联系人或会话，不返回其他人的联系方式。
#[derive(Serialize, sqlx::FromRow, ToSchema)]
pub(super) struct ImPeer {
    /// 对方用户 ID。
    pub id: Uuid,
    /// 显示名。
    pub name: String,
    /// 登录名，用于区分重名账号。
    pub username: String,
    /// 对方账号是否正常。
    pub active: bool,
    /// 对方发给本人的未读条数。
    pub unread: i64,
    /// 最近一条消息时间。
    pub last_at: Option<DateTime<Utc>>,
}

/// 固定大小的分页结果。
#[derive(Serialize, ToSchema)]
pub(super) struct ImPeers {
    /// 本页记录。
    pub items: Vec<ImPeer>,
    /// 是否还有下一页。
    pub has_next: bool,
}

/// 历史向前翻页。
#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub(super) struct ImCursor {
    /// 上一页最早消息的序号，不含该条。
    pub before: Option<i64>,
}

/// 文本消息请求。
#[derive(Deserialize, ToSchema)]
pub(super) struct SendDirect {
    /// 客户端一次发送的唯一标识，重试不变。
    pub client_id: Uuid,
    /// 文本正文，去除首尾空白后 1～2000 字。
    pub body: String,
}

/// 只标记实际展示的消息。
#[derive(Deserialize, ToSchema)]
pub(super) struct MarkDirectRead {
    /// 本页收到的消息 ID，1～30 条。
    pub ids: Vec<Uuid>,
}

/// 单聊消息，按服务端序号排序。
#[derive(Serialize, ToSchema)]
pub(super) struct DirectMessage {
    /// 消息 ID。
    pub id: Uuid,
    /// 服务端序号，作为翻页游标。
    pub seq: i64,
    /// 是否本人所发。
    pub mine: bool,
    /// 纯文本正文，已撤回则为空。
    pub body: String,
    /// 服务端发送时间。
    pub created_at: DateTime<Utc>,
    /// 接收方首次确认时间。
    pub read_at: Option<DateTime<Utc>>,
    /// 首次撤回时间。
    pub recalled_at: Option<DateTime<Utc>>,
}

/// 固定大小的分页结果。
#[derive(Serialize, ToSchema)]
pub(super) struct DirectHistory {
    /// 本页记录。
    pub items: Vec<DirectMessage>,
    /// 是否还有下一页。
    pub has_next: bool,
}

/// 仅供服务层解密，禁止直接作为 HTTP 响应。
#[derive(sqlx::FromRow)]
pub(super) struct Stored {
    /// 消息 ID。
    pub id: Uuid,
    /// 服务端序号。
    pub seq: i64,
    /// 发送人。
    pub created_by: Uuid,
    /// 接收人。
    pub recipient_id: Uuid,
    /// 加密正文。
    pub body_enc: String,
    /// 发送时间。
    pub created_at: DateTime<Utc>,
    /// 首次确认时间。
    pub read_at: Option<DateTime<Utc>>,
    /// 首次撤回时间。
    pub recalled_at: Option<DateTime<Utc>>,
}
