//! Telegram reply markup. Keep callback data binary and scoped to its original message.
use super::{Client, PeerRef, SqliteSession, story_peer, tl};
#[cfg(test)]
#[test]
fn bot_requests_preserve_payload_and_launch_source() {
    let b = callback(e::InputPeer::PeerSelf, 85, Some(vec![0, 255, 0]));
    assert_eq!(b.data, Some(vec![0, 255, 0]));
    assert_eq!(b.msg_id, 85);
    assert!(!b.game);
    assert!(callback(e::InputPeer::PeerSelf, 85, None).game);
    for source in [Source::Inline, Source::Menu] {
        let l = Launch {
            chat: 2,
            bot: 2,
            title: "".into(),
            url: "https://example.org/x".into(),
            source,
            android: false,
            theme: "{}".into(),
            context:Default::default(),
        };
        let r = web(e::InputPeer::PeerSelf, e::InputUser::UserSelf, &l);
        assert_eq!(r.from_bot_menu, source == Source::Menu);
        assert!(r.theme_params.is_some());
        assert_eq!(r.url, Some(l.url));
        assert_eq!(r.platform, "tdesktop");
    }
}
use tl::{Deserializable, Serializable, enums as e, functions::messages as api, types as t};

pub(super) fn buy_text(label: &str, paid: bool) -> String {
    static XTR: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\bXTR\b").unwrap());
    if paid { super::store_settings::bot_payments::label("lng_payments_receipt_button",0,"Посмотреть чек",&[]) } else { XTR.replace_all(label, "⭐").into_owned() }
}

#[derive(Clone, Debug)]
pub struct Keyboard {
    pub bot: i64,
    pub markup: e::ReplyMarkup,
}
impl Keyboard {
    pub fn from_message(m: &t::Message, sender: Option<i64>) -> Option<Self> {
        use e::ReplyMarkup as R;
        let markup = m.reply_markup.as_ref()?;
        let selective = match markup {
            R::ReplyKeyboardMarkup(k) => k.selective,
            R::ReplyKeyboardHide(k) => k.selective,
            R::ReplyKeyboardForceReply(k) => k.selective,
            R::ReplyInlineMarkup(_) => false,
        };
        if selective && !m.mentioned {
            return None;
        }
        let mut markup = markup.clone();
        if let R::ReplyInlineMarkup(k) = &mut markup {
            let paid = matches!(&m.media, Some(e::MessageMedia::Invoice(i)) if i.receipt_msg_id.is_some_and(|id| id>0));
            for e::KeyboardInlineButtonRow::Row(row) in &mut k.rows {
                for e::KeyboardInlineButton::Button(button) in &mut row.buttons {
                    if matches!(button.r#type, e::InlineButtonType::Buy) {
                        button.text = buy_text(&button.text, paid);
                    }
                }
            }
        }
        Some(Self {
            bot: m.via_bot_id.or(sender).unwrap_or_default(),
            markup,
        })
    }
    pub fn encode(&self) -> (i64, Vec<u8>) {
        (self.bot, self.markup.to_bytes())
    }
    pub fn decode((bot, bytes): (i64, Vec<u8>)) -> Option<Self> {
        Some(Self {
            bot,
            markup: e::ReplyMarkup::from_bytes(&bytes).ok()?,
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct Menu {
    pub commands: Vec<t::BotCommand>,
    pub web: Option<t::BotMenuButton>,
}
impl Menu {
    pub fn from_info(info: Option<e::BotInfo>) -> Self {
        let Some(e::BotInfo::Info(info)) = info else {
            return Self::default();
        };
        Self {
            commands: info
                .commands
                .unwrap_or_default()
                .into_iter()
                .map(|e::BotCommand::Command(c)| c)
                .collect(),
            web: match info.menu_button {
                Some(e::BotMenuButton::Button(b)) if !b.url.is_empty() => Some(b),
                _ => None,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Menu,
    Inline,
    Simple,
    Main,
    Attachment,
}

#[derive(Clone, Debug, Default)]
pub struct WebApp {
    pub title: String,
    pub url: String,
    pub bot: i64,
    pub username: String,
    pub verified: bool,
    pub can_report: bool,
    pub open_bot: bool,
    pub fullscreen: bool,
    pub privacy_url: Option<String>,
    pub privacy_command: bool,
}

// Info::Profile::CanReportBot applies to both the profile and SeparatePanel.
pub(super) fn can_report(user: &t::User) -> bool {
    user.bot && !user.is_self && !user.support && user.id != 489000
}

pub(super) async fn describe(
    client: &Client, input: e::InputUser, bot: i64, title: String, open_bot: bool,
    result: t::WebViewResultUrl,
) -> WebApp {
    let mut app = WebApp {
        bot, title, open_bot, fullscreen: result.fullscreen, url: result.url, ..Default::default()
    };
    let request = tl::functions::users::GetFullUser { id: input };
    let timeout = std::time::Duration::from_secs(3);
    let (profile, _) = tokio::join!(
        tokio::time::timeout(timeout, client.invoke(&request)),
        tokio::time::timeout(timeout, super::store_settings::bot_payments::load_labels(client)),
    );
    if let Ok(Ok(e::users::UserFull::Full(data))) = profile {
        for user in data.users {
            if let e::User::User(u) = user && u.id == bot {
                app.verified = u.verified;
                app.can_report = can_report(&u);
                app.username = u.username.unwrap_or_default();
                let name = [u.first_name, u.last_name].into_iter().flatten().collect::<Vec<_>>().join(" ");
                if !name.is_empty() { app.title = name; }
                break;
            }
        }
        let e::UserFull::Full(full) = data.full_user;
        if let Some(e::BotInfo::Info(info)) = full.bot_info {
            app.privacy_url = info.privacy_policy_url.filter(|s| !s.is_empty());
            app.privacy_command = info.commands.iter().flatten().any(|e::BotCommand::Command(c)| c.command.eq_ignore_ascii_case("privacy"));
        }
    }
    app
}

#[derive(Clone,Debug,Default)]
pub struct WebContext{
    pub registered:Option<e::InputUser>,
    pub topic:Option<i32>,
    pub reply:Option<i32>,
    pub silent:bool,
    pub activate:bool,
    pub request_writing:bool,
    pub allow_writing:bool,
}
impl WebContext{
    fn target(&self)->Option<e::InputReplyTo>{
        super::forum::reply(self.topic.unwrap_or(super::forum::GENERAL),self.reply)
    }
}

#[derive(Clone, Debug)]
pub struct Launch {
    pub context:WebContext,
    pub chat: i64,
    pub bot: i64,
    pub title: String,
    pub url: String,
    pub source: Source,
    pub android: bool,
    pub theme: String,
}
#[derive(Clone, Debug)]
pub struct Session {
    pub context:WebContext,
    pub chat: i64,
    pub bot: e::InputUser,
    pub query: i64,
}
#[derive(Clone, Debug)]
pub enum Request {
    Menu(i64),
    Callback {
        chat: i64,
        id: i32,
        data: Option<Vec<u8>>,
    },
    ShareContact {
        chat: i64,
        reply_to: i32,
        silent: bool,
        schedule: Option<std::time::SystemTime>,
    },
    Open(Launch),
    Prolong(Session),
}
impl Request {
    pub fn chat(&self) -> i64 {
        match self {
            Self::Menu(c) | Self::Callback { chat: c, .. } | Self::ShareContact { chat: c, .. } => {
                *c
            }
            Self::Open(l) => l.chat,
            Self::Prolong(s) => s.chat,
        }
    }
}
#[derive(Clone, Debug)]
pub enum Reply {
    Menu(i64, Option<Menu>),
    Changed(i64, e::BotMenuButton),
    Answer(i64, i32, Result<t::messages::BotCallbackAnswer, String>),
    Contact(i64, Result<Option<Box<crate::model::Message>>, String>),
    Opened(i64, Result<(WebApp, Option<Session>), String>),
    Closed(i64),
    Alive,
}

fn callback(peer: e::InputPeer, msg_id: i32, data: Option<Vec<u8>>) -> api::GetBotCallbackAnswer {
    api::GetBotCallbackAnswer {
        peer,
        msg_id,
        game: data.is_none(),
        data,
        password: None,
    }
}
fn web(peer: e::InputPeer, bot: e::InputUser, l: &Launch) -> api::RequestWebView {
    api::RequestWebView {
        peer,
        bot,
        from_bot_menu: l.source == Source::Menu,
        silent: l.context.silent,
        compact: false,
        fullscreen: false,
        url: (!l.url.is_empty()).then(|| l.url.clone()),
        start_param: None,
        theme_params: Some(
            t::DataJson {
                data: l.theme.clone(),
            }
            .into(),
        ),
        platform: if l.android { "android" } else { "tdesktop" }.into(),
        reply_to: l.context.target(),
        send_as: None,
    }
}
async fn open(
    client: &Client,
    session: &SqliteSession,
    cached: Option<PeerRef>,
    l: Launch,
) -> anyhow::Result<(WebApp, Option<Session>)> {
    let peer = story_peer(session, cached, l.chat).await?;
    let bot:e::InputUser=if let Some(input)=&l.context.registered{
        anyhow::ensure!(l.source==Source::Attachment&&matches!(input,e::InputUser::User(u) if u.user_id==l.bot),"Приложение недоступно");
        input.clone()
    }else if l.bot==l.chat{peer.into()}else{story_peer(session,None,l.bot).await?.into()};
    if l.source==Source::Attachment && l.context.activate{
        let installed=client.invoke(&api::ToggleBotInAttachMenu{
            bot:bot.clone(),enabled:true,write_allowed:l.context.request_writing&&l.context.allow_writing
        }).await?;
        anyhow::ensure!(installed,"Не удалось добавить бота в меню");
    }
    let r = web(peer.into(), bot.clone(), &l);
    let e::WebViewResult::Url(result) = if l.source == Source::Simple {
        client
            .invoke(&api::RequestSimpleWebView {
                bot: bot.clone(),
                from_switch_webview: false,
                from_side_menu: false,
                compact: false,
                fullscreen: false,
                url: r.url,
                start_param: None,
                theme_params: r.theme_params,
                platform: r.platform,
            })
            .await?
    } else if l.source == Source::Main {
        client.invoke(&api::RequestMainWebView {
            peer: r.peer, bot: bot.clone(), compact: false, fullscreen: false,
            start_param: None, theme_params: r.theme_params, platform: r.platform,
        }).await?
    } else {
        client.invoke(&r).await?
    };
    let query = result.query_id;
    Ok((
        describe(client, bot.clone(), l.bot, l.title, l.chat != l.bot, result).await,
        query.map(|query| Session {
            context:l.context,
            chat: l.chat,
            bot,
            query,
        }),
    ))
}
pub(super) async fn run(
    client: &Client,
    session: &SqliteSession,
    cached: Option<PeerRef>,
    req: Request,
) -> Reply {
    let chat = req.chat();
    let peer = || story_peer(session, cached, chat);
    match req {
        Request::Menu(_) => {
            let menu = async {
                let e::users::UserFull::Full(data) = client
                    .invoke(&tl::functions::users::GetFullUser {
                        id: peer().await.ok()?.into(),
                    })
                    .await
                    .ok()?;
                let e::UserFull::Full(u) = data.full_user;
                Some(Menu::from_info(u.bot_info))
            }
            .await;
            Reply::Menu(chat, menu)
        }
        Request::Callback { id, data, .. } => {
            let result: anyhow::Result<_> = async {
                let e::messages::BotCallbackAnswer::Answer(answer) = client
                    .invoke(&callback(peer().await?.into(), id, data))
                    .await?;
                Ok(answer)
            }
            .await;
            Reply::Answer(chat, id, result.map_err(|e| e.to_string()))
        }
        Request::ShareContact {
            reply_to,
            silent,
            schedule,
            ..
        } => {
            // api_bot.cpp RequestPhone: explicit confirmation in the original
            // bot dialog, reply to the keyboard message and preserve the draft.
            let result: anyhow::Result<_> = async {
                let target = peer().await?;
                anyhow::ensure!(
                    chat > 0 && target.id.bot_api_dialog_id() == Some(chat) && reply_to > 0,
                    "Чат недоступен"
                );
                let me = client.get_me().await?;
                let number = me
                    .phone()
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| anyhow::anyhow!("Номер телефона недоступен"))?;
                let input = super::InputMessage::new()
                    .media(t::InputMediaContact {
                        phone_number: number.to_owned(),
                        first_name: me.first_name().unwrap_or_default().to_owned(),
                        last_name: me.last_name().unwrap_or_default().to_owned(),
                        vcard: String::new(),
                    })
                    .reply_to(Some(reply_to))
                    .clear_draft(false)
                    .silent(silent)
                    .schedule_date(schedule);
                let message = client.send_message(target, input).await?;
                Ok(schedule
                    .is_none()
                    .then(|| Box::new(super::convert_message(&message))))
            }
            .await;
            Reply::Contact(chat, result.map_err(|e| e.to_string()))
        }
        Request::Open(l) => Reply::Opened(
            chat,
            open(client, session, cached, l)
                .await
                .map_err(|e| e.to_string()),
        ),
        Request::Prolong(s) => {
            let result: anyhow::Result<_> = async {
                Ok(client
                    .invoke(&api::ProlongWebView {
                        peer: peer().await?.into(),
                        bot: s.bot,
                        query_id: s.query,
                        silent: s.context.silent,
                        reply_to: s.context.target(),
                        send_as: None,
                    })
                    .await?)
            }
            .await;
            if matches!(result, Ok(true)) {
                Reply::Alive
            } else {
                Reply::Closed(s.query)
            }
        }
    }
}

#[test]
fn attachment_launch_uses_the_chat_and_reply_without_sending_an_empty_url(){
    let bot=e::InputUser::UserSelf;
    let launch=Launch{chat:-31,bot:19,title:"Example".into(),url:String::new(),
        source:Source::Attachment,android:false,theme:"{}".into(),
        context:WebContext{topic:Some(112),reply:Some(754),silent:true,registered:Some(bot.clone()),..Default::default()}};
    let peer:e::InputPeer=t::InputPeerChat{chat_id:31}.into();
    let req=web(peer.clone(),bot,&launch);
    assert_eq!(req.peer,peer);
    assert!(req.silent&&!req.from_bot_menu&&req.url.is_none());
    assert!(matches!(req.reply_to,Some(e::InputReplyTo::Message(ref m)) if m.top_msg_id==Some(112)&&m.reply_to_msg_id==754));
    assert_eq!(launch.context.target(),req.reply_to);
    let direct=WebContext{reply:Some(8),..Default::default()};
    assert!(matches!(direct.target(),Some(e::InputReplyTo::Message(m)) if m.top_msg_id.is_none()&&m.reply_to_msg_id==8));
}
