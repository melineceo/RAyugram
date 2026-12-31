use std::collections::{HashMap, HashSet};

use anyhow::{Context, Result, ensure};
use grammers_client::{
    Client,
    message::InputMessage,
    peer::{Peer, User},
};
use grammers_session::types::{PeerId, PeerKind, PeerRef};
use grammers_tl_types::{enums as e, functions as f, types as t};

pub mod archive;
pub(super) mod basic;
pub mod discussion;
pub mod usernames;


#[derive(Clone, Debug)]
pub enum Request {
    ChecklistLimits,
    Checklist(ChecklistDraft),
    Manage,
    CheckUsername(String),
    ToggleUsername(usernames::Toggle),
    Group(super::group_admin::Request),
    Discussion(discussion::Request),
    Save(Changes),
    Stories(i32),
    Publications { album:i32, offset:i32 },
    EditAlbum { edit:archive::albums::Edit, account:i64, generation:u64 },
    ArchiveCover(archive::Story),
    ChangeStories { update: archive::Update, account: i64, generation: u64 },
    Boost,
    BeginBoost,
    ApplyBoost {
        slots: Vec<(i32, Option<i64>)>,
    },
    Poll(PollDraft),
    PollLimits,
    Call,
    StreamCredentials,
    StartCall {
        title: String,
        date: Option<i32>,
        nonce: i32,
        rtmp: bool,
    },
}

impl Request {
    pub(super) fn story_request(&self) -> bool {
        matches!(self, Self::Stories(_) | Self::Publications {..} | Self::ArchiveCover(_)
            | Self::ChangeStories {..} | Self::EditAlbum {..})
    }
}

#[derive(Clone, Debug)]
pub enum Page {
    ChecklistLimits(ChecklistLimits),
    Manage(Manage),
    Username(bool),
    Usernames(usernames::Updated),
    Group(super::group_admin::Page),
    Discussion(discussion::Page),
    Saved,
    Migrated { group: Peer, error: Option<String> },
    Stories(archive::Batch),
    Publications(archive::albums::List),
    AlbumSaved(archive::albums::Saved),
    ArchiveCover(std::sync::Arc<eframe::egui::ColorImage>),
    StoriesChanged(archive::Changed),
    Boost(Boost),
    BoostOptions(BoostOptions),
    Published(crate::model::Message),
    PollLimits { answers: usize, countries: usize, names: Vec<(String,String)> },
    Call(Call),
    StreamCredentials { url: String, key: String },
}

#[derive(Clone, Copy, Debug)]
pub struct Charge {
    pub max: i32,
    pub subscription_max: i32,
    pub default_channel: i32,
    pub commission_permille: i32,
    pub withdraw_x1000: i32,
}

impl Default for Charge {
    fn default() -> Self {
        // Main::AppConfig, shared by edit_privacy_box and the group rights box.
        Self { max: 10_000, subscription_max: 2500, default_channel: 10, commission_permille: 850, withdraw_x1000: 1300 }
    }
}

impl Charge {
    fn from_config(config: &HashMap<String, i32>) -> Self {
        let defaults = Self::default();
        let get = |key: &str, fallback| config.get(key).copied().unwrap_or(fallback);
        let max = get("stars_paid_message_amount_max", defaults.max).max(1);
        Self {
            max,
            subscription_max: get("stars_subscription_amount_max", defaults.subscription_max).max(1),
            default_channel: get("stars_paid_messages_channel_amount_default", defaults.default_channel).clamp(0, max),
            commission_permille: get("stars_paid_message_commission_permille", defaults.commission_permille).clamp(0, 1000),
            withdraw_x1000: get("stars_usd_withdraw_rate_x1000", defaults.withdraw_x1000).max(0),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Manage {
    pub peer: PeerRef,
    pub group: Option<super::group_admin::Group>,
    pub title: String,
    pub about: String,
    pub info: bool,
    pub broadcast: bool,
    pub signatures: bool,
    pub profiles: bool,
    pub autotranslation: Option<bool>,
    pub autotranslation_level: i32,
    pub level: i32,
    pub can_post: bool,

    pub usernames: usernames::List,
    pub primary_invite: Option<t::ChatInviteExported>,
    pub all_invites: Option<i32>,
    pub join_to_write: Option<bool>,
    pub join_request: bool,
    pub apply_join_request_to_invites: bool,
    pub has_location: bool,
    pub forum: bool,
    pub topics_min_members: i32,
    pub name_color: Option<i32>,
    pub profile_color: Option<i32>,
    pub name_colors: Vec<super::name_color::OptionColor>,
    pub profile_colors: Vec<super::name_color::OptionColor>,
    pub creator: bool,
    pub protected: bool,
    pub public_name: String,
    pub edit_type: bool,
    pub discussion: Option<discussion::Group>,
    pub edit_discussion: bool,
    pub direct_price: Option<i64>,
    pub charge: Charge,
    pub photo: Option<super::settings_profile::photo::Upload>,
}


#[derive(Clone, Debug, Default)]
pub struct Changes {
    pub topics: Option<super::group_admin::Topics>,
    pub history_hidden: Option<bool>,
    pub group_restrictions: Option<super::group_admin::Restrictions>,
    pub previous_restrictions: Option<super::group_admin::Restrictions>,
    pub title: Option<String>,
    pub about: Option<String>,
    pub signatures: Option<(bool, bool)>,
    pub autotranslation: Option<bool>,
    pub photo: Option<super::settings_profile::photo::Upload>,
    pub protected: Option<bool>,
    pub public_name: Option<String>,
    pub username_order: Option<usernames::Order>,
    pub join_to_write: Option<bool>,
    pub join_request: Option<(bool, bool)>,
    pub discussion: Option<discussion::Change>,
    pub direct_price: Option<i64>,
}

impl Changes {
    pub fn between(original: &Manage, updated: &Manage) -> Self {
        let (old_group, group) = original.group.as_ref().zip(updated.group.as_ref()).unzip();
        Self {
            topics: group.and_then(|group| group.topics)
                .filter(|&value| Some(value) != old_group.and_then(|group| group.topics)),
            history_hidden: group.and_then(|group| group.history_hidden)
                .filter(|&value| Some(value) != old_group.and_then(|group| group.history_hidden)),
            previous_restrictions: old_group.and_then(|g|g.restrictions.clone()),
            group_restrictions: group.and_then(|group| group.restrictions.clone())
                .filter(|value| Some(value) != old_group.and_then(|group| group.restrictions.as_ref())),
            title: (updated.title.trim() != original.title.trim())
                .then(|| updated.title.trim().into()),
            about: (updated.about.trim() != original.about.trim())
                .then(|| updated.about.trim().into()),
            signatures: ((updated.signatures, updated.profiles)
                != (original.signatures, original.profiles))
                .then_some((updated.signatures, updated.profiles)),
            autotranslation: updated.autotranslation.filter(|&value| Some(value) != original.autotranslation),
            photo: updated.photo.clone(),
            protected: (updated.protected != original.protected).then_some(updated.protected),
            username_order: usernames::Order::between(&original.usernames, &updated.usernames),
            public_name: (updated.public_name.trim() != original.public_name.trim())
                .then(|| updated.public_name.trim().trim_start_matches('@').into()),
            join_to_write: updated.join_to_write.filter(|&enabled| Some(enabled) != original.join_to_write),
            join_request: (updated.join_request != original.join_request)
                .then_some((updated.join_request, updated.apply_join_request_to_invites)),
            discussion: discussion::Change::between(original, updated),
            direct_price: (updated.direct_price != original.direct_price)
                .then_some(updated.direct_price)
                .flatten(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.topics.is_none()
            && self.history_hidden.is_none()
            && self.group_restrictions.is_none()
            && self.title.is_none()
            && self.about.is_none()
            && self.signatures.is_none()
            && self.autotranslation.is_none()
            && self.photo.is_none()
            && self.protected.is_none()
            && self.username_order.is_none()
            && self.public_name.is_none()
            && self.join_to_write.is_none()
            && self.join_request.is_none()
            && self.discussion.is_none()
            && self.direct_price.is_none()
    }
}

#[derive(Clone, Debug)]
pub struct Boost {
    pub link: String,
    pub level: i32,
    pub count: i32,
    pub next: Option<i32>,
    pub level_start: i32,
    pub mine: usize,
    pub features: Option<BoostFeatures>,
}

#[derive(Clone, Debug)]
pub enum BoostOptions {
    Transfer {
        slots: Vec<BoostSlot>,
        peers: Vec<Peer>,
    },
    Already,
    Premium,
    Gift {
        already: bool,
    },
    GiftedNoBoosts,
}

#[derive(Clone, Debug)]
pub struct BoostSlot {
    pub id: i32,
    pub from: Option<i64>,
    pub title: String,
    pub cooldown: i32,
    pub expires: i32,
    pub group: bool,
}

#[derive(Clone, Debug, Default)]
pub struct BoostFeatures {
    pub settings: HashMap<String, i32>,
    pub profile_levels: Vec<(i32, i32)>,
    pub name_levels: Vec<i32>,
    pub link_levels: Vec<i32>,
    pub group_name_levels: Vec<i32>,
    pub boosts_for_gift: i32,
    pub wallpapers_count: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Call {
    pub live: bool,
    pub can_start: bool,
    pub title: String,
    pub scheduled: Option<i32>,
    pub participants: i32,
    pub invite: Option<String>,
}

mod form_text;
mod poll_media;
pub(crate) use poll_media::PollAttachment;
pub(crate) use form_text::{FormField, FormText};

#[derive(Clone, Debug)]
pub struct PollDraft {
    pub(crate) marks: FormText,
    pub solution_attachment: Option<PollAttachment>,
    pub country_limit: usize,
    pub question: String,
    pub description: String,
    pub attachment: Option<PollAttachment>,
    pub answers: Vec<String>,
    pub answer_media: std::collections::BTreeMap<usize, PollAttachment>,
    pub answer_limit: usize,
    pub anonymous: bool,
    pub multiple: bool,
    pub open_answers: bool,
    pub revoting: bool,
    pub shuffle: bool,
    pub correct: Vec<usize>,
    pub solution: String,
    pub close_period: Option<i32>,
    pub close_date: Option<i32>,
    pub hide_results: bool,
    pub subscribers: bool,
    pub countries: Vec<String>,
    pub silent: bool,
}

impl Default for PollDraft {
    fn default() -> Self {
        Self {
            marks: Default::default(),
            solution_attachment: None,
            country_limit: 12,
            question: String::new(),
            description: String::new(),
            attachment: None,
            answers: vec![String::new()],
            answer_media: Default::default(),
            answer_limit: 12,
            anonymous: false,
            multiple: true,
            open_answers: true,
            revoting: true,
            shuffle: true,
            correct: vec![],
            solution: String::new(),
            close_period: None,
            close_date: None,
            hide_results: false,
            subscribers: false,
            countries: vec![],
            silent: false,
        }
    }
}

impl PollDraft {
    pub fn answer_used(&self, index: usize) -> bool {
        self.answers
            .get(index)
            .is_some_and(|item| !item.trim().is_empty())
    }

    pub fn valid(&self) -> bool {
        let count = (0..self.answers.len())
            .filter(|index| self.answer_used(*index))
            .count();
        !self.question.trim().is_empty()
            && self.question.trim().encode_utf16().count() <= 255
            && (self.correct.is_empty() || self.solution.trim().encode_utf16().count() <= 200)
            && self.countries.len() <= self.country_limit
            && self.countries.iter().all(|iso| iso.len() == 2 && iso.bytes().all(|c| c.is_ascii_uppercase()))
            && (self.multiple || self.correct.len() <= 1)
            && (2..=self.answer_limit.clamp(2, 32)).contains(&count)
            && self
                .answers
                .iter()
                .all(|text| text.encode_utf16().count() <= 100)
            && self.correct.iter().all(|index| self.answer_used(*index))
    }

    pub(super) fn caption(&self) -> crate::text::entities::TextWithEntities {
        self.marks.rich(FormField::Description, &self.description)
    }

    fn media(&self) -> t::InputMediaPoll {
        let answers: Vec<_> = self
            .answers
            .iter()
            .enumerate()
            .filter(|(index, _)| self.answer_used(*index))
            .collect();
        let quiz = !self.correct.is_empty();
        let correct_answers = quiz.then(|| {
            answers
                .iter()
                .enumerate()
                .filter_map(|(index, (original, _))| {
                    self.correct.contains(original).then_some(index as i32)
                })
                .collect()
        });
        let solution = (quiz && !self.solution.trim().is_empty())
            .then(|| self.marks.solution(&self.solution));
        t::InputMediaPoll {
            poll: t::Poll {
                id: 0,
                closed: false,
                public_voters: !self.anonymous,
                multiple_choice: self.multiple,
                quiz,
                open_answers: !quiz && self.open_answers,
                revoting_disabled: quiz || !self.revoting,
                shuffle_answers: self.shuffle,
                hide_results_until_close: self.hide_results
                    && (self.close_period.is_some() || self.close_date.is_some()),
                creator: false,
                subscribers_only: self.subscribers,
                question: self.marks.tl(FormField::Title, &self.question),
                answers: answers
                    .into_iter()
                    .map(|(index, text)| {
                        t::InputPollAnswer {
                            text: self.marks.tl(FormField::Item(index), text),
                            media: None,
                        }
                        .into()
                    })
                    .collect(),
                close_period: self.close_period,
                close_date: self.close_date,
                countries_iso2: (!self.countries.is_empty()).then(|| self.countries.clone()),
                hash: 0,
            }
            .into(),
            correct_answers,
            attached_media: None,
            solution_entities: solution.as_ref().map(|text| super::entities::to_tl(text).unwrap_or_default()),
            solution: solution.map(|s| s.text),
            solution_media: None,
        }
    }
}

pub fn received_poll(
    media: &t::MessageMediaPoll,
    description: &str,
) -> (String, Box<crate::model::MessagePoll>) {
    use crate::model::{MessagePoll, PollChoice};
    let e::Poll::Poll(poll) = &media.poll;
    let e::TextWithEntities::Entities(question) = &poll.question;
    let e::PollResults::Results(result) = &media.results;
    let answers = poll
        .answers
        .iter()
        .filter_map(|answer| {
            let e::PollAnswer::Answer(answer) = answer else {
                return None;
            };
            let e::TextWithEntities::Entities(title) = &answer.text;
            let details = result.results.as_ref().and_then(|results| {
                results
                    .iter()
                    .find_map(|e::PollAnswerVoters::Voters(item)| {
                        (item.option == answer.option).then_some(item)
                    })
            });
            Some(PollChoice {
                option: answer.option.clone(),
                title: title.text.clone(),
                voters: details.and_then(|item| item.voters),
                chosen: details.is_some_and(|item| item.chosen),
                correct: details.is_some_and(|item| item.correct),
            })
        })
        .collect();
    (
        question.text.clone(),
        Box::new(MessagePoll {
            answers,
            total: result.total_voters,
            closed: poll.closed,
            anonymous: !poll.public_voters,
            multiple: poll.multiple_choice,
            quiz: poll.quiz,
            revoting_disabled: poll.revoting_disabled,
            hide_results_until_close: poll.hide_results_until_close,
            creator: poll.creator,
            open_answers: poll.open_answers,
            description: description.to_owned(),
        }),
    )
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ComposeTarget {
    pub root: i32,
    pub reply: Option<i32>,
    pub author: Option<super::channel_tools::send_as::Author>,
}

pub async fn run(
    client: &Client, peer: PeerRef, request: Request, thread: Option<ComposeTarget>,
    current: &(dyn Fn(i64, u64) -> bool + Sync),
) -> Result<Page> {
    match request {
        Request::ChecklistLimits => {
            let config = config_numbers(client).await;
            let limit = |key: &str, default: i32, max: i32| {
                config.get(key).copied().unwrap_or(default).clamp(1, max) as usize
            };
            Ok(Page::ChecklistLimits(ChecklistLimits {
                items: limit("todo_items_max", 30, 100),
                title: limit("todo_title_length_max", 32, 256),
                item: limit("todo_item_length_max", 64, 512),
            }))
        }
        Request::Checklist(draft) => {
            let media = draft.media()?;
            publish_media(client, peer, media.into(), crate::text::entities::TextWithEntities::plain(""), draft.silent, thread, current).await
        }
        Request::ToggleUsername(request) => usernames::toggle(client, peer, request).await,
        Request::CheckUsername(username) => {
            let channel = match peer.id.kind() {
                grammers_session::types::PeerKind::Chat => e::InputChannel::Empty,
                grammers_session::types::PeerKind::Channel => peer.into(),
                _ => anyhow::bail!("Проверка ссылки доступна только в группе или канале"),
            };
            let available = client.invoke(&f::channels::CheckUsername { channel, username }).await?;
            Ok(Page::Username(available))
        }
        Request::Manage => {
            let mut settings = manage(client, peer).await?;
            let appearance_visible = settings.broadcast
                && settings.group.as_ref().is_some_and(|group| group.appearance);
            let needs_config = settings.broadcast
                || settings.group.as_ref().is_some_and(|group| group.topics.is_some() || group.paid_available);
            let invites = settings.group.as_mut().filter(|group| group.invites);
            let config = async {
                if needs_config { config_numbers(client).await } else { HashMap::new() }
            };
            let appearance = async {
                if appearance_visible {
                    let (name, profile) = tokio::join!(
                        client.invoke(&f::help::GetPeerColors { hash: 0 }),
                        client.invoke(&f::help::GetPeerProfileColors { hash: 0 }),
                    );
                    (
                        name.ok().and_then(|data| super::name_color::catalog(data, super::name_color::Tab::Name).ok()).unwrap_or_default(),
                        profile.ok().and_then(|data| super::name_color::catalog(data, super::name_color::Tab::Profile).ok()).unwrap_or_default(),
                    )
                } else {
                    (Vec::new(), Vec::new())
                }
            };
            let all_invites = async {
                if settings.edit_type {
                    super::group_admin::invite_links::count_all(client, peer).await.ok()
                } else { None }
            };
            let (count, limits, (name_colors, profile_colors), all_invites) = tokio::join!(async {
                if invites.is_some() { super::group_admin::invite_count(client, peer).await.ok() } else { None }
            }, config, appearance, all_invites);
            settings.all_invites = all_invites;
            settings.name_colors = name_colors;
            settings.profile_colors = profile_colors;
            if let Some(group) = invites {
                group.invite_count = count;
            }
            settings.charge = Charge::from_config(&limits);
            if let Some(level) = limits.get("channel_autotranslation_level_min").copied() {
                settings.autotranslation_level = level;
            }
            if let Some(min) = limits.get("forum_upgrade_participants_min").copied() {
                settings.topics_min_members = min;
            }
            settings.can_post &= limits.get("starref_connect_allowed") == Some(&1);
            Ok(Page::Manage(settings))
        }
        Request::Group(request) => super::group_admin::run(client, peer, request).await.map(Page::Group),
        Request::Discussion(action) => Ok(Page::Discussion(discussion::load(client,peer,action).await?)),
        Request::Save(changes) => save(client, peer, changes).await,
        Request::Stories(before) => archive::load(client, peer, before).await.map(Page::Stories),
        Request::Publications{album,offset} => archive::albums::read(client,peer,album,offset).await.map(Page::Publications),
        Request::EditAlbum{ edit, .. } => archive::albums::save(client,peer,edit).await.map(Page::AlbumSaved),
        Request::ArchiveCover(story) => super::stories::cover_media(client, (*story.media).clone())
            .await.map(Page::ArchiveCover),
        Request::ChangeStories { update, .. } => archive::update(client, peer, update).await.map(Page::StoriesChanged),
        Request::Boost => {
            let (mut data, features) = tokio::try_join!(boost_status(client, peer), async {
                Ok(boost_features(client, peer).await)
            })?;
            data.features = Some(features);
            Ok(Page::Boost(data))
        }
        Request::BeginBoost => begin_boost(client, peer).await,
        Request::ApplyBoost { slots } => transfer_boosts(client, peer, slots).await,
        Request::Poll(draft) => {
            let media = poll_input(client,peer,&draft).await?;
            publish_media(client, peer, media.into(), draft.caption(), draft.silent, thread, current).await
        }
        Request::PollLimits => {
            let (config,names)=tokio::join!(config_numbers(client),async {
                if peer.id.kind()!=PeerKind::Channel{return Vec::new();}
                let get=f::help::GetCountriesList{lang_code:String::new(),hash:0};
                let Ok(e::help::CountriesList::List(list))=client.invoke(&get).await else{return Vec::new()};
                list.countries.into_iter().filter_map(|e::help::Country::Country(entry)|
                    (!entry.hidden).then_some((entry.iso2,entry.default_name))
                ).collect()
            });
            Ok(Page::PollLimits {
                answers: config
                    .get("poll_answers_max")
                    .copied()
                    .unwrap_or(12)
                    .clamp(2, 32) as usize,
                names,
                countries: config.get("poll_countries_max").copied().unwrap_or(12).clamp(0, 256) as usize,
            })
        }
        Request::Call => Ok(Page::Call(call(client, peer).await?)),
        Request::StreamCredentials => {
            let e::phone::GroupCallStreamRtmpUrl::Url(result) = client
                .invoke(&f::phone::GetGroupCallStreamRtmpUrl {
                    live_story: false,
                    peer: peer.into(),
                    revoke: false,
                })
                .await?;
            Ok(Page::StreamCredentials { url: result.url, key: result.key })
        }
        Request::StartCall { title, date, nonce, rtmp } => {
            let current = call(client, peer).await?;
            ensure!(
                !current.live && current.can_start,
                "Запуск трансляции недоступен"
            );
            client
                .invoke(&f::phone::CreateGroupCall {
                    rtmp_stream: rtmp,
                    peer: peer.into(),
                    random_id: nonce,
                    title: (!title.trim().is_empty()).then(|| title.trim().into()),
                    schedule_date: date,
                })
                .await?;
            Ok(Page::Call(call(client, peer).await?))
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ChecklistLimits {
    pub items: usize,
    pub title: usize,
    pub item: usize,
}

#[derive(Clone, Debug)]
pub struct ChecklistDraft {
    pub(crate) marks: FormText,
    pub title: String,
    pub items: Vec<String>,
    pub others_can_append: bool,
    pub others_can_complete: bool,
    pub limits: ChecklistLimits,
    pub silent: bool,
}

impl Default for ChecklistDraft {
    fn default() -> Self {
        Self {
            title: String::new(),
            marks: Default::default(),
            items: vec![String::new()],
            others_can_append: true,
            others_can_complete: true,
            limits: ChecklistLimits {
                items: 30,
                title: 32,
                item: 64,
            },
            silent: false,
        }
    }
}

impl ChecklistDraft {
    pub fn valid(&self) -> bool {
        let count = self
            .items
            .iter()
            .filter(|item| !item.trim().is_empty())
            .count();
        !self.title.trim().is_empty()
            && self.title.trim().encode_utf16().count() <= self.limits.title
            && (1..=self.limits.items).contains(&count)
            && self
                .items
                .iter()
                .all(|item| item.trim().encode_utf16().count() <= self.limits.item)
    }

    pub(super) fn media(&self) -> Result<t::InputMediaTodo> {
        ensure!(
            self.valid(),
            "Введите название и хотя бы одну задачу в пределах лимита"
        );
        let list = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| !item.trim().is_empty())
            .enumerate()
            .map(|(i, (original, item))| {
                t::TodoItem {
                    id: i as i32 + 1,
                    title: self.marks.tl(FormField::Item(original), item),
                }
                .into()
            })
            .collect();
        Ok(t::InputMediaTodo {
            todo: t::TodoList {
                title: self.marks.tl(FormField::Title, &self.title),
                list,
                others_can_append: self.others_can_append,
                others_can_complete: self.others_can_complete,
            }
            .into(),
        })
    }
}

pub fn received_checklist(media: &t::MessageMediaToDo) -> (String, Box<crate::model::Checklist>) {
    let e::TodoList::List(raw) = &media.todo;
    let e::TextWithEntities::Entities(title) = &raw.title;
    let done: std::collections::HashSet<_> = media
        .completions
        .iter()
        .flatten()
        .map(|e::TodoCompletion::Completion(value)| value.id)
        .collect();
    let items = raw
        .list
        .iter()
        .map(|e::TodoItem::Item(item)| {
            let e::TextWithEntities::Entities(title) = &item.title;
            crate::model::ChecklistItem {
                id: item.id,
                title: title.text.clone(),
                done: done.contains(&item.id),
            }
        })
        .collect();
    (
        title.text.clone(),
        Box::new(crate::model::Checklist {
            items,
            others_can_append: raw.others_can_append,
            others_can_complete: raw.others_can_complete,
        }),
    )
}

#[cfg(test)]
#[test]
fn checklist_roundtrip_keeps_permissions_and_completed_ids() {
    let draft = ChecklistDraft {
        title: " Список ".into(),
        items: vec!["Уборка".into(), "".into(), "Покупки".into()],
        others_can_append: false,
        ..Default::default()
    };
    let media = draft.media().unwrap();
    let (title, list) = received_checklist(&t::MessageMediaToDo {
        todo: media.todo,
        completions: Some(vec![
            t::TodoCompletion {
                id: 2,
                completed_by: t::PeerUser { user_id: 1 }.into(),
                date: 0,
            }
            .into(),
        ]),
    });
    assert_eq!(title, "Список");
    assert!(!list.others_can_append && list.others_can_complete);
    assert_eq!(
        list.items
            .iter()
            .map(|task| (task.id, task.done))
            .collect::<Vec<_>>(),
        [(1, false), (2, true)]
    );
}

pub(super) async fn poll_input(client: &Client, peer: PeerRef, draft: &PollDraft) -> Result<t::InputMediaPoll> {
    ensure!(
        draft.valid(),
        "Введите вопрос и хотя бы два варианта ответа"
    );
    let mut media = draft.media();
    if let Some(attachment) = &draft.attachment {
        media.attached_media = Some(attachment.input(client, peer).await?);
    }
    if media.correct_answers.is_some() && let Some(attachment) = &draft.solution_attachment {
        media.solution_media = Some(attachment.input(client, peer).await?);
    }
    let e::Poll::Poll(poll) = &mut media.poll;
    for ((index, _), answer) in draft
        .answers
        .iter()
        .enumerate()
        .filter(|(index, _)| draft.answer_used(*index))
        .zip(&mut poll.answers)
    {
        if let Some(attachment) = draft.answer_media.get(&index)
            && let e::PollAnswer::InputPollAnswer(answer) = answer
        {
            answer.media = Some(attachment.input(client, peer).await?);
        }
    }
    Ok(media)
}

async fn publish_media(
    client: &Client, peer: PeerRef, media: e::InputMedia, text: crate::text::entities::TextWithEntities, silent: bool,
    thread: Option<ComposeTarget>,
    current: &(dyn Fn(i64, u64) -> bool + Sync),
) -> Result<Page> {
    if let Some(ComposeTarget { root, reply, author }) = thread {
        let send_as = author.map(|a| a.for_peer(peer, current)).transpose()?;
        let sent = super::forum::send_media(client, peer, super::forum::reply(root,reply), media,
            &text, None, silent, send_as)
            .await.map_err(anyhow::Error::msg)?.context("Сообщение не найдено")?;
        let mut message = super::convert_message(&sent);
        if root!=super::forum::GENERAL{message.forum_topic_id = Some(root);}
        return Ok(Page::Published(message));
    }
    let entities = super::entities::to_tl(&text);
    let mut input = InputMessage::new().media(media).text(text.text).silent(silent);
    if let Some(entities) = entities {
        input = input.fmt_entities(entities);
    }
    let sent = client.send_message(peer, input).await?;
    Ok(Page::Published(super::convert_message(&sent)))
}

pub(super) async fn config_numbers(client: &Client) -> HashMap<String, i32> {
    let Ok(e::help::AppConfig::Config(config)) =
        client.invoke(&f::help::GetAppConfig { hash: 0 }).await
    else {
        return Default::default();
    };
    let e::Jsonvalue::JsonObject(root) = config.config else {
        return Default::default();
    };
    root.value
        .into_iter()
        .filter_map(|e::JsonobjectValue::JsonObjectValue(entry)| {
            if matches!(entry.key.as_str(),"starref_connect_allowed"|"starref_program_allowed"|"giveaway_gifts_purchase_available"|"channel_revenue_withdrawal_enabled")
                && let e::Jsonvalue::JsonBool(value) = entry.value
            {
                return Some((entry.key, i32::from(value.value)));
            }
            let e::Jsonvalue::JsonNumber(number) = entry.value else {
                return None;
            };
            number
                .value
                .is_finite()
                .then_some((entry.key, number.value as i32))
        })
        .collect()
}

pub(super) async fn full(
    client: &Client,
    peer: PeerRef,
) -> Result<(Option<t::ChannelFull>, Option<t::ChatFull>, Vec<e::Chat>)> {
    let e::messages::ChatFull::Full(data) = if peer.id.kind() == PeerKind::Channel {
        client
            .invoke(&f::channels::GetFullChannel {
                channel: peer.into(),
            })
            .await?
    } else {
        ensure!(
            peer.id.kind() == PeerKind::Chat,
            "Эта операция доступна в канале или группе"
        );
        client
            .invoke(&f::messages::GetFullChat {
                chat_id: peer.id.bare_id_unchecked(),
            })
            .await?
    };
    let chats = data.chats;
    Ok(match data.full_chat {
        e::ChatFull::ChannelFull(info) => (Some(info), None, chats),
        e::ChatFull::Full(info) => (None, Some(info), chats),
        _ => (None, None, chats),
    })
}

pub(super) async fn manage(client: &Client, peer: PeerRef) -> Result<Manage> {
    let (full, basic, chats) = full(client, peer).await?;
    if let Some(info) = basic {
        return basic::settings(peer, info, &chats);
    }
    let full = full.context("Настройки канала недоступны")?;
    let channel = chats
        .iter()
        .find_map(|chat| match chat {
            e::Chat::Channel(c) if c.id == full.id => Some(c),
            _ => None,
        })
        .context("Канал недоступен")?;
    let raw = Peer::from_raw(client, e::Chat::Channel(channel.clone()));
    let rights = super::channel_tools::menu_rights(&raw).context("Настройки канала недоступны")?;
    ensure!(rights.manage, "У вас нет прав для управления");
    let mut group = super::group_admin::settings(channel, &full);
    if let Some(g)=group.as_mut() && let Some(Some(id))=g.community {
        g.linked_peer=super::group_admin::linked_community(client,&chats,Some(id));
    }
    let edit_discussion = discussion::editable(channel, &rights, full.hidden_prehistory,
        group.as_ref().is_some_and(|g| g.history_hidden.is_some()));
    let (public_name, usernames) = usernames::List::parse(channel);
    Ok(Manage {
        peer,
        group,
        title: channel.title.clone(),
        about: full.about,
        info: rights.edit_info,
        broadcast: channel.broadcast,
        signatures: channel.signatures,
        profiles: channel.signature_profiles,
        autotranslation: (channel.broadcast && rights.edit_info).then_some(channel.autotranslation),
        autotranslation_level: 3,
        level: channel.level.unwrap_or(0),
        can_post: channel.broadcast && rights.poll,

        usernames,
        primary_invite: full.exported_invite.as_ref().and_then(|invite| match invite {
            e::ExportedChatInvite::ChatInviteExported(invite) if !invite.revoked => Some(invite.clone()),
            _ => None,
        }),
        all_invites: None,
        join_to_write: (channel.megagroup && full.linked_chat_id.is_some()).then_some(channel.join_to_send),
        join_request: channel.join_request,
        apply_join_request_to_invites: false,
        has_location: channel.has_geo,
        forum: channel.forum,
        topics_min_members: 200,
        name_color: peer_color_index(channel.color.as_ref()),
        profile_color: peer_color_index(channel.profile_color.as_ref()),
        name_colors: Vec::new(),
        profile_colors: Vec::new(),
        creator: rights.creator,
        protected: channel.noforwards,
        public_name,
        edit_type: rights.creator,
        photo: None,
        charge: Charge::default(),
        discussion: discussion::linked(client,&chats,full.linked_chat_id).await,
        edit_discussion,
        direct_price: rights
            .edit_info
            .then(|| {
                if !channel.broadcast {
                    return None;
                }
                if !channel.broadcast_messages_allowed {
                    return Some(-1);
                }
                let price = chats
                    .iter()
                    .find_map(|chat| match chat {
                        e::Chat::Channel(c) if Some(c.id) == channel.linked_monoforum_id => {
                            c.send_paid_messages_stars
                        }
                        _ => None,
                    })
                    .or(channel.send_paid_messages_stars)
                    .or(full.send_paid_messages_stars);
                Some(price.unwrap_or(0))
            })
            .flatten(),
    })
}

fn peer_color_index(color: Option<&e::PeerColor>) -> Option<i32> {
    match color {
        Some(e::PeerColor::Color(color)) => color.color,
        _ => None,
    }
}

async fn save(client: &Client, peer: PeerRef, mut changes: Changes) -> Result<Page> {
    if changes.is_empty() {
        return Ok(Page::Saved);
    }
    let mut original = manage(client, peer).await?;
    // manage() only loads peer data. Re-read the same appConfig limits as
    // the editor before applying any changes, including the group price.
    if changes.direct_price.is_some() || changes.group_restrictions.as_ref().is_some_and(|g| g.paid > 0) {
        original.charge = Charge::from_config(&config_numbers(client).await);
    }
    if let Some(order) = &changes.username_order {
        order.check(&original, changes.public_name.as_deref())?;
    }
    if let Some(change) = changes.discussion {
        change.rpc(&original)?;
    }
    if let Some(price) = changes.direct_price {
        ensure!(
            original.broadcast && original.direct_price.is_some() && (-1..=i64::from(original.charge.max)).contains(&price),
            "Сообщения каналу недоступны"
        );
    }
    ensure!(
        original.info || (changes.title.is_none() && changes.about.is_none() && changes.photo.is_none()),
        "У вас нет прав для изменения информации"
    );
    ensure!(
        changes.signatures.is_none() || (original.broadcast && original.info),
        "У вас нет прав для изменения подписей"
    );
    ensure!(
        changes.autotranslation.is_none() || original.autotranslation.is_some(),
        "У вас нет прав для изменения перевода"
    );
    ensure!(
        original.edit_type || (changes.public_name.is_none() && changes.protected.is_none()
            && changes.join_to_write.is_none() && changes.join_request.is_none()),
        "У вас нет прав для изменения типа"
    );
    ensure!(changes.title.as_ref().is_none_or(|t| !t.trim().is_empty() && t.encode_utf16().count()<=128),
        "Введите название до 128 символов");
    let basic = peer.id.kind() == PeerKind::Chat;
    if let Some(next) = &changes.group_restrictions {
        let group = original.group.as_ref().context("Группа недоступна")?;
        let current = group.restrictions.as_ref().context("У вас нет прав для изменения разрешений")?;
        ensure!(changes.previous_restrictions.as_ref()==Some(current),
            "Разрешения изменились. Откройте настройки группы заново.");
        use super::group_admin::permissions::Bans;
        let locks=group.permission_locks;
        let before=Bans::read(&current.rights);
        let after=Bans::read(&next.rights);
        let mut permitted=current.rights.clone();
        after.write(&mut permitted);
        ensure!((current.rights==next.rights || permitted==next.rights)
            && after.preserves_locked(before,locks)
            && (!basic || original.creator || (current.slowmode,current.boosts,current.paid)==(next.slowmode,next.boosts,next.paid))
            && (group.paid_available || current.paid==next.paid)
            && matches!(next.slowmode,0|5|10|30|60|300|900|3600)
            && (0..=5).contains(&next.boosts)
            && (current.paid==next.paid || (0..=i64::from(original.charge.max)).contains(&next.paid)),
            "Недоступные разрешения группы");
    }
    if basic {
        ensure!(changes.discussion.is_none() && changes.direct_price.is_none() && changes.join_to_write.is_none(),
            "Для этой группы настройка недоступна");
        let group = original.group.as_ref().context("Группа недоступна")?;
        ensure!((changes.topics.is_none() || group.topics.is_some())
            && (changes.history_hidden.is_none() || group.history_hidden.is_some())
            && (changes.group_restrictions.is_none() || group.restrictions.is_some()),
            "У вас нет прав для этого действия");
        changes.topics = changes.topics.filter(|value|Some(*value)!=group.topics);
        changes.history_hidden = changes.history_hidden.filter(|value|Some(*value)!=group.history_hidden);
    }
    if let Some(username) = changes.public_name.as_deref().filter(|name| !name.is_empty() && *name != original.public_name) {
        ensure!(
            client.invoke(&f::channels::CheckUsername {
                channel: if basic {e::InputChannel::Empty} else {peer.into()}, username: username.into(),
            }).await?,
            "Эта ссылка уже занята"
        );
    }
    let photo = match changes.photo.take() {
        Some(upload) => Some(upload.chat_photo(client).await.map_err(anyhow::Error::msg)?),
        None => None,
    };
    if basic && basic::needs_upgrade(&changes) {
        let (group, target) = basic::upgrade(client,peer).await?;
        let result=async {
            let updated=manage(client,target).await?;
            apply_changes(client,target,updated,changes,photo).await
        }.await;
        // Migration already happened, including if a subsequent edit failed.
        return Ok(Page::Migrated{group,error:result.err().map(|e|format!("{e:#}"))});
    }
    apply_changes(client,peer,original,changes,photo).await?;
    Ok(Page::Saved)
}

async fn apply_changes(
    client:&Client, peer:PeerRef, original:Manage, changes:Changes, photo:Option<e::InputChatPhoto>,
) -> Result<()> {
    let basic = peer.id.kind() == PeerKind::Chat;
    if let Some(topics) = changes.topics.filter(|value| {
        original.group.as_ref().and_then(|group| group.topics) != Some(*value)
    }) {
        use super::group_admin::Topics;
        ensure!(original.group.as_ref().and_then(|group| group.topics).is_some(), "У вас нет прав для изменения тем");
        client.invoke(&f::channels::ToggleForum {
            channel: peer.into(), enabled: topics != Topics::Disabled, tabs: topics == Topics::Tabs, sidebar: false,
        }).await?;
    }
    if let Some(enabled) = changes.history_hidden.filter(|value| {
        original.group.as_ref().and_then(|group| group.history_hidden) != Some(*value)
    }) {
        ensure!(original.group.as_ref().and_then(|group| group.history_hidden).is_some(), "У вас нет прав для изменения видимости истории");
        client.invoke(&f::channels::TogglePreHistoryHidden { channel: peer.into(), enabled }).await?;
    }
    if let Some(settings) = changes.group_restrictions {
        let previous = original.group.as_ref().and_then(|group| group.restrictions.clone())
            .context("У вас нет прав для изменения разрешений")?;
        super::group_admin::save_restrictions(client, peer, previous, settings).await?;
    }
    if let Some(title) = changes.title.filter(|title| *title != original.title) {
        ensure!(
            !title.is_empty() && title.encode_utf16().count() <= 128,
            "Введите название до 128 символов"
        );
        if basic {
            client.invoke(&f::messages::EditChatTitle {chat_id:peer.id.bare_id_unchecked(), title}).await?;
        } else {
            client.invoke(&f::channels::EditTitle {channel:peer.into(), title}).await?;
        }
    }
    if let Some(about) = changes.about.filter(|about| *about != original.about) {
        ensure!(
            client
                .invoke(&f::messages::EditChatAbout {
                    peer: peer.into(),
                    about
                })
                .await?,
            "Telegram не сохранил описание"
        );
    }
    if let Some((signatures_enabled, profiles_enabled)) = changes
        .signatures
        .filter(|flags| *flags != (original.signatures, original.profiles))
    {
        client
            .invoke(&f::channels::ToggleSignatures {
                signatures_enabled,
                profiles_enabled: signatures_enabled && profiles_enabled,
                channel: peer.into(),
            })
            .await?;
    }
    if let Some(enabled) = changes.autotranslation.filter(|&value| Some(value) != original.autotranslation) {
        client.invoke(&f::channels::ToggleAutotranslation { channel: peer.into(), enabled }).await?;
    }
    if let Some(enabled) = changes
        .protected
        .filter(|enabled| *enabled != original.protected)
    {
        client
            .invoke(&f::messages::ToggleNoForwards {
                peer: peer.into(),
                enabled,
                request_msg_id: None,
            })
            .await?;
    }
    if let Some(order) = &changes.username_order {
        order.save(client, &original).await?;
    }
    if let Some(username) = changes
        .public_name
        .filter(|name| *name != original.public_name)
    {
        ensure!(original.edit_type, "Нельзя изменить ссылку этого канала");
        ensure!(
            client
                .invoke(&f::channels::UpdateUsername {
                    channel: peer.into(),
                    username
                })
                .await?,
            "Telegram не сохранил публичную ссылку"
        );
    }
    if let Some(enabled) = changes.join_to_write.filter(|&enabled| Some(enabled) != original.join_to_write) {
        ensure!(original.join_to_write.is_some(), "Для этой группы настройка недоступна");
        client.invoke(&f::channels::ToggleJoinToSend { channel: peer.into(), enabled }).await?;
    }
    if let Some((enabled, apply_to_invites)) = changes.join_request.filter(|&(enabled, _)| enabled != original.join_request) {
        client.invoke(&f::channels::ToggleJoinRequest {
            apply_to_invites, channel: peer.into(), enabled, guard_bot: None,
        }).await?;
    }
    if let Some(change) = changes.discussion {
        change.apply(client,&original).await?;
    }
    if let Some(price) = changes
        .direct_price
        .filter(|price| Some(*price) != original.direct_price)
    {

        client
            .invoke(&f::channels::UpdatePaidMessagesPrice {
                broadcast_messages_allowed: price >= 0,
                channel: peer.into(),
                send_paid_messages_stars: price.max(0),
            })
            .await?;
    }
    if let Some(photo) = photo {
        edit_photo(client, peer, photo).await?;
    }
    Ok(())
}

pub(super) async fn edit_photo(client: &Client, peer: PeerRef, photo: e::InputChatPhoto) -> Result<()> {
    match peer.id.kind() {
        grammers_session::types::PeerKind::Chat => {
            client.invoke(&f::messages::EditChatPhoto {chat_id:peer.id.bare_id_unchecked(), photo}).await?;
        }
        grammers_session::types::PeerKind::Channel => {
            client.invoke(&f::channels::EditPhoto {channel:peer.into(), photo}).await?;
        }
        _ => anyhow::bail!("Недоступный чат"),
    }
    Ok(())
}



async fn boost_status(client: &Client, peer: PeerRef) -> Result<Boost> {
    let e::premium::BoostsStatus::Status(status) = client
        .invoke(&f::premium::GetBoostsStatus { peer: peer.into() })
        .await?;
    Ok(Boost {
        link: status.boost_url,
        level: status.level,
        count: status.boosts,
        next: status.next_level_boosts,
        level_start: status.current_level_boosts,
        mine: status.my_boost_slots.map_or(0, |slots| slots.len()),
        features: None,
    })
}

fn boost_source(boost: &t::MyBoost) -> Option<i64> {
    boost
        .peer
        .clone()
        .map(PeerId::from)
        .and_then(PeerId::bot_api_dialog_id)
}

async fn begin_boost(client: &Client, target: PeerRef) -> Result<Page> {
    let e::premium::MyBoosts::Boosts(mine) = client.invoke(&f::premium::GetMyBoosts {}).await?;
    let now = chrono::Utc::now().timestamp();
    let target_id = target.id.bot_api_dialog_id();
    let mut already = false;
    let mut taken = Vec::new();
    for e::MyBoost::Boost(boost) in mine.my_boosts {
        if i64::from(boost.expires) <= now {
            continue;
        }
        let from = boost_source(&boost);
        let cooldown = boost.cooldown_until_date.unwrap_or_default();
        if from.is_none() && i64::from(cooldown) <= now {
            return apply_boosts(client, target, vec![boost.slot]).await;
        }
        if from == target_id {
            already = true;
        } else {
            taken.push((boost, from, cooldown));
        }
    }
    if taken.is_empty() {
        if !already {
            let me = client.get_me().await?;
            let e::User::User(account) = me.raw else {
                anyhow::bail!("Telegram не вернул текущий профиль");
            };
            if !account.premium {
                return Ok(Page::BoostOptions(BoostOptions::Premium));
            }
        }
        let settings = config_numbers(client).await;
        let result = if settings.get("boosts_per_sent_gift").copied().unwrap_or(0) > 0 {
            BoostOptions::Gift { already }
        } else if already {
            BoostOptions::Already
        } else {
            BoostOptions::GiftedNoBoosts
        };
        return Ok(Page::BoostOptions(result));
    }

    let peers: HashMap<_, _> = mine
        .chats
        .into_iter()
        .map(|chat| Peer::from_raw(client, chat))
        .chain(
            mine.users
                .into_iter()
                .map(|user| Peer::User(User::from_raw(client, user))),
        )
        .filter_map(|peer| Some((peer.id().bot_api_dialog_id()?, peer)))
        .collect();
    let mut slots: Vec<_> = taken
        .into_iter()
        .map(|(boost, from, cooldown)| {
            let source = from.and_then(|id| peers.get(&id));
            let title = match source {
                Some(Peer::User(user)) => user.full_name(),
                Some(peer) => peer.name().unwrap_or(" ").to_owned(),
                None => " ".into(),
            };
            BoostSlot {
                id: boost.slot,
                from,
                title,
                cooldown,
                expires: boost.expires,
                group: matches!(source, Some(Peer::Group(_))),
            }
        })
        .collect();
    slots.sort_by_key(|slot| {
        let cooldown = i64::from(slot.cooldown);
        if cooldown > now { cooldown } else { -cooldown }
    });
    Ok(Page::BoostOptions(BoostOptions::Transfer {
        slots,
        peers: peers.into_values().collect(),
    }))
}

async fn transfer_boosts(
    client: &Client,
    target: PeerRef,
    slots: Vec<(i32, Option<i64>)>,
) -> Result<Page> {
    ensure!(!slots.is_empty(), "Выберите голоса для передачи");
    let e::premium::MyBoosts::Boosts(mine) = client.invoke(&f::premium::GetMyBoosts {}).await?;
    let now = chrono::Utc::now().timestamp();
    let target_id = target.id.bot_api_dialog_id();
    let mut ids = HashSet::with_capacity(slots.len());
    ensure!(
        slots.iter().all(|&(slot, from)| {
            ids.insert(slot)
                && from != target_id
                && mine.my_boosts.iter().any(|e::MyBoost::Boost(boost)| {
                    boost.slot == slot
                        && boost_source(boost) == from
                        && i64::from(boost.expires) > now
                        && i64::from(boost.cooldown_until_date.unwrap_or_default()) <= now
                })
        }),
        "Голос уже использован или недоступен"
    );
    apply_boosts(
        client,
        target,
        slots.into_iter().map(|(id, _)| id).collect(),
    )
    .await
}

async fn apply_boosts(client: &Client, target: PeerRef, slots: Vec<i32>) -> Result<Page> {
    client
        .invoke(&f::premium::ApplyBoost {
            slots: Some(slots),
            peer: target.into(),
        })
        .await?;
    Ok(Page::Boost(boost_status(client, target).await?))
}

async fn boost_features(client: &Client, peer: PeerRef) -> BoostFeatures {
    let (settings, profile, name, themes) = tokio::join!(
        config_numbers(client),
        client.invoke(&f::help::GetPeerProfileColors { hash: 0 }),
        client.invoke(&f::help::GetPeerColors { hash: 0 }),
        client.invoke(&f::account::GetChatThemes { hash: 0 }),
    );
    let default_color = peer.id.bare_id().map(|id| id.rem_euclid(7) as i32);
    let profile_levels = if let Ok(e::help::PeerColors::Colors(colors)) = profile {
        colors
            .colors
            .into_iter()
            .filter_map(|e::help::PeerColorOption::Option(color)| {
                (0..64).contains(&color.color_id).then(|| {
                    if Some(color.color_id) == default_color {
                        (0, 0)
                    } else {
                        (
                            color.channel_min_level.unwrap_or_default(),
                            color.group_min_level.unwrap_or_default(),
                        )
                    }
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut name_levels = Vec::new();
    let mut link_levels = Vec::new();
    let mut group_name_levels = Vec::new();
    if let Ok(e::help::PeerColors::Colors(colors)) = name {
        for e::help::PeerColorOption::Option(color) in colors.colors {
            if !(0..64).contains(&color.color_id) {
                continue;
            }
            if let Some(level) = color.group_min_level {
                group_name_levels.push(level);
            }
            if let Some(level) = color.channel_min_level {
                link_levels.push(level);
                let patterned = color.color_id >= 7
                    && matches!(color.colors, Some(e::help::PeerColorSet::Set(colors)) if (2..=3).contains(&colors.colors.len()));
                if !patterned {
                    name_levels.push(level);
                }
            }
        }
    }
    let wallpapers_count = match themes {
        Ok(e::account::Themes::Themes(themes)) if !themes.themes.is_empty() => themes.themes.len(),
        _ => 8,
    };
    BoostFeatures {
        boosts_for_gift: settings.get("boosts_per_sent_gift").copied().unwrap_or(0),
        settings,
        profile_levels,
        name_levels,
        link_levels,
        group_name_levels,
        wallpapers_count,
    }
}

async fn call(client: &Client, peer: PeerRef) -> Result<Call> {
    let (channel, group, chats) = full(client, peer).await?;
    let can_start = chats
        .into_iter()
        .map(|chat| Peer::from_raw(client, chat))
        .find(|candidate| candidate.id() == peer.id)
        .and_then(|candidate| super::channel_tools::menu_rights(&candidate))
        .is_some_and(|rights| rights.manage_call);
    let Some(call) = channel
        .and_then(|c| c.call)
        .or_else(|| group.and_then(|g| g.call))
    else {
        return Ok(Call {
            can_start,
            ..Call::default()
        });
    };
    let access = call.clone();
    let e::phone::GroupCall::Call(result) = client
        .invoke(&f::phone::GetGroupCall { call, limit: 0 })
        .await?;
    let e::GroupCall::Call(active) = result.call else {
        return Ok(Call {
            can_start,
            ..Call::default()
        });
    };
    let invite = client
        .invoke(&f::phone::ExportGroupCallInvite {
            can_self_unmute: false,
            call: access,
        })
        .await
        .ok()
        .map(|e::phone::ExportedGroupCallInvite::Invite(invite)| invite.link);
    Ok(Call {
        live: true,
        can_start,
        title: active.title.unwrap_or_default(),
        scheduled: active.schedule_date,
        participants: active.participants_count,
        invite,
    })
}

#[test]
fn quiz_uses_input_answers_and_the_index_after_omitting_empty_options() {
    let poll = PollDraft {
        question: "  Вопрос ".into(),
        answers: vec!["Первый".into(), String::new(), "Второй".into()],
        correct: vec![2],
        multiple: false,
        ..Default::default()
    };
    assert!(poll.valid());
    let input = poll.media();
    assert_eq!(input.correct_answers, Some(vec![1]));
    let e::Poll::Poll(poll) = input.poll;
    assert_eq!(poll.answers.len(), 2);
    assert!(
        poll.answers
            .iter()
            .all(|item| matches!(item, e::PollAnswer::InputPollAnswer(_)))
    );
    assert!(poll.quiz && !poll.multiple_choice);
}

#[cfg(test)]
mod form_tests {
    use super::*;
    use crate::text::offsets::Utf16Range;

    fn marked(data:&mut FormText,key:FormField,id:i64)->String{
        let text="  🌙 Тест ".to_owned();
        let edit=data.edit(key);
        edit.update(&text);
        edit.push(Utf16Range::new(2,2),id);
        text
    }
    fn check(value:e::TextWithEntities,id:i64){
        let e::TextWithEntities::Entities(value)=value;
        assert_eq!(value.text,"🌙 Тест");
        let [e::MessageEntity::CustomEmoji(emoji)]=value.entities.as_slice()else{panic!("custom emoji lost")};
        assert_eq!((emoji.offset,emoji.length,emoji.document_id),(0,2,id));
    }
    #[test]
    fn poll_keeps_emoji_in_question_trimmed_caption_answers_and_solution(){
        let mut draft=PollDraft::default();
        draft.question=marked(&mut draft.marks,FormField::Title,321);
        draft.description=marked(&mut draft.marks,FormField::Description,322);
        draft.answers=vec!["Да".into(),"".into(),marked(&mut draft.marks,FormField::Item(2),323)];
        draft.solution=marked(&mut draft.marks,FormField::Solution,324);
        draft.correct=vec![2];
        assert!(draft.valid());
        assert_eq!(draft.caption().entities[0].range,Utf16Range::new(0,2));
        let input=draft.media();
        let e::Poll::Poll(poll)=input.poll;
        check(poll.question,321);
        assert_eq!(input.correct_answers,Some(vec![1]));
        let e::PollAnswer::InputPollAnswer(last)=poll.answers.last().unwrap()else{panic!()};
        check(last.text.clone(),323);
        check(t::TextWithEntities{text:input.solution.unwrap(),entities:input.solution_entities.unwrap()}.into(),324);
    }

    #[test]
    fn checklist_keeps_entity_positions_when_compacting_empty_tasks(){
        let mut draft=ChecklistDraft::default();
        draft.title=marked(&mut draft.marks,FormField::Title,11);
        draft.items=vec!["".into(),marked(&mut draft.marks,FormField::Item(1),12)];
        let e::TodoList::List(value)=draft.media().unwrap().todo;
        check(value.title,11);
        let e::TodoItem::Item(item)=value.list.into_iter().next().unwrap();
        assert_eq!(item.id,1);
        check(item.title,12);
    }

    #[test]
    fn poll_uses_utf16_limits_and_rejects_invalid_geography(){
        let mut draft=PollDraft{question:" 🌙".repeat(85),answers:vec!["1".into(),"2".into()],..Default::default()};
        assert!(draft.valid());
        draft.question.push('a');
        assert!(draft.valid());
        draft.question.push('b');
        assert!(!draft.valid());
        draft.question="Тест".into();
        draft.answer_limit=2;
        draft.countries=vec!["NL".into(),"US".into()];
        draft.country_limit=1;
        assert!(!draft.valid());
        draft.country_limit=2;
        assert!(draft.valid());
        draft.countries[0]="ABC".into();
        assert!(!draft.valid());
        draft.countries.clear();
        draft.correct.push(1);
        draft.solution="🌙".repeat(101);
        assert!(!draft.valid());
        draft.solution.pop();
        assert!(draft.valid());
    }
}
