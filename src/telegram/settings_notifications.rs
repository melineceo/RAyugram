pub(crate) mod tones;
pub(crate) mod reply;
pub(crate) mod exceptions;

use super::channel_tools::Tone;
use grammers_client::Client;
use grammers_tl_types as tl;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Private,
    Groups,
    Channels,
}
impl Category {
    pub fn title(self) -> &'static str {
        match self {
            Self::Private => "Личные чаты",
            Self::Groups => "Группы",
            Self::Channels => "Каналы",
        }
    }
    fn peer(self) -> tl::enums::InputNotifyPeer {
        match self {
            Self::Private => tl::enums::InputNotifyPeer::InputNotifyUsers,
            Self::Groups => tl::enums::InputNotifyPeer::InputNotifyChats,
            Self::Channels => tl::enums::InputNotifyPeer::InputNotifyBroadcasts,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub enum Change {
    MuteUntil(i32),
    Tone(Tone),
}

/// Preserve inheritance independently for each peer field. A zero mute
/// deadline explicitly enables alerts even if the whole category is muted.
#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub struct PeerValues {
    pub until:Option<i32>,
    pub tone:Option<Tone>,
}

impl PeerValues {
    pub fn parse(value:&tl::enums::PeerNotifySettings)->Self{
        let tl::enums::PeerNotifySettings::Settings(v)=value;
        Self{until:v.mute_until,tone:v.other_sound.as_ref().map(|sound|Tone::from_raw(Some(sound)))}
    }
    pub fn apply(&mut self,change:super::ChannelNotifyChange){
        use super::ChannelNotifyChange::*;
        match change{
            Sound(t)=>self.tone=Some(t),
            Muted(value)=>self.until=Some(if value{i32::MAX}else{0}),
            MutedUntil(until)=>self.until=Some(until),
            Reset=>*self=Self::default(),
            SilentPosts(_)=>{}
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Values {
    pub until: i32,
    pub tone: Tone,
}
impl Values {
    pub fn from_raw(raw: &tl::types::PeerNotifySettings) -> Self {
        Self {
            until: raw.mute_until.unwrap_or_default(),
            tone: Tone::from_raw(raw.other_sound.as_ref()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReactionAudience {
    None,
    Contacts,
    All,
}

impl ReactionAudience {
    pub fn from_raw(value: Option<tl::enums::ReactionNotificationsFrom>) -> Self {
        use tl::enums::ReactionNotificationsFrom as From;
        match value {
            Some(From::Contacts) => Self::Contacts,
            Some(From::All) => Self::All,
            None => Self::None,
        }
    }

    fn into_raw(self) -> Option<tl::enums::ReactionNotificationsFrom> {
        use tl::enums::ReactionNotificationsFrom as From;
        match self {
            Self::None => None,
            Self::Contacts => Some(From::Contacts),
            Self::All => Some(From::All),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum ExtraAction {
    Joined(Option<bool>),
    Reactions(Option<ReactionChange>),
    Tones,
}

#[derive(Clone, Copy, Debug)]
pub enum ReactionChange {
    Both(ReactionAudience),
    Messages(ReactionAudience),
    Polls(ReactionAudience),
    Preview(bool),
}

impl ReactionChange {
    fn apply(self, settings: &mut tl::types::ReactionsNotifySettings) {
        match self {
            Self::Both(value) => {
                settings.messages_notify_from = value.into_raw();
                settings.poll_votes_notify_from = value.into_raw();
            }
            Self::Messages(value) => settings.messages_notify_from = value.into_raw(),
            Self::Polls(value) => settings.poll_votes_notify_from = value.into_raw(),
            Self::Preview(value) => settings.show_previews = value,
        }
    }
}

#[test]
fn reaction_switch_preserves_story_audience_sound_and_previews() {
    let mut settings = tl::types::ReactionsNotifySettings {
        messages_notify_from: None,
        stories_notify_from: ReactionAudience::Contacts.into_raw(),
        poll_votes_notify_from: None,
        show_previews: false,
        sound: tl::enums::NotificationSound::None,
    };
    for choice in [ReactionAudience::All, ReactionAudience::None] {
        ReactionChange::Both(choice).apply(&mut settings);
        assert_eq!(
            ReactionAudience::from_raw(settings.messages_notify_from.clone()),
            choice
        );
        assert_eq!(
            ReactionAudience::from_raw(settings.poll_votes_notify_from.clone()),
            choice
        );
        assert_eq!(
            ReactionAudience::from_raw(settings.stories_notify_from.clone()),
            ReactionAudience::Contacts
        );
        assert!(!settings.show_previews);
        assert!(matches!(settings.sound, tl::enums::NotificationSound::None));
    }
}

#[derive(Clone, Debug)]
pub enum ExtraValues {
    Joined(bool),
    Reactions(tl::types::ReactionsNotifySettings),
    Tones(Vec<(i64, String)>),
}

pub async fn extra(client: &Client, action: ExtraAction) -> Result<ExtraValues, String> {
    use tl::functions::account as rpc;
    match action {
        ExtraAction::Joined(change) => {
            if let Some(enabled) = change {
                let updated = client
                    .invoke(&rpc::SetContactSignUpNotification { silent: !enabled })
                    .await
                    .map_err(|e| super::rpc_error(&e))?;
                if !updated {
                    return Err("Telegram не сохранил настройки уведомлений.".into());
                }
                return Ok(ExtraValues::Joined(enabled));
            }
            let silent = client
                .invoke(&rpc::GetContactSignUpNotification {})
                .await
                .map_err(|e| super::rpc_error(&e))?;
            Ok(ExtraValues::Joined(!silent))
        }
        ExtraAction::Reactions(change) => {
            use tl::enums::ReactionsNotifySettings::Settings;
            let Settings(mut settings) = client
                .invoke(&rpc::GetReactionsNotifySettings {})
                .await
                .map_err(|e| super::rpc_error(&e))?;
            if let Some(change) = change {
                change.apply(&mut settings);
                let Settings(updated) = client
                    .invoke(&rpc::SetReactionsNotifySettings {
                        settings: settings.into(),
                    })
                    .await
                    .map_err(|e| super::rpc_error(&e))?;
                settings = updated;
            }
            Ok(ExtraValues::Reactions(settings))
        }
        ExtraAction::Tones => super::channel_tools::saved_tones(client)
            .await
            .map(ExtraValues::Tones)
            .map_err(|e| super::rpc_error(&e)),
    }
}

pub fn input_settings(
    current: tl::types::PeerNotifySettings,
) -> tl::types::InputPeerNotifySettings {
    tl::types::InputPeerNotifySettings {
        silent: current.silent,
        mute_until: current.mute_until,
        show_previews: current.show_previews,
        sound: current.other_sound,
        stories_muted: current.stories_muted,
        stories_hide_sender: current.stories_hide_sender,
        stories_sound: current.stories_other_sound,
    }
}
pub async fn run(
    client: &Client,
    category: Category,
    change: Option<Change>,
) -> Result<Values, String> {
    let peer = category.peer();
    let tl::enums::PeerNotifySettings::Settings(raw) = client
        .invoke(&tl::functions::account::GetNotifySettings { peer: peer.clone() })
        .await
        .map_err(|e| super::rpc_error(&e))?;
    let mut values = Values::from_raw(&raw);
    let Some(change) = change else {
        return Ok(values);
    };
    let mut input = input_settings(raw);
    match change {
        Change::MuteUntil(until) => {
            values.until = until;
            input.mute_until = Some(values.until);
        }
        Change::Tone(tone) => {
            values.tone = tone;
            input.sound = Some(tone.into_raw());
        }
    }
    let updated = client
        .invoke(&tl::functions::account::UpdateNotifySettings {
            peer,
            settings: input.into(),
        })
        .await
        .map_err(|e| super::rpc_error(&e))?;
    if updated {
        Ok(values)
    } else {
        Err("Telegram не сохранил настройки уведомлений.".into())
    }
}
