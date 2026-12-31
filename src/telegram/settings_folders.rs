use super::filters::{ChatFilter, FilterKind, FilterPeer, FilterRules};
use grammers_client::Client;
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;
use std::collections::{BTreeMap, HashMap};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Membership {
    Automatic,
    Include,
    Exclude,
}

#[derive(Debug, Clone)]
pub struct FolderEdit {
    pub emoticon: Option<String>,
    pub color: Option<i32>,
    pub title_noanimate: bool,
    pub remove_pins: std::collections::BTreeSet<i64>,
    pub original: Option<ChatFilter>,
    pub title: String,
    pub(crate) title_data: crate::text::composer::DraftEmoji,
    pub rules: FilterRules,
    pub members: BTreeMap<i64, Membership>,
}

impl FolderEdit {
    pub fn new(original: Option<&ChatFilter>) -> Self {
        let title = original
            .map(|f| {
                let tl::enums::TextWithEntities::Entities(t) = &f.title;
                t.text.clone()
            })
            .unwrap_or_default();
        let title_data = original.map(|f| {
            let tl::enums::TextWithEntities::Entities(t) = &f.title;
            crate::text::composer::DraftEmoji::from_rich(&super::entities::from_tl(&t.text, &t.entities))
        }).unwrap_or_default();
        let rules = original
            .and_then(|f| match &f.kind {
                FilterKind::Rules(r) => Some(r.clone()),
                _ => None,
            })
            .unwrap_or_default();
        Self {
            original: original.cloned(),
            emoticon: original.and_then(|f| f.emoticon.clone()),
            color: original.and_then(|f| f.color),
            title_noanimate: original.is_some_and(|f| f.title_noanimate),
            remove_pins: Default::default(),
            title,
            title_data,
            rules,
            members: Default::default(),
        }
    }
    /// Keep Telegram's document IDs even when editing adjacent text or
    /// replacing one custom emoji with a different one with the same fallback.
    fn title_for_save(&self) -> tl::enums::TextWithEntities {
        use crate::text::offsets::{Utf16Range, utf16_len};
        let text = self.title.trim();
        let mut data = self.title_data.clone();
        data.update(&self.title);
        let start = utf16_len(&self.title) - utf16_len(self.title.trim_start());
        let rich = data.selection(Utf16Range::new(start, utf16_len(text)))
            .unwrap_or_else(|| crate::text::entities::TextWithEntities::plain(text));
        if let Some(original) = &self.original {
            let tl::enums::TextWithEntities::Entities(old) = &original.title;
            if old.text == text && crate::text::composer::DraftEmoji::from_rich(
                &super::entities::from_tl(text, &old.entities)
            ).spans() == rich.entities.as_slice() {
                return original.title.clone();
            }
        }
        let entities = super::entities::to_tl(&rich).unwrap_or_default();
        tl::types::TextWithEntities { text: rich.text, entities }.into()
    }

    pub fn ids(&self, selected: Membership) -> Vec<i64> {
        let mut seen = std::collections::HashSet::new();
        self.original.iter().flat_map(|f| f.pinned_peers.iter().chain(&f.include_peers)
            .chain(&f.exclude_peers).map(|p|p.chat_id)).chain(self.members.keys().copied())
            .filter(|id| seen.insert(*id) && self.membership(*id)==selected).collect()
    }

    pub fn change(&mut self, id: i64, target: Membership) {
        if target == Membership::Include {
            self.remove_pins.remove(&id);
        } else if self.original.as_ref().is_some_and(|f|f.pinned_peers.iter().any(|p|p.chat_id==id)) {
            self.remove_pins.insert(id);
        }
        self.members.insert(id,target);
    }

    pub fn membership(&self, id: i64) -> Membership {
        self.members.get(&id).copied().unwrap_or_else(|| {
            let Some(f) = &self.original else {
                return Membership::Automatic;
            };
            if f.exclude_peers.iter().any(|p| p.chat_id == id) {
                Membership::Exclude
            } else if f
                .include_peers
                .iter()
                .chain(&f.pinned_peers)
                .any(|p| p.chat_id == id)
            {
                Membership::Include
            } else {
                Membership::Automatic
            }
        })
    }
}

mod arrangement;
pub use arrangement::Recommendation;
mod links;
pub use links::{Request, Outcome, Invite, save};

fn prepare(
    account: i64,
    peers: &HashMap<i64, PeerRef>,
    filters: &[tl::enums::DialogFilter],
    edit: FolderEdit,
    delete: bool,
) -> Result<tl::functions::messages::UpdateDialogFilter, String> {
    use tl::enums::DialogFilter as F;
    let id_of = |f: &F| match f {
        F::Default => 0,
        F::Filter(f) => f.id,
        F::Chatlist(f) => f.id,
    };
    let edited_title = edit.title_for_save();
    let mut filter = if let Some(old) = &edit.original {
        let raw = filters
            .iter()
            .find(|f| id_of(f) == old.id)
            .ok_or("Папка больше не существует.")?;
        if old.id == 0 {
            return Err("Папка «Все чаты» управляется Telegram.".into());
        }
        if &ChatFilter::from_tl(raw.clone(), account) != old {
            return Err("Папка изменилась на другом устройстве. Откройте редактор заново.".into());
        }
        raw.clone()
    } else {
        if delete {
            return Err("Папка ещё не создана.".into());
        }
        let id = (2..=i32::MAX)
            .find(|id| filters.iter().all(|f| id_of(f) != *id))
            .ok_or("Нет доступного номера папки.")?;
        F::Filter(tl::types::DialogFilter {
            contacts: false,
            non_contacts: false,
            groups: false,
            broadcasts: false,
            bots: false,
            exclude_muted: false,
            exclude_read: false,
            exclude_archived: false,
            title_noanimate: false,
            id,
            title: edited_title.clone(),
            emoticon: None,
            color: None,
            pinned_peers: vec![],
            include_peers: vec![],
            exclude_peers: vec![],
        })
    };
    let id = id_of(&filter);
    if delete {
        if !matches!(filter, F::Filter(_)) {
            return Err("Для общей папки требуется управление ссылкой.".into());
        }
        return Ok(tl::functions::messages::UpdateDialogFilter { id, filter: None });
    }
    if edit.title.trim().is_empty() || edit.title.trim().graphemes(true).count() > 12 {
        return Err("Название папки должно содержать от 1 до 12 символов.".into());
    }
    let (title, emoticon, color, noanimate, pinned, included, mut excluded) = match &mut filter {
        F::Filter(f) => (&mut f.title,&mut f.emoticon,&mut f.color,&mut f.title_noanimate,
            &mut f.pinned_peers,&mut f.include_peers,Some(&mut f.exclude_peers)),
        F::Chatlist(f) => {
            if edit.rules != FilterRules::default() {
                return Err("В общей папке нельзя использовать типы чатов.".into());
            }
            (&mut f.title,&mut f.emoticon,&mut f.color,&mut f.title_noanimate,
                &mut f.pinned_peers,&mut f.include_peers,None)
        }
        F::Default => unreachable!(),
    };
    *title = edited_title;
    *emoticon = edit.emoticon;
    *color = edit.color;
    *noanimate = edit.title_noanimate;
    let peer_id = |p: &tl::enums::InputPeer| FilterPeer::from_input(p.clone(), account).map(|p|p.chat_id);
    for (id, membership) in edit.members {
        let matches = |p:&tl::enums::InputPeer| peer_id(p) == Some(id);
        if pinned.iter().any(matches) && !edit.remove_pins.contains(&id) {
            continue;
        }
        if (membership == Membership::Include && included.iter().any(matches))
            || (membership == Membership::Exclude && excluded.as_ref().is_some_and(|e| e.iter().any(matches))) {
            continue;
        }
        let existing = included.iter().chain(pinned.iter())
            .chain(excluded.as_ref().into_iter().flat_map(|v| v.iter())).find(|p|matches(p)).cloned();
        included.retain(|p|!matches(p));
        pinned.retain(|p|!matches(p));
        if let Some(v) = excluded.as_mut() { v.retain(|p|!matches(p)); }
        let target = match membership {
            Membership::Automatic => continue,
            Membership::Include => &mut *included,
            Membership::Exclude => excluded.as_deref_mut().ok_or("В общей папке нельзя добавлять исключения.")?,
        };
        target.push(existing.or_else(|| peers.get(&id).copied().map(Into::into))
            .ok_or("Telegram ещё не загрузил выбранный чат.")?);
    }
    if excluded.is_none() && included.is_empty() && pinned.is_empty() {
        return Err("Добавьте чаты в папку.".into());
    }
    if let F::Filter(f) = &mut filter {
        let r = edit.rules;
        f.contacts = r.contacts;
        f.non_contacts = r.non_contacts;
        f.groups = r.groups;
        f.broadcasts = r.broadcasts;
        f.bots = r.bots;
        f.exclude_muted = r.exclude_muted;
        f.exclude_read = r.exclude_read;
        f.exclude_archived = r.exclude_archived;
        if ![f.contacts, f.non_contacts, f.groups, f.broadcasts, f.bots]
            .into_iter()
            .any(|v| v)
            && f.include_peers.is_empty()
            && f.pinned_peers.is_empty()
        {
            return Err("Добавьте чаты или выберите хотя бы один тип чатов.".into());
        }
        if f.contacts
            && f.non_contacts
            && f.groups
            && f.broadcasts
            && f.bots
            && f.exclude_archived
            && !f.exclude_read
            && !f.exclude_muted
            && f.include_peers.is_empty()
            && f.exclude_peers.is_empty()
            && f.pinned_peers.is_empty()
        {
            return Err("Эти правила совпадают с папкой «Все чаты».".into());
        }
    }
    Ok(tl::functions::messages::UpdateDialogFilter {
        id,
        filter: Some(filter),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(id: i64) -> tl::enums::InputPeer {
        tl::types::InputPeerUser {
            user_id: id,
            access_hash: 100 + id,
        }
        .into()
    }

    #[test]
    fn new_and_existing_titles_preserve_custom_document_and_utf16_offset() {
        use crate::text::offsets::Utf16Range;
        let build = |edit, filters: &[tl::enums::DialogFilter]| {
            prepare(123, &HashMap::new(), filters, edit, false).unwrap().filter.unwrap()
        };
        let mut draft = FolderEdit::new(None);
        draft.rules.groups = true;
        draft.title = "  🎨🐈 ".into();
        draft.title_data.update(&draft.title);
        draft.title_data.push(Utf16Range::new(4,2), 91);
        draft.title_noanimate = true;
        let raw = build(draft, &[]);
        let original = ChatFilter::from_tl(raw.clone(), 123);
        let mut edit = FolderEdit::new(Some(&original));
        assert!(edit.title_noanimate);
        assert_eq!(edit.title_data.spans()[0].range, Utf16Range::new(2, 2));
        edit.title.insert(0, 'Я');
        edit.title_data.update(&edit.title);
        edit.title_data.replace(&edit.title, Utf16Range::new(3,2), 2);
        edit.title_data.push(Utf16Range::new(3,2), 92);
        edit.title_noanimate = false;
        let tl::enums::DialogFilter::Filter(f) = build(edit, &[raw]) else { panic!() };
        assert!(!f.title_noanimate);
        let tl::enums::TextWithEntities::Entities(t) = f.title;
        assert_eq!(t.text, "Я🎨🐈");
        assert!(matches!(&t.entities[..], [tl::enums::MessageEntity::CustomEmoji(e)]
            if (e.document_id, e.offset, e.length) == (92,3,2)));
    }

    #[test]
    fn folder_menu_does_not_replace_automatic_rules_with_extra_members() {
        use crate::telegram::{filters::test_filter_dialog, history_menu::update_filter_membership};
        let chat: tl::enums::InputPeer = tl::types::InputPeerChat { chat_id: 72 }.into();
        let dialog = test_filter_dialog(-72);
        let input = PeerRef::from(&chat);
        let mut draft = FolderEdit::new(None);
        draft.title = "Группы".into();
        draft.rules.groups = true;
        let mut filter = prepare(123, &HashMap::new(), &[], draft, false).unwrap().filter.unwrap();
        let change = |f: &mut tl::enums::DialogFilter, add|
            update_filter_membership(f, 123, input, &dialog, add);
        let original = filter.clone();
        change(&mut filter, false).unwrap();
        assert!(!ChatFilter::from_tl(filter.clone(), 123).contains(&dialog));
        change(&mut filter, true).unwrap();
        assert_eq!(filter, original, "rejoining the automatic category removes only the exception");
        let tl::enums::DialogFilter::Filter(f) = &mut filter else { panic!() };
        f.groups = false;
        f.exclude_muted = true;
        f.pinned_peers = vec![chat.clone()];
        let before = filter.clone();
        assert!(change(&mut filter, false).is_err());
        assert_eq!(filter, before);
        let tl::enums::DialogFilter::Filter(f) = &mut filter else { panic!() };
        f.include_peers = vec![peer(57)];
        let mut mismatched = test_filter_dialog(-73);
        assert!(update_filter_membership(&mut filter,123,input,&mismatched,false).is_err());
        mismatched.chat_id = -72;
        change(&mut filter, false).unwrap();
        let tl::enums::DialogFilter::Filter(f) = &filter else { panic!() };
        assert_eq!(f.include_peers,vec![peer(57)]);
        assert!(f.pinned_peers.is_empty() && f.exclude_peers.is_empty());
        change(&mut filter, true).unwrap();
        assert!(ChatFilter::from_tl(filter,123).contains(&mismatched));
    }

    #[test]
    fn folder_mutations_preserve_raw_metadata_and_detect_server_changes() {
        let mut draft = FolderEdit::new(None);
        draft.title = "Работа".into();
        draft.rules.groups = true;
        let empty = HashMap::new();
        let created = prepare(123, &empty, &[], draft, false).unwrap();
        assert_eq!(created.id, 2);
        let Some(tl::enums::DialogFilter::Filter(mut f)) = created.filter else {
            panic!()
        };
        f.pinned_peers.push(peer(7));
        f.include_peers.push(peer(91));
        f.include_peers.push(tl::enums::InputPeer::Empty);
        f.emoticon = Some("💼".into());
        f.color = Some(4);
        f.title_noanimate = true;
        let tl::enums::TextWithEntities::Entities(t) = &mut f.title;
        t.entities.push(
            tl::types::MessageEntityBold {
                offset: 0,
                length: 6,
            }
            .into(),
        );
        let raw: tl::enums::DialogFilter = f.clone().into();
        let original = ChatFilter::from_tl(raw.clone(), 123);
        let mut edit = FolderEdit::new(Some(&original));
        edit.members.insert(91, Membership::Exclude);
        edit.members.insert(7, Membership::Automatic);
        let request =
            prepare(123, &empty, std::slice::from_ref(&raw), edit.clone(), false).unwrap();
        let Some(tl::enums::DialogFilter::Filter(after)) = request.filter else {
            panic!()
        };
        assert_eq!(after.pinned_peers, f.pinned_peers);
        assert_eq!(after.include_peers, vec![tl::enums::InputPeer::Empty]);
        assert_eq!(after.exclude_peers, vec![peer(91)]);
        assert_eq!(
            (
                after.title,
                after.title_noanimate,
                after.emoticon,
                after.color
            ),
            (f.title.clone(), true, f.emoticon.clone(), f.color)
        );
        f.bots = true;
        assert!(prepare(123, &empty, &[f.into()], edit.clone(), false).is_err());
        let removal = prepare(123, &empty, &[raw], edit, true).unwrap();
        assert!(removal.filter.is_none());
    }

    #[test]
    fn folder_editor_rejects_empty_or_default_rules_and_protects_shared_folders() {
        let empty = HashMap::new();
        let mut draft = FolderEdit::new(None);
        draft.title = "Тест".into();
        assert!(prepare(1, &empty, &[], draft.clone(), false).is_err());
        draft.rules = FilterRules {
            contacts: true,
            non_contacts: true,
            groups: true,
            broadcasts: true,
            bots: true,
            exclude_archived: true,
            ..Default::default()
        };
        assert!(prepare(1, &empty, &[], draft.clone(), false).is_err());
        draft.rules.contacts = false;
        let raw = tl::enums::DialogFilter::Chatlist(tl::types::DialogFilterChatlist {
            has_my_invites: true,
            title_noanimate: true,
            id: 2,
            title: tl::types::TextWithEntities {
                text: "Общая".into(),
                entities: vec![],
            }
            .into(),
            emoticon: Some("⭐".into()),
            color: Some(3),
            pinned_peers: vec![peer(5)],
            include_peers: vec![peer(6)],
        });
        assert_eq!(
            prepare(1, &empty, std::slice::from_ref(&raw), draft, false)
                .unwrap()
                .id,
            3
        );
        let original = ChatFilter::from_tl(raw.clone(), 1);
        let mut draft = FolderEdit::new(Some(&original));
        draft.title = "Команда".into();
        let renamed = prepare(1, &empty, std::slice::from_ref(&raw), draft.clone(), false).unwrap();
        assert!(
            matches!(renamed.filter,Some(tl::enums::DialogFilter::Chatlist(f)) if f.has_my_invites && f.include_peers==vec![peer(6)] && f.pinned_peers==vec![peer(5)])
        );
        assert!(prepare(1, &empty, &[raw], draft, true).is_err());
    }
}

#[cfg(test)]
mod shared_tests {
    use super::*;
    #[test]fn explicit_pinned_removal_and_editing_shared_peers_roundtrip(){
        let pinned=tl::types::InputPeerChat{chat_id:91}.into();
        let other=tl::types::InputPeerChat{chat_id:92}.into();
        let raw:tl::enums::DialogFilter=tl::types::DialogFilterChatlist{
            id:17,has_my_invites:true,title_noanimate:false,
            title:tl::types::TextWithEntities{text:"Тест".into(),entities:Vec::new()}.into(),
            color:Some(4),emoticon:Some("⭐".into()),pinned_peers:vec![pinned],include_peers:vec![other],
        }.into();
        let original=ChatFilter::from_tl(raw.clone(),1);
        let mut d=FolderEdit::new(Some(&original));
        d.change(-91,Membership::Automatic);
        d.emoticon=Some("🐱".into());
        d.color=None;
        let result=prepare(1,&HashMap::new(),std::slice::from_ref(&raw),d.clone(),false).unwrap();
        let updated=ChatFilter::from_tl(result.filter.unwrap(),1);
        assert!(updated.pinned_peers.is_empty());
        assert_eq!(updated.include_peers,original.include_peers);
        assert_eq!(updated.emoticon,d.emoticon);
        assert_eq!(updated.color,None);
        d.change(-92,Membership::Exclude);
        assert!(prepare(1,&HashMap::new(),&[raw],d,false).is_err());
    }
}
