//! iv/editor/iv_editor_session.cpp, iv_rich_message_serializer.cpp.
//! An editor owns its peer, topic, reply and account generation for the
//! whole life of the separate window, including asynchronous uploads.
use super::{
    Client, Event, EventSender, PeerRef, SqliteSession, attachments, forum, reply, saved,
    scheduled::{Date, Target},
};
use crate::text::entities::TextWithEntities;
use grammers_tl_types::{enums as e, functions::messages as f, types as t};

mod import;
mod page;
mod rich;
pub(crate) use page::{Block, BlockKind, Cell, File, List, Page, Table};
pub(crate) use rich::{Button, Destination, Field, Format, Span, byte};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Limits {
    pub enabled: bool,
    pub prompt: usize,
    pub length: usize,
    pub blocks: usize,
    pub cols: usize,
    pub depth: usize,
    pub media: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            enabled: true,
            prompt: 1024,
            length: 32768,
            blocks: 500,
            cols: 20,
            depth: 16,
            media: 50,
        }
    }
}
impl Limits {
    pub(super) fn config(data: &[e::JsonobjectValue]) -> Self {
        let mut limits = Self::default();
        for e::JsonobjectValue::JsonObjectValue(item) in data {
            if item.key == "rich_message_posting"
                && let e::Jsonvalue::JsonString(s) = &item.value
            {
                limits.enabled = matches!(s.value.as_str(), "premium" | "enabled");
            }
            let e::Jsonvalue::JsonNumber(n) = &item.value else {
                continue;
            };
            if !(0.0..=i32::MAX as f64).contains(&n.value) {
                continue;
            }
            let n = n.value as usize;
            match item.key.as_str() {
                "aicompose_tone_prompt_length_max" => limits.prompt = n,
                "rich_message_length_limit" => limits.length = n,
                "rich_message_max_blocks" => limits.blocks = n,
                "rich_message_max_table_cols" => limits.cols = n,
                "rich_message_max_depth" => limits.depth = n,
                "rich_message_max_media" => limits.media = n,
                _ => (),
            }
        }
        limits
    }
}
#[derive(Clone, Debug)]
pub(crate) struct Post {
    pub author: Option<super::channel_tools::send_as::Author>,
    pub topic: Option<i32>,
    pub direct: Option<(i64, e::InputPeer)>,
    pub reply_to: Option<i32>,
    pub details: Option<reply::Details>,
    pub edit: Option<i32>,
    pub queue: bool,
    pub date: Option<Date>,
    pub silent: bool,
    pub premium: bool,
    pub limits: Limits,
    pub restrictions: attachments::Restrictions,
    pub page: Page,
    pub plain: bool,
    pub random: i64,
}
#[derive(Clone, Debug)]
pub(crate) enum Operation {
    Post(Box<Post>),
    Generate {
        prompt: String,
        emojify: bool,
        language: Option<String>,
    },
}
pub(crate) enum ResultKind {
    Posted,
    Generated(Page),
}
pub(crate) type Outcome = Result<ResultKind, String>;
pub(crate) struct Request {
    pub target: Target,
    pub operation: Operation,
    pub reply: tokio::sync::oneshot::Sender<Outcome>,
}

impl Post {
    fn validate(&self, now: i64) -> Result<Option<TextWithEntities>, String> {
        if !self.limits.enabled || self.restrictions.other {
            return Err("Вы не можете отправлять сообщения в этот чат.".into());
        }
        if self.queue && self.date.is_none() || self.date.is_some_and(|d| !d.valid(now)) {
            return Err("Выберите время отправки в будущем.".into());
        }
        if self
            .date
            .is_some_and(|d| d.repeat.is_some() && !self.premium)
        {
            return Err("Повторяющиеся сообщения доступны с Telegram Premium.".into());
        }
        if self.edit.is_some_and(|id| {
            id <= 0 || self.reply_to.is_some() || !self.queue && self.date.is_some()
        }) {
            return Err("Сообщение для редактирования недоступно.".into());
        }
        let max = if self.premium { 8192 } else { 4096 };
        if let Some(text) = self.page.simple(max) {
            return Ok(Some(text));
        }
        if self.plain {
            return self
                .page
                .flatten(max)
                .map(Some)
                .ok_or_else(|| "Невозможно отправить без форматирования.".into());
        }
        if !self.premium {
            return Err("Для отправки статьи требуется Telegram Premium.".into());
        }
        self.page.validate(&self.limits)?;
        for file in self.page.files() {
            self.restrictions.permits(&file.item, file.way(), false)?;
        }
        Ok(None)
    }
    fn query(&self, peer: e::InputPeer, chat: i64, content: Content) -> Result<Query, String> {
        let mut reply = if let Some((id, sender)) = &self.direct {
            if self.topic.is_some() || self.queue
                || !super::direct_actions::matches_sender(chat, *id, sender)
            {
                return Err("Проверьте получателя сообщения".into());
            }
            Some(super::saved::direct_reply(sender.clone(), self.reply_to))
        } else {
            forum::reply(self.topic.unwrap_or(forum::GENERAL), self.reply_to)
        };
        reply::Details::apply(self.details.as_ref(), chat, &mut reply)?;
        let (message, entities, rich_message) = match content {
            Content::Simple(text) => {
                let entities = super::entities::to_tl(&text);
                (text.text, entities, None)
            }
            Content::Rich(rich) => (String::new(), None, Some(rich.into())),
        };
        let date = self.date.map(|d| d.at);
        let repeat = self.date.and_then(|d| d.repeat);
        if let Some(id) = self.edit {
            return Ok(Query::Edit(f::EditMessage {
                no_webpage: false,
                invert_media: false,
                peer,
                id,
                message: rich_message.is_none().then_some(message),
                media: None,
                reply_markup: None,
                entities,
                schedule_date: date,
                schedule_repeat_period: repeat,
                quick_reply_shortcut_id: None,
                rich_message,
            }));
        }
        let mut q = saved::text_request(
            peer,
            reply,
            message,
            entities,
            self.silent,
            date,
            repeat,
            self.random,
            false,
        );
        q.rich_message = rich_message;
        Ok(Query::Send(q))
    }
}
enum Query {
    Send(f::SendMessage),
    Edit(f::EditMessage),
}
enum Content {
    Simple(TextWithEntities),
    Rich(t::InputRichMessage),
}
fn generate(
    prompt: String,
    emojify: bool,
    language: Option<String>,
) -> f::ComposeRichMessageWithAi {
    f::ComposeRichMessageWithAi {
        proofread: false,
        emojify,
        text: None,
        translate_to_lang: language,
        tone: Some(
            t::InputAiComposeToneSingleUse {
                custom_prompt: prompt,
            }
            .into(),
        ),
    }
}

pub(super) async fn run(
    client: &Client,
    session: &SqliteSession,
    events: &EventSender,
    cached: Option<PeerRef>,
    target: Target,
    op: Operation,
    current: impl Fn() -> bool + Sync,
) -> Outcome {
    let active = || current().then_some(()).ok_or("Сеанс завершён.");
    active()?;
    let post = match op {
        Operation::Post(p) => p,
        Operation::Generate {
            prompt,
            emojify,
            language,
        } => {
            if prompt.trim().is_empty() {
                return Err("Введите запрос.".into());
            }
            let e::messages::ComposedRichMessageWithAi::Ai(result) = client
                .invoke(&generate(prompt, emojify, language))
                .await
                .map_err(|err| super::rpc_error(&err))?;
            active()?;
            return Ok(ResultKind::Generated(Page::from_result(&result.result)?));
        }
    };
    let simple = post.validate(chrono::Utc::now().timestamp())?;
    let send_as = super::channel_tools::send_as::input(
        post.author, target.account, target.generation, target.chat, post.direct.is_some() || post.edit.is_some(),
    )?;
    let peer = if target.chat == target.account {
        PeerRef {
            id: super::PeerId::self_user(),
            auth: Default::default(),
        }
    } else {
        super::story_peer(session, cached, target.chat)
            .await
            .map_err(|_| "Чат недоступен.")?
    };
    let content = if let Some(text) = simple {
        Content::Simple(text)
    } else {
        let mut uploaded = vec![];
        for file in post.page.files() {
            active()?;
            uploaded.push(
                attachments::stage(client, peer, &file.item, file.way(), false, true, &current)
                    .await?,
            );
        }
        let (mut input, ids) = post.page.encode(&uploaded)?;
        let mut users = Vec::new();
        for id in ids {
            if id == target.account {
                users.push(e::InputUser::UserSelf);
                continue;
            }
            let peer = super::story_peer(session, None, id)
                .await
                .map_err(|_| "Пользователь недоступен.")?;
            let e::InputPeer::User(u) = e::InputPeer::from(peer) else {
                return Err("Пользователь недоступен.".into());
            };
            users.push(
                t::InputUser {
                    user_id: u.user_id,
                    access_hash: u.access_hash,
                }
                .into(),
            );
        }
        input.users = (!users.is_empty()).then_some(users);
        Content::Rich(input)
    };
    active()?;
    post.validate(chrono::Utc::now().timestamp())?;
    let updates = match post.query(peer.into(), target.chat, content)? {
        Query::Send(mut request) => {
            request.send_as = send_as;
            client.invoke(&request).await
        }
        Query::Edit(request) => client.invoke(&request).await,
    }
    .map_err(|err| super::rpc_error(&err))?;
    // A failed history refresh must not turn an acknowledged write into
    // a retry, or create a second message.
    if current() && post.date.is_none() {
        let message = if let Some(id) = post.edit {
            client
                .get_messages_by_id(peer, &[id])
                .await
                .ok()
                .and_then(|mut a| a.pop().flatten())
        } else {
            saved::sent_from_updates(client, peer, updates, post.random)
                .await
                .ok()
                .flatten()
        };
        if current()
            && let Some((chat, message)) = message.and_then(|m| super::chat_and_message(&m, None))
        {
            events.send(Event::NewMessage {
                chat,
                message,
                notification: None,
            });
        }
    }
    Ok(ResultKind::Posted)
}

#[cfg(test)]
mod tests;
