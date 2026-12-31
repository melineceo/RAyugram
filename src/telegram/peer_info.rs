use super::profile::{Presence, UserBirthday};
pub(crate) mod block;
pub mod bot;
pub mod contact;
pub(crate) mod gifts;
pub(crate) mod music;
pub(crate) mod dates;
pub mod earn;
pub(crate) mod business;
use crate::model::Message;
use grammers_client::{
    Client,
    media::Media,
    peer::{Peer, User},
};
use grammers_session::types::{PeerKind, PeerRef};
use grammers_tl_types as tl;
use std::collections::BTreeMap;
use tl::{enums as e, functions as f, types as t};

// Keep a lost read from leaving the profile in its spinner state. The
// sender independently checks the connection. Never time out a server
// mutation here and present it to the UI as safe to retry.
pub(super) async fn read_profile<T>(read: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    tokio::time::timeout(std::time::Duration::from_secs(64), read)
        .await
        .map_err(|_| "Истекло время ожидания ответа Telegram".to_owned())?
}

#[derive(Clone, Debug, Default)]
pub struct Info {
    pub contact: Option<Box<contact::Details>>,
    pub(crate) picture: Option<super::profile_photos::peer::Picture>,
    pub(crate) block: Option<block::State>,
    pub notify:super::settings_notifications::PeerValues,
    pub calls_available: bool,
    pub calls_private: bool,
    pub bot: Option<bot::Details>,
    pub bio: String,
    pub music: Option<e::Document>,
    pub user: Option<Box<Peer>>,
    pub business: Option<Box<business::Details>>,
    pub personal_channel: Option<Box<Peer>>,
    pub personal_post: Option<i32>,
    pub rating: Option<e::StarsRating>,
    pub phone: Option<String>,
    pub usernames: Vec<t::Username>,
    pub verified: bool,
    pub channel_status: Option<e::EmojiStatus>,
    pub presence: Option<Presence>,
    pub birthday: Option<UserBirthday>,
    pub members: Option<i32>,
    pub date: Option<i32>,
    pub hidden_translation: bool,
    pub dc: Option<i32>,
    pub admins: Option<i32>,
    pub discussion: Option<Peer>,
    pub rights: Option<super::channel_tools::MenuRights>,
    pub members_available: bool,
    pub stories_available: bool,
    pub show_balance: bool,
    pub can_view_stats: bool,
    pub stats_dc: Option<i32>,
    pub can_report: bool,
    pub can_post_stories: bool,
    pub can_view_revenue: bool,
    pub gifts_available: bool,
    pub gift_count: i32,
    pub manage_gifts: bool,
    pub common_count: i32,
    pub ttl_period: Option<i32>,
    pub direct: Option<Peer>,
}

impl Info {
    pub fn username(&self) -> Option<&str> {
        self.usernames.first().map(|entry| entry.username.as_str())
    }
}

// Data::UsernamesInfo keeps the server's active order. An explicitly empty
// vector must not resurrect a revoked name from an older single-name field.
fn public_names(names: Option<&[e::Username]>, legacy: Option<&str>) -> Vec<t::Username> {
    match names {
        Some(names) => names.iter()
            .map(|e::Username::Username(n)| n)
            .filter(|n| n.active && !n.username.is_empty())
            .cloned()
            .collect(),
        None => legacy.filter(|s| !s.is_empty()).map(|s| t::Username {
            username: s.to_owned(),
            active: true,
            editable: true,
            expired: false,
            deletable: false,
        }).into_iter().collect(),
    }
}

pub async fn load(client: &Client, peer: PeerRef) -> anyhow::Result<Info> {
    load_for_session(client, peer, None).await
}

pub(super) async fn load_for_session(client: &Client, peer: PeerRef, home_dc: Option<i32>) -> anyhow::Result<Info> {
    let response = match peer.id.kind() {
        PeerKind::User => {
            let tl::enums::users::UserFull::Full(data) = client
                .invoke(&tl::functions::users::GetFullUser { id: peer.into() })
                .await?;
            let tl::enums::UserFull::Full(full) = data.full_user;
            let user = data
                .users
                .into_iter()
                .find(|u| u.id() == full.id)
                .map(|u| User::from_raw(client, u));
            let mut bot=user.as_ref().and_then(|u|bot::Details::parse(&u.raw,&full));
            if let Some(bot)=bot.as_mut() && bot.editable {
                let (config,())=tokio::join!(
                    super::channel_settings::config_numbers(client),
                    super::settings_security::labels::load_manage(client)
                );
                bot.setup_limits=bot::setup_limits(&config);
                bot.linked_peer=super::group_admin::linked_community(client,&data.chats,bot.community);
            }
            let birthday = full.birthday.as_ref().map(|b| {
                let tl::enums::Birthday::Birthday(b) = b;
                UserBirthday {
                    day: b.day,
                    month: b.month,
                    year: b.year,
                }
            });
            let personal_channel = full.personal_channel_id.and_then(|id| {
                data.chats.iter().find(|c|matches!(c,e::Chat::Channel(c) if c.id==id))
                    .map(|raw|Box::new(Peer::from_raw(client,raw.clone())))
            });
            return Ok(Info {
                business: business::Details::read(client,&full).await,
                picture: user.as_ref().and_then(|u| {
                    let e::User::User(raw) = &u.raw else {return None};
                    super::profile_photos::peer::Picture::bot(peer, raw, &full)
                }),
                block: user.as_ref().and_then(|u| block::State::read(&u.raw, &full)),
                contact: user.as_ref().and_then(|u| contact::Details::parse(&u.raw, &full)).map(Box::new),
                user:user.as_ref().map(|u|Box::new(Peer::User(u.clone()))),
                personal_channel,
                personal_post:full.personal_channel_message.filter(|id|*id>0),
                rating:full.stars_rating.clone(),
                notify:super::settings_notifications::PeerValues::parse(&full.notify_settings),
                calls_available: user.as_ref().is_some_and(|u| !u.deleted() && !u.is_self() && !u.is_bot())
                    && (full.phone_calls_available || full.phone_calls_private),
                calls_private: full.phone_calls_private,
                can_report: user.as_ref().is_some_and(|u| {
                    matches!(&u.raw, e::User::User(raw) if super::bots::can_report(raw))
                }),
                dc: user.as_ref().and_then(|u| match &u.raw {
                    e::User::User(raw) => match raw.photo.as_ref()? {
                        e::UserProfilePhoto::Photo(photo) => Some(photo.dc_id),
                        _ => None,
                    },
                    _ => None,
                }),
                can_view_revenue: full.can_view_revenue && bot.as_ref().is_some_and(|b| b.editable),
                show_balance: full.can_view_revenue && bot.as_ref().is_some_and(|b| b.editable),
                bot,
                common_count: full.common_chats_count.max(0),
                gift_count: full.stargifts_count.unwrap_or_default().max(0),
                manage_gifts: user.as_ref().is_some_and(|u|u.is_self()),
                stories_available: full.stories_pinned_available,
                music: full.saved_music,
                bio: full.about.unwrap_or_default(),
                phone: user.as_ref().and_then(|u| u.phone()).map(str::to_owned),
                usernames: user.as_ref().and_then(|u| match &u.raw {
                e::User::User(u) => Some(public_names(u.usernames.as_deref(), u.username.as_deref())),
                _ => None,
            }).unwrap_or_default(),
                presence: user
                    .as_ref()
                    .map(|u| super::profile::presence_from_raw(u.status())),
                birthday,
                hidden_translation: full.translations_disabled,
                ttl_period: Some(full.ttl_period.unwrap_or(0)),
                ..Default::default()
            });
        }
        PeerKind::Chat => {
            client
                .invoke(&tl::functions::messages::GetFullChat {
                    chat_id: peer.id.bare_id_unchecked(),
                })
                .await?
        }
        PeerKind::Channel => {
            client
                .invoke(&tl::functions::channels::GetFullChannel {
                    channel: peer.into(),
                })
                .await?
        }
    };
    let tl::enums::messages::ChatFull::Full(data) = response;
    let source = data
        .chats
        .iter()
        .find(|chat| Peer::from_raw(client, (*chat).clone()).id() == peer.id);
    let rights = source
        .map(|chat| Peer::from_raw(client, chat.clone()))
        .and_then(|peer| super::channel_tools::menu_rights(&peer));
    let channel = source.and_then(|chat| match chat {
        e::Chat::Channel(channel) => Some(channel),
        _ => None,
    });
    let photo_dc = source
        .and_then(|chat| match chat {
            e::Chat::Channel(channel) => Some(&channel.photo),
            e::Chat::Chat(chat) => Some(&chat.photo),
            _ => None,
        })
        .and_then(|photo| match photo {
            e::ChatPhoto::Photo(photo) => Some(photo.dc_id),
            _ => None,
        });
    let date = source
        .and_then(|chat| match chat {
            e::Chat::Channel(channel) => Some(channel.date),
            e::Chat::Chat(chat) => Some(chat.date),
            _ => None,
        })
        .filter(|date| *date > 0);
    Ok(match data.full_chat {
        tl::enums::ChatFull::Full(c) => Info {
            picture: Some(super::profile_photos::peer::Picture::chat(
                peer, false, rights.is_some_and(|r| r.edit_info), c.chat_photo.as_ref(),
            )),
            notify:super::settings_notifications::PeerValues::parse(&c.notify_settings),
            bio: c.about,
            members: match c.participants {
                tl::enums::ChatParticipants::Participants(p) => Some(p.participants.len() as i32),
                _ => None,
            },
            hidden_translation: c.translations_disabled,
            members_available: true,
            rights,
            dc: photo_dc,
            date,
            ttl_period: Some(c.ttl_period.unwrap_or(0)),
            ..Default::default()
        },
        tl::enums::ChatFull::ChannelFull(c) => Info {
            picture: Some(super::profile_photos::peer::Picture::chat(
                peer, channel.is_some_and(|c| c.broadcast), rights.is_some_and(|r| r.edit_info),
                Some(&c.chat_photo),
            )),
            notify:super::settings_notifications::PeerValues::parse(&c.notify_settings),
            usernames: channel.map(|c| public_names(c.usernames.as_deref(), c.username.as_deref())).unwrap_or_default(),
            verified: channel.is_some_and(|c| c.verified),
            channel_status: channel.and_then(|c| c.emoji_status.clone()),
            bio: c.about,
            members: c.participants_count,
            date,
            hidden_translation: c.translations_disabled,
            dc: dates::peer_dc(home_dc, c.stats_dc, photo_dc),
            admins: c.admins_count,
            discussion: c.linked_chat_id.and_then(|id| {
                data.chats.iter().find_map(|chat| match chat {
                    e::Chat::Channel(channel) if channel.id == id => {
                        Some(Peer::from_raw(client, chat.clone()))
                    }
                    _ => None,
                })
            }),
            rights,
            members_available: c.can_view_participants && !channel.is_some_and(|raw| raw.monoforum),
            stories_available: c.stories_pinned_available,
            show_balance: c.can_view_stars_revenue,
            can_view_stats: c.can_view_stats,
            stats_dc: c.stats_dc,
            can_report: channel.is_some_and(|c| c.broadcast && !c.creator && !c.megagroup),
            can_post_stories: channel.is_some_and(|channel| {
                channel.creator
                    || channel
                        .admin_rights
                        .as_ref()
                        .is_some_and(|e::ChatAdminRights::Rights(r)| r.post_stories)
            }),
            can_view_revenue: c.can_view_revenue,
            gifts_available: c.stargifts_available,
            gift_count: c.stargifts_count.unwrap_or_default().max(0),
            manage_gifts: channel.is_some_and(gifts::can_manage),
            ttl_period: Some(c.ttl_period.unwrap_or(0)),
            direct: channel
                .filter(|channel| channel.broadcast_messages_allowed)
                .and_then(|channel| channel.linked_monoforum_id)
                .and_then(|id| {
                    data.chats.iter().find_map(|chat| match chat {
                        e::Chat::Channel(channel) if channel.id == id => {
                            Some(Peer::from_raw(client, chat.clone()))
                        }
                        _ => None,
                    })
                }),
            ..Default::default()
        },
        tl::enums::ChatFull::CommunityFull(c) => Info {
            bio: c.about,
            hidden_translation: true,
            ..Default::default()
        },
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Photos,
    Videos,
    Files,
    Music,
    Links,
    Polls,
    Voice,
    Gifs,
}

impl Category {
    pub const ALL: [Self; 8] = [
        Self::Photos,
        Self::Videos,
        Self::Files,
        Self::Music,
        Self::Links,
        Self::Polls,
        Self::Voice,
        Self::Gifs,
    ];

    fn filter(self) -> e::MessagesFilter {
        use e::MessagesFilter::*;
        match self {
            Self::Photos => InputMessagesFilterPhotos,
            Self::Videos => InputMessagesFilterVideo,
            Self::Files => InputMessagesFilterDocument,
            Self::Music => InputMessagesFilterMusic,
            Self::Links => InputMessagesFilterUrl,
            Self::Polls => InputMessagesFilterPoll,
            Self::Voice => InputMessagesFilterRoundVoice,
            Self::Gifs => InputMessagesFilterGif,
        }
    }
}

pub enum Request {
    AddContact(Box<contact::Submission>),
    CommonGroups(i64),
    Gifts(gifts::Query),
    Playlist(music::Query),
    MusicWindow { center: i32, topic: Option<i32> },
    VoiceWindow { center: i32, topic: Option<i32> },
    ContactChange(i64, Box<contact::Change>),
    ProfileDate { account: i64, created: Option<i32> },
    Bot(bot::Request),
    ShortPhoto(i32),
    CollectibleUsername(String),
    Gift { slug: String, status_owner: Option<i64> },
    GiftValue(String),
    OwnOverview { archive: bool, dark: bool },
    Overview {
        stories: bool,
        balance: bool,
        ton: bool,
        dark: bool,
    },
    Media {
        kind: Category,
        before: i32,
        query: String,
    },
    Calendar {
        kind: Category,
        month: chrono::NaiveDate,
        start: i32,
        end: i32,
    },
    Members {
        query: String,
        offset: i32,
    },
    Earn(earn::Query),
}

#[derive(Clone, Debug)]
pub struct Member {
    pub participant: super::channel_tools::admins::Participant,
    pub access: Option<super::channel_tools::admins::Access>,
}

/// Profile gradients are stored center first. The separate Telegram palette is
/// used for the contrast of the verified check, not for the gradient itself.
#[derive(Clone, Debug)]
pub struct Cover {
    pub colors: [i32; 2],
    pub palette: Vec<i32>,
    until: Option<i32>,
}

impl Overview {
    pub fn current_cover(&self) -> Option<&Cover> {
        self.cover.as_ref().filter(|cover| {
            cover.until.is_none_or(|end| i64::from(end) > super::clock::server_time())
        })
    }

    pub fn current_pattern(&self) -> Option<&super::stickers::Item> {
        // A regular emoji pattern may also be used without a background.
        if self.cover.is_some() && self.current_cover().is_none() {
            None
        } else {
            self.emoji.as_ref()
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Overview {
    pub counters: Vec<(Category, i32)>,
    pub stories: Option<i32>,
    pub balance: Option<String>,
    pub ton: Option<i128>,
    pub cover: Option<Cover>,
    pub emoji: Option<super::stickers::Item>,
}

#[derive(Clone, Debug)]
pub struct MediaItem {
    pub message: Message,
    pub web: Option<WebPreview>,
    pub thumbnail: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct WebPreview {
    pub url: String,
    pub display_url: String,
    pub title: Option<String>,
    pub description: Option<String>,
}

#[derive(Clone, Debug)]
pub struct CalendarDay {
    pub date: i32,
    pub newest_message: i32,
    pub preview: Option<MediaItem>,
}

#[derive(Clone, Debug)]
pub enum Page {
    ContactAdded(String, String),
    ContactChanged(contact::Applied),
    CommonGroups(Vec<Peer>, Option<i64>),
    Gifts(Box<gifts::Batch>),
    GiftOptions(Box<gifts::market::Options>),
    Playlist(Box<music::Slice>),
    MusicChanged(i64),
    GiftsUpdated,
    ProfileDate(Option<dates::Date>),
    Bot(bot::Reply),
    ShortPhoto { index:i32, total:i32, image:Option<std::sync::Arc<eframe::egui::ColorImage>> },
    CollectibleUsername(Option<Box<t::fragment::CollectibleInfo>>),
    Gift(Box<gifts::Collectible>),
    GiftValue(Box<t::payments::UniqueStarGiftValueInfo>),
    Overview(Overview),
    Media(Vec<MediaItem>, Option<i32>),
    Calendar(Vec<CalendarDay>),
    Members(Vec<Member>, Option<i32>),
    Earn(earn::Reply),
}

async fn pinned_stories(
    client: &Client,
    peer: PeerRef,
    offset_id: i32,
    limit: i32,
) -> anyhow::Result<t::stories::Stories> {
    let e::stories::Stories::Stories(page) = client
        .invoke(&f::stories::GetPinnedStories {
            peer: peer.into(),
            offset_id,
            limit,
        })
        .await?;
    Ok(page)
}

async fn own_overview(client: &Client, dark: bool, archive: bool) -> anyhow::Result<Overview> {
    let me = PeerRef { id: grammers_session::types::PeerId::self_user(), auth: Default::default() };
    let ((cover, emoji), stories) = tokio::join!(cover(client, me, dark), async {
        if !archive { return None; }
        let e::stories::Stories::Stories(page) = client.invoke(&f::stories::GetStoriesArchive {
            peer: me.into(), offset_id: 0, limit: 1,
        }).await.ok()?;
        Some(page.count.max(0))
    });
    Ok(Overview { stories, cover, emoji, ..Default::default() })
}

async fn overview(
    client: &Client,
    peer: PeerRef,
    stories: bool,
    balance: bool,
    ton: bool,
    dark: bool,
) -> anyhow::Result<Overview> {
    let search = f::messages::GetSearchCounters {
        peer: peer.into(),
        saved_peer_id: None,
        top_msg_id: None,
        filters: Category::ALL.map(Category::filter).into(),
    };
    let (counters, stories, balance, ton, (cover, emoji)) = tokio::join!(
        client.invoke(&search),
        async {
            if stories {
                pinned_stories(client, peer, 0, 1)
                    .await
                    .ok()
                    .map(|page| page.count)
            } else {
                None
            }
        },
        async {
            if balance && peer.id.kind() == PeerKind::User {
                let e::payments::StarsStatus::Status(status) = client
                    .invoke(&f::payments::GetStarsStatus { ton: false, peer: peer.into() })
                    .await.ok()?;
                Some(super::store_settings::stars_number(&status.balance, false))
            } else if balance {
                super::store_settings::peer_revenue_balance(client, peer.into(), dark)
                    .await
                    .ok()
            } else {
                None
            }
        },
        async {
            if ton {
                earn::ton_balance(client, peer, dark).await.ok().filter(|n| *n > 0)
            } else {
                None
            }
        },
        cover(client, peer, dark),
    );
    let counters = counters?
        .into_iter()
        .filter_map(|counter| {
            let e::messages::SearchCounter::Counter(counter) = counter;
            let kind = Category::ALL
                .into_iter()
                .find(|kind| kind.filter() == counter.filter)?;
            (counter.count > 0).then_some((kind, counter.count))
        })
        .collect();
    Ok(Overview {
        counters,
        stories,
        balance,
        ton,
        cover,
        emoji,
    })
}

async fn cover(
    client: &Client,
    peer: PeerRef,
    dark: bool,
) -> (Option<Cover>, Option<super::stickers::Item>) {
    let Ok(source) = super::resolve::peer(client, peer).await else {
        return (None, None);
    };
    let (color, status) = match &source {
        Peer::User(user) => match &user.raw {
            e::User::User(user) => (&user.profile_color, &user.emoji_status),
            _ => return (None, None),
        },
        Peer::Channel(channel) => (&channel.raw.profile_color, &channel.raw.emoji_status),
        Peer::Group(group) => match &group.raw {
            e::Chat::Channel(group) => (&group.profile_color, &group.emoji_status),
            _ => return (None, None),
        },
        _ => return (None, None),
    };
    if let Some(e::EmojiStatus::Collectible(status)) = status
        && status.until.is_none_or(|end| i64::from(end) > super::clock::server_time())
    {
        let id = status.pattern_document_id;
        let item = super::forum_preview::icon_documents(client, std::iter::once(id)).await.remove(&id);
        return (Some(Cover {
            colors: [status.center_color, status.edge_color],
            palette: Vec::new(),
            until: status.until,
        }), item);
    }
    let value = color.as_ref();
    let Some(e::PeerColor::Color(value)) = value else {
        return (None, None);
    };
    let colors = async {
        let id = value.color?;
        let e::help::PeerColors::Colors(data) = client
            .invoke(&f::help::GetPeerProfileColors { hash: 0 })
            .await
            .ok()?
        else {
            return None;
        };
        let colors = data.colors.into_iter().find_map(|option| {
            let e::help::PeerColorOption::Option(option) = option;
            (option.color_id == id)
                .then_some(if dark {
                    option.dark_colors.or(option.colors)
                } else {
                    option.colors
                })
                .flatten()
        })?;
        let e::help::PeerColorSet::PeerColorProfileSet(colors) = colors else {
            return None;
        };
        let first = *colors.bg_colors.first()?;
        Some(Cover {
            colors: [colors.bg_colors.get(1).copied().unwrap_or(first), first],
            palette: colors.palette_colors,
            until: None,
        })
    };
    let emoji = async {
        let id = value.background_emoji_id?;
        super::forum_preview::icon_documents(client, std::iter::once(id))
            .await
            .remove(&id)
    };
    tokio::join!(colors, emoji)
}

const PAGE: i32 = 40;

enum Seek { Page, Around { topic: Option<i32> } }

async fn media(
    client: &Client,
    peer: PeerRef,
    kind: Category,
    before: i32,
    query: String,
    seek: Seek,
) -> anyhow::Result<Page> {
    let (topic,shift,limit) = match seek {
        Seek::Page => (None,0,PAGE),
        Seek::Around { topic } => (topic,-music::WINDOW,music::WINDOW * 2 + 1),
    };
    let result = client
        .invoke(&f::messages::Search {
            peer: peer.into(),
            q: query,
            from_id: None,
            saved_peer_id: None,
            saved_reaction: None,
            top_msg_id: topic,
            filter: kind.filter(),
            min_date: 0,
            max_date: 0,
            offset_id: before,
            add_offset: shift,
            limit,
            max_id: 0,
            min_id: 0,
            hash: 0,
        })
        .await?;
    let (messages, users, chats) = match result {
        e::messages::Messages::Messages(p) => (p.messages, p.users, p.chats),
        e::messages::Messages::Slice(p) => (p.messages, p.users, p.chats),
        e::messages::Messages::ChannelMessages(p) => (p.messages, p.users, p.chats),
        e::messages::Messages::NotModified(_) => return Ok(Page::Media(Vec::new(), None)),
    };
    let more = messages.len() >= PAGE as usize;
    let rows = media_items(client, messages, users, chats);
    let next = rows
        .last()
        .map(|row| row.message.id)
        .filter(|id| more && (before == 0 || *id < before));
    Ok(Page::Media(rows, next))
}

pub(super) fn media_items(
    client: &Client,
    messages: Vec<e::Message>,
    users: Vec<e::User>,
    chats: Vec<e::Chat>,
) -> Vec<MediaItem> {
    let peers = super::saved::peer_map(client, users, chats);
    messages
        .into_iter()
        .filter_map(|raw| {
            let e::Message::Message(message) = &raw else {
                return None;
            };
            let media = message.media.clone().and_then(Media::from_raw);
            let sender = message.from_id.as_ref().map(super::peer_id);
            let mut data = super::convert_raw_message(
                &raw,
                media.as_ref(),
                sender.and_then(|id| peers.get(&id)),
                sender,
                message.out,
                message.noforwards,
            );
            // A forwarded voice can name a user who isn't in our dialogs.
            // Keep the resolved name for the overview alongside the origin ID.
            if let Some(fwd) = data.forwarded_from.as_mut()
                && fwd.name.is_none()
                && let Some(peer) = fwd.peer_id.and_then(|id| peers.get(&id))
            {
                fwd.name = Some(title(peer));
            }
            let web = media.as_ref().and_then(web_page).map(|page| WebPreview {
                url: page.url.clone(),
                display_url: page.display_url.clone(),
                title: page.title.clone(),
                description: page.description.clone(),
            });
            let thumbnail = match media {
                Some(Media::WebPage(_)) => media
                    .as_ref()
                    .and_then(web_thumbnail)
                    .and_then(|preview| super::media_preview(&preview).map(|item| item.id)),
                Some(Media::Document(ref document))
                    if data.media.as_ref().is_some_and(|item| {
                        matches!(
                            item.kind,
                            crate::model::MediaKind::Document | crate::model::MediaKind::Audio
                        )
                    }) && document.thumbs().is_empty() =>
                {
                    None
                }
                _ => data.media.as_ref().map(|item| item.id),
            };
            Some(MediaItem {
                message: data,
                web,
                thumbnail,
            })
        })
        .collect()
}

fn web_page(media: &Media) -> Option<&t::WebPage> {
    let Media::WebPage(media) = media else {
        return None;
    };
    match &media.raw.webpage {
        e::WebPage::Page(page) => Some(page),
        _ => None,
    }
}

pub(super) fn web_thumbnail(media: &Media) -> Option<Media> {
    page_thumbnail(web_page(media)?)
}

pub(super) fn page_thumbnail(page: &t::WebPage) -> Option<Media> {
    // HistoryView::WebPage::CreateAttach prioritizes a video document over
    // its poster. Keep the same file id for history, streaming and Save As.
    if let Some(document @ e::Document::Document(raw)) = &page.document
        && (raw.mime_type.starts_with("video/") || raw.mime_type == "image/gif"
            || raw.attributes.iter().any(|a| matches!(a, e::DocumentAttribute::Video(_))))
    {
        return Some(Media::Document(grammers_client::media::Document::from_raw_media(
            t::MessageMediaDocument {
                document: Some(document.clone()), nopremium: false, spoiler: false,
                video: true, round: false, voice: false, alt_documents: None,
                video_cover: page.video_cover_photo.then(|| page.photo.clone()).flatten(),
                video_timestamp: None, ttl_seconds: None,
            },
        )));
    }
    if let Some(photo @ e::Photo::Photo(_)) = &page.photo {
        return Some(Media::Photo(grammers_client::media::Photo::from_raw(
            photo.clone(),
        )));
    }
    let document @ e::Document::Document(_) = page.document.as_ref()? else {
        return None;
    };
    let document = grammers_client::media::Document::from_raw_media(t::MessageMediaDocument {
        document: Some(document.clone()),
        nopremium: false,
        spoiler: false,
        video: false,
        round: false,
        voice: false,
        alt_documents: None,
        video_cover: None,
        video_timestamp: None,
        ttl_seconds: None,
    });
    (!document.thumbs().is_empty()).then_some(Media::Document(document))
}

async fn calendar(
    client: &Client,
    peer: PeerRef,
    kind: Category,
    start: i32,
    end: i32,
) -> anyhow::Result<Page> {
    let mut days = BTreeMap::new();
    let (mut offset_id, mut offset_date) = (0, end);
    loop {
        let e::messages::SearchResultsCalendar::Calendar(result) = client
            .invoke(&f::messages::GetSearchResultsCalendar {
                peer: peer.into(),
                saved_peer_id: None,
                filter: kind.filter(),
                offset_id,
                offset_date,
            })
            .await?;
        for period in result.periods {
            let e::SearchResultsCalendarPeriod::Period(period) = period;
            if period.max_msg_id > 0
                && (start..=end).contains(&period.date)
                && let Some(time) = super::clock::local_time(i64::from(period.date))
            {
                let day = days.entry(time.date_naive()).or_insert(CalendarDay {
                    date: period.date,
                    newest_message: period.max_msg_id,
                    preview: None,
                });
                day.newest_message = day.newest_message.max(period.max_msg_id);
            }
        }
        let rows = media_items(client, result.messages, result.users, result.chats);
        add_calendar_previews(&mut days, rows, start..=end);
        if result.min_msg_id <= 0
            || result.min_date < start
            || (result.min_date, result.min_msg_id)
                >= (
                    offset_date,
                    if offset_id == 0 { i32::MAX } else { offset_id },
                )
        {
            break;
        }
        (offset_id, offset_date) = (result.min_msg_id, result.min_date);
    }
    // Telegram may report a day with no representative message in its calendar payload.
    let missing: Vec<_> = days
        .values()
        .filter(|day| day.preview.is_none())
        .map(|day| day.newest_message)
        .collect();
    if !missing.is_empty()
        && let Ok(messages) = client.get_messages_by_id(peer, &missing).await
    {
        let raw = messages
            .into_iter()
            .flatten()
            .map(|message| message.raw)
            .collect();
        let rows = media_items(client, raw, Vec::new(), Vec::new());
        add_calendar_previews(&mut days, rows, start..=end);
    }
    Ok(Page::Calendar(days.into_values().collect()))
}

fn add_calendar_previews(
    days: &mut BTreeMap<chrono::NaiveDate, CalendarDay>,
    rows: Vec<MediaItem>,
    range: std::ops::RangeInclusive<i32>,
) {
    for item in rows {
        let timestamp = item.message.timestamp;
        if item.thumbnail.is_none()
            || item
                .message
                .media
                .as_ref()
                .is_some_and(|media| media.ttl_seconds.is_some())
        {
            continue;
        }
        if let Ok(date) = i32::try_from(timestamp)
            && range.contains(&date)
            && let Some(time) = super::clock::local_time(timestamp)
        {
            let id = item.message.id;
            let day = days.entry(time.date_naive()).or_insert(CalendarDay {
                date,
                newest_message: id,
                preview: None,
            });
            day.newest_message = day.newest_message.max(id);
            if day.preview.is_none() {
                day.preview = Some(item);
            }
        }
    }
}

pub(super) async fn members(
    client: &Client, peer: PeerRef, query: String, offset: i32,
) -> anyhow::Result<Page> {
    // Keep role, rank, inviter, and per-admin can_edit together. Resolving
    // names alone loses the distinction between editable and protected admins.
    use super::channel_tools::{self, admins};
    let request=admins::Request::List{list:admins::List::Roster(query),offset};
    let page=admins::load(client,peer,request).await?;
    let channel_tools::Page::Admins(admins::Page::Participants{rows,next,access})=page.page else {
        anyhow::bail!("Список участников недоступен");
    };
    Ok(Page::Members(rows.into_iter().map(|participant|Member{participant,access}).collect(),next))
}

pub fn title(peer: &Peer) -> String {
    match peer {
        Peer::User(user) => user.full_name(),
        _ => peer.name().unwrap_or_default().to_owned(),
    }
}

async fn short_photo(client:&Client,peer:PeerRef,index:i32)->anyhow::Result<Page>{
    anyhow::ensure!(peer.id.kind()==PeerKind::User && index>=0);
    let result=client.invoke(&f::photos::GetUserPhotos{user_id:peer.into(),offset:index,max_id:0,limit:1}).await?;
    let (total,photos)=match result{
        e::photos::Photos::Photos(p)=>(index+p.photos.len() as i32,p.photos),
        e::photos::Photos::Slice(p)=>(p.count.max(0),p.photos)
    };
    let image=if let Some(photo @ e::Photo::Photo(_))=photos.into_iter().next(){
        let photo=grammers_client::media::Photo::from_raw(photo);
        let bytes=super::download_with_limit(client,&photo,16*1024*1024).await?;
        let frame=tokio::task::spawn_blocking(move||super::stories::decoded_photo(&bytes,608)).await??;
        Some(std::sync::Arc::new(frame))
    } else {None};
    Ok(Page::ShortPhoto{index,total,image})
}

pub async fn page(client: &Client, session: &super::SqliteSession, peer: PeerRef, request: Request) -> anyhow::Result<Page> {
    match request {
        Request::AddContact(data) => contact::save(client, peer, *data).await,
        Request::ContactChange(id, edit) => contact::change(client, peer, id, *edit).await,
        Request::CommonGroups(max_id) => contact::common_groups(client, peer, max_id).await,
        Request::Gifts(query) => gifts::load(client,peer,query).await,
        Request::Playlist(query) => music::load(client,peer,query).await,
        Request::ProfileDate {account,created} => dates::lookup(client,peer,account,created).await.map(Page::ProfileDate),
        Request::Bot(action) => bot::run(client, session, peer, action).await.map(Page::Bot),
        Request::ShortPhoto(index) => short_photo(client,peer,index).await,
        Request::CollectibleUsername(username) => {
            use grammers_mtsender::InvocationError;
            let request = f::fragment::GetCollectibleInfo {
                collectible: e::InputCollectible::Username(t::InputCollectibleUsername { username }),
            };
            match client.invoke(&request).await {
                Ok(e::fragment::CollectibleInfo::Info(data)) => {
                    Ok(Page::CollectibleUsername(Some(Box::new(data))))
                }
                // Only this RPC response may fall back to copying a public link.
                Err(InvocationError::Rpc(err)) if err.name == "COLLECTIBLE_NOT_FOUND" => {
                    Ok(Page::CollectibleUsername(None))
                }
                Err(err) => Err(err.into()),
            }
        }
        Request::GiftValue(slug) => {
            let e::payments::UniqueStarGiftValueInfo::Info(data)=client.invoke(&f::payments::GetUniqueStarGiftValueInfo{slug}).await?;
            Ok(Page::GiftValue(Box::new(data)))
        }
        Request::Gift { slug, status_owner } => gifts::collectible(client, peer, slug, status_owner).await,
        Request::OwnOverview { dark, archive } => own_overview(client, dark, archive).await.map(Page::Overview),
        Request::Overview {
            stories,
            balance,
            ton,
            dark,
        } => overview(client, peer, stories, balance, ton, dark)
            .await
            .map(Page::Overview),
        Request::Media {
            kind,
            before,
            query,
        } => media(client, peer, kind, before, query, Seek::Page).await,
        Request::MusicWindow { center, topic } =>
            media(client, peer, Category::Music, center, String::new(), Seek::Around{topic}).await,
        Request::VoiceWindow { center, topic } =>
            media(client, peer, Category::Voice, center, String::new(), Seek::Around{topic}).await,
        Request::Calendar {
            kind, start, end, ..
        } => calendar(client, peer, kind, start, end).await,
        Request::Members { query, offset } => members(client, peer, query, offset).await,
        Request::Earn(query) => earn::run(client, session, peer, query).await.map(Page::Earn),
    }
}

#[test]
fn public_names_preserve_active_order_and_do_not_resurrect_stale_links() {
    let entry = |name: &str, active, editable| e::Username::Username(t::Username {
        username: name.into(), active, editable, expired: false, deletable: false,
    });
    let names = [
        entry("hidden", false, false),
        entry("first", true, false),
        entry("second", true, true),
    ];
    let profile = Info {
        usernames: public_names(Some(&names), Some("second")),
        ..Info::default()
    };
    assert_eq!(profile.username(), Some("first"));
    assert_eq!(profile.usernames.len(), 2);
    assert!(!profile.usernames[0].editable);
    assert!(profile.usernames[1].editable);
    assert!(public_names(Some(&[]), Some("stale")).is_empty());
    assert!(public_names(Some(&names[..1]), Some("stale")).is_empty());
    assert!(public_names(None, None).is_empty());
    let single = public_names(None, Some("legacy"));
    assert_eq!(single[0].username, "legacy");
    assert!(single[0].editable && single[0].active);
}

#[test]
fn profile_gradient_expires_even_if_the_overview_is_still_open() {
    let mut overview = Overview {
        cover: Some(Cover {
            colors: [0x23552a, 0x452575],
            palette: Vec::new(),
            until: Some(1),
        }),
        ..Default::default()
    };
    assert!(overview.current_cover().is_none());
    overview.cover.as_mut().unwrap().until = None;
    assert_eq!(overview.current_cover().unwrap().colors[1], 0x452575);
}
