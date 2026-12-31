//! AyuSectionBuilder::addCollapsibleToggle uses the localized checkbox
//! label in both the settings index and its deep link.
use super::AyuSettings;

#[derive(Clone, Copy)]
pub(crate) struct Check {
    pub title: &'static str,
    pub id: &'static str,
    pub read: fn(&AyuSettings) -> bool,
    pub write: fn(&mut AyuSettings, bool),
}

macro_rules! checks {
    ($group:ident: $len:literal, $key:literal, $invert:literal, { $($name:ident: $field:ident => $title:literal),+ $(,)? }) => {
        $(pub(crate) const $name: Check = Check {
            title: $title,
            id: concat!($key, "/", $title),
            read: |s| s.$field ^ $invert,
            write: |s, checked| s.$field = checked ^ $invert,
        };)+
        pub(crate) const $group: [Check; $len] = [$($name),+];
    };
}

checks!(SIMILAR_CHANNELS: 2, "similarChannels", false, {
    COLLAPSE: collapse_similar_channels => "Сворачивать похожие каналы при входе",
    HIDE_TAB: hide_similar_channels => "Скрыть вкладку с похожими каналами",
});
checks!(CONFIRMATIONS: 4, "confirmations", false, {
    STICKERS: sticker_confirmation => "Для стикеров",
    GIF: gif_confirmation => "Для GIF",
    VOICE: voice_confirmation => "Для голосовых сообщений",
    ROUND: round_confirmation => "Для видеосообщений",
});
checks!(BIGGER_WINDOW: 2, "biggerWindow", false, {
    HEIGHT: increase_webview_height => "Увеличить высоту",
    WIDTH: increase_webview_width => "Увеличить ширину",
});
// The group is titled "Hide", while the stored preferences mean "Show".
checks!(HIDE_REACTIONS: 3, "hideReactions", true, {
    CHANNELS: show_channel_reactions => "Каналы",
    GROUPS: show_group_reactions => "Группы",
    PRIVATE: show_private_chat_reactions => "Личные чаты",
});

pub(crate) fn find(id: &str) -> Option<&'static Check> {
    if !id.contains('/') {
        return None;
    }
    [
        SIMILAR_CHANNELS.as_slice(),
        CONFIRMATIONS.as_slice(),
        BIGGER_WINDOW.as_slice(),
        HIDE_REACTIONS.as_slice(),
    ]
    .into_iter()
    .flatten()
    .find(|item| item.id == id)
}
