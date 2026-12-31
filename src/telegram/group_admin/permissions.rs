//! Rights shown in the two AyuGram permission editors, in display order.
//! The protocol uses *bans*. The controls show the opposite, i.e. permissions.
use grammers_tl_types::{enums as e, types as t};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Rule {
    Text,
    Photos,
    Videos,
    Round,
    Music,
    Voice,
    Files,
    Stickers,
    Links,
    Polls,
    Reactions,
    Invite,
    Topics,
    Pin,
    Tag,
    Info,
}
use Rule::*;

pub const MEDIA: [Rule; 10] = [
    Photos, Videos, Round, Music, Voice, Files, Stickers, Links, Polls, Reactions,
];
pub const OTHER: [Rule; 5] = [Invite, Topics, Pin, Tag, Info];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bans(u16);

impl Bans {
    pub fn read(r: &t::ChatBannedRights) -> Self {
        // No legacy aggregate send_media/send_messages flags. Modern Telegram
        // sends independent flags (including send_plain) with those summaries.
        // send_inline is derived from stickers, see FixDependentRestrictions.
        let mut bans = Self::default();
        for (rule, denied) in [
            (Text, r.send_plain),
            (Photos, r.send_photos),
            (Videos, r.send_videos),
            (Round, r.send_roundvideos),
            (Music, r.send_audios),
            (Voice, r.send_voices),
            (Files, r.send_docs),
            (Stickers, r.send_stickers || r.send_games || r.send_gifs),
            (Links, r.embed_links || r.send_plain),
            (Polls, r.send_polls),
            (Reactions, r.send_reactions),
            (Invite, r.invite_users),
            (Topics, r.manage_topics),
            (Pin, r.pin_messages),
            (Tag, r.edit_rank),
            (Info, r.change_info),
        ] {
            bans.set(rule, denied);
        }
        bans
    }

    pub fn defaults(raw: Option<&e::ChatBannedRights>, public: bool) -> Self {
        let mut bans = raw
            .map(|e::ChatBannedRights::Rights(r)| Self::read(r))
            .unwrap_or_default();
        if public {
            bans.set(Info, true);
            bans.set(Pin, true);
        }
        bans
    }

    pub fn admin_locks(
        creator: bool,
        admin: Option<&t::ChatAdminRights>,
        public_or_linked: bool,
    ) -> Self {
        let mut locks = Self::default();
        locks.set(
            Pin,
            public_or_linked || !(creator || admin.is_some_and(|r| r.pin_messages)),
        );
        locks.set(
            Info,
            public_or_linked || !(creator || admin.is_some_and(|r| r.change_info)),
        );
        locks.set(Invite, !(creator || admin.is_some_and(|r| r.invite_users)));
        locks.set(Topics, !(creator || admin.is_some_and(|r| r.manage_topics)));
        locks
    }

    pub fn merge(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
    pub fn allowed(self, rule: Rule) -> bool {
        self.0 & (1 << rule as u8) == 0
    }
    pub fn contains(self, required: Self) -> bool {
        self.merge(required) == self
    }
    pub fn preserves_locked(self, previous: Self, locks: Self) -> bool {
        (self.0 ^ previous.0) & locks.0 == 0
    }
    pub fn restricts_sending(self) -> bool {
        !self.allowed(Text) || self.media_count() < MEDIA.len()
    }
    pub fn media_count(self) -> usize {
        MEDIA.iter().filter(|&&r| self.allowed(r)).count()
    }
    pub fn counts(self, forum: bool) -> (usize, usize) {
        let total = 15 + usize::from(forum);
        let count = self.media_count()
            + usize::from(self.allowed(Text))
            + OTHER
                .iter()
                .filter(|&&r| (forum || r != Topics) && self.allowed(r))
                .count();
        (count, total)
    }

    fn set(&mut self, rule: Rule, banned: bool) {
        let bit = 1 << rule as u8;
        if banned {
            self.0 |= bit;
        } else {
            self.0 &= !bit;
        }
    }

    pub fn allow(&mut self, rule: Rule, allowed: bool, locks: Self) {
        if !locks.allowed(rule) {
            return;
        }
        // Apply in both directions, only for user-initiated changes.
        if rule == Links && allowed {
            if !locks.allowed(Text) {
                return;
            }
            self.set(Text, false);
        }
        if rule == Text && !allowed {
            self.set(Links, true);
        }
        self.set(rule, !allowed);
    }

    pub fn write(self, r: &mut t::ChatBannedRights) {
        r.send_messages = false;
        r.send_media = false;
        r.send_plain = !self.allowed(Text);
        r.send_photos = !self.allowed(Photos);
        r.send_videos = !self.allowed(Videos);
        r.send_roundvideos = !self.allowed(Round);
        r.send_audios = !self.allowed(Music);
        r.send_voices = !self.allowed(Voice);
        r.send_docs = !self.allowed(Files);
        r.send_stickers = !self.allowed(Stickers);
        r.send_games = r.send_stickers;
        r.send_gifs = r.send_stickers;
        r.send_inline = r.send_stickers;
        r.embed_links = !self.allowed(Links);
        r.send_polls = !self.allowed(Polls);
        r.send_reactions = !self.allowed(Reactions);
        r.invite_users = !self.allowed(Invite);
        r.manage_topics = !self.allowed(Topics);
        r.pin_messages = !self.allowed(Pin);
        r.edit_rank = !self.allowed(Tag);
        r.change_info = !self.allowed(Info);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_summary_and_dependencies_are_bidirectional() {
        let mut bans = Bans::default();
        let free = Bans::default();
        bans.allow(Text, false, free);
        assert_eq!(bans.media_count(), 9);
        assert_eq!(bans.counts(false), (13, 15));
        bans.allow(Links, true, free);
        assert_eq!(bans.counts(true), (16, 16));
        for rule in MEDIA {
            bans.allow(rule, false, free);
        }
        assert!(bans.allowed(Text));
        assert_eq!(bans.media_count(), 0);
        let mut raw = super::super::unrestricted();
        bans.write(&mut raw);
        assert!(raw.send_stickers && raw.send_gifs && raw.send_games && raw.send_inline);
        assert!(!raw.send_messages && !raw.send_media && !raw.view_messages);
        assert_eq!(Bans::read(&raw), bans);
    }

    #[test]
    fn member_cannot_reenable_defaults_or_public_group_rights() {
        let mut raw = super::super::unrestricted();
        raw.send_plain = true;
        raw.send_inline = true;
        raw.send_messages = true;
        raw.send_media = true;
        let locks = Bans::defaults(Some(&raw.into()), true);
        let mut bans = locks;
        for rule in [Text, Links, Pin, Info] {
            bans.allow(rule, true, locks);
            assert!(!bans.allowed(rule));
        }
        assert!(bans.allowed(Stickers) && bans.allowed(Photos));
        assert!(bans.contains(locks));
        assert!(!Bans::default().contains(locks));
        assert_eq!(Bans::admin_locks(true, None, false), Bans::default());
        assert_eq!(Bans::admin_locks(false, None, false).counts(true), (12, 16));
    }
}
