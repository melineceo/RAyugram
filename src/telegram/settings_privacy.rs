pub mod photo;
use grammers_client::{
    Client,
    peer::{Peer, User},
};
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;
use std::collections::{BTreeMap, HashMap};
use indexmap::IndexMap;
use tl::enums::{InputPrivacyRule as Input, PrivacyRule as Rule};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    Phone,
    FindByPhone,
    LastSeen,
    Photo,
    Forwards,
    Calls,
    P2P,
    NoPaidMessages,
    Voice,
    Birthday,
    Gifts,
    About,
    Music,
    Invites,
}
impl Key {
    pub const ALL: [Self; 11] = [
        Self::Phone,
        Self::LastSeen,
        Self::Photo,
        Self::Forwards,
        Self::Calls,
        Self::Voice,
        Self::Birthday,
        Self::Gifts,
        Self::About,
        Self::Music,
        Self::Invites,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::Phone => "Номер телефона",
            Self::FindByPhone => "Кто может найти меня по номеру",
            Self::LastSeen => "Время захода",
            Self::Photo => "Фотографии профиля",
            Self::Forwards => "Пересылка сообщений",
            Self::Calls => "Звонки",
            Self::P2P => "Звонки через peer-to-peer",
            Self::NoPaidMessages => "Бесплатная отправка",
            Self::Voice => "Голосовые сообщения",
            Self::Birthday => "День рождения",
            Self::Gifts => "Подарки",
            Self::About => "О себе",
            Self::Music => "Сохранённая музыка",
            Self::Invites => "Приглашения",
        }
    }
    fn input(self) -> tl::enums::InputPrivacyKey {
        use tl::enums::InputPrivacyKey as K;
        match self {
            Self::Phone => K::PhoneNumber,
            Self::FindByPhone => K::AddedByPhone,
            Self::LastSeen => K::StatusTimestamp,
            Self::Photo => K::ProfilePhoto,
            Self::Forwards => K::Forwards,
            Self::Calls => K::PhoneCall,
            Self::P2P => K::PhoneP2P,
            Self::NoPaidMessages => K::NoPaidMessages,
            Self::Voice => K::VoiceMessages,
            Self::Birthday => K::Birthday,
            Self::Gifts => K::StarGiftsAutoSave,
            Self::About => K::About,
            Self::Music => K::SavedMusic,
            Self::Invites => K::ChatInvite,
        }
    }
}

pub const ACCOUNT_TTL_DAYS: [i32; 6] = [30, 90, 180, 365, 548, 720];

#[derive(Clone, Copy, Debug)]
pub enum OverviewAction {
    AccountTtl(Option<i32>),
    HistoryTtl(Option<i32>),
    DialogTtl { target: i64, period: i32 },
    Blocked,
    ChangeBlocked { target: i64, blocked: bool },
    TopContacts(Option<bool>),
    RemoveTop(i64),
    RemoveTopApp(i64),
    ClearPayments { shipping:bool, credentials:bool },
}

#[derive(Clone, Debug)]
pub enum OverviewValues {
    AccountTtl(i32),
    HistoryTtl(i32),
    DialogTtlUpdated,
    Blocked(Vec<BlockedPeer>),
    TopContacts(bool),
    TopRemoved(i64),
    PaymentsCleared,
}

#[derive(Clone, Debug)]
pub struct BlockedPeer {
    pub id: i64,
    pub name: String,
    pub peer: Option<PeerRef>,
    pub data: Option<Peer>,
}

// See BlockedBoxController::createRow / AddBlockedBoxController::createRow.
// Unblocking is also valid for non-user peers already returned by GetBlocked.
pub(crate) fn block_candidate(id:i64, account:i64)->bool {
    id>0 && id!=account && id%1000!=0 && !matches!(id,1_271_266_957|489_000)
}

fn blocked_input(reference:Option<PeerRef>,target:i64,blocked:bool,account:i64)->Result<tl::enums::InputPeer,String>{
    reference.filter(|p|p.id.bot_api_dialog_id()==Some(target) && (!blocked || block_candidate(target,account)))
        .map(Into::into).ok_or_else(||"Не удалось получить данные пользователя.".into())
}

// Api::TopPeers::remove scopes the reset by category and peer.
fn remove_top_request(reference: Option<PeerRef>, target: i64, app: bool) -> Result<tl::functions::contacts::ResetTopPeerRating, String> {
    let peer = reference.filter(|p| target > 0 && p.id.bot_api_dialog_id() == Some(target))
        .ok_or("Не удалось получить данные пользователя.")?;
    Ok(tl::functions::contacts::ResetTopPeerRating {
        category: if app {tl::enums::TopPeerCategory::BotsApp} else {tl::enums::TopPeerCategory::Correspondents},
        peer: peer.into(),
    })
}

#[test]
fn frequent_peer_reset_is_scoped_to_one_correspondent() {
    let input: tl::enums::InputPeer = tl::types::InputPeerUser { user_id: 61, access_hash: 20 }.into();
    let user = Some(PeerRef::from(&input));
    let req = remove_top_request(user, 61,false).unwrap();
    let bot = remove_top_request(user,61,true).unwrap();
    assert!(matches!(bot.category,tl::enums::TopPeerCategory::BotsApp));
    assert_eq!(req.peer,bot.peer);
    assert!(matches!(req.category, tl::enums::TopPeerCategory::Correspondents));
    assert!(matches!(req.peer, tl::enums::InputPeer::User(u) if u.user_id == 61 && u.access_hash == 20));
    let chat: tl::enums::InputPeer = tl::types::InputPeerChat { chat_id: 64 }.into();
    assert!(remove_top_request(Some(PeerRef::from(&chat)), -64,false).is_err());
    assert!(remove_top_request(user, 62,false).is_err());
    assert!(remove_top_request(None, 61,false).is_err());
}

#[test]
fn block_requires_specific_user_and_unblock_requires_same_peer() {
    for id in [0,-43,123,777000,489000,1_271_266_957] { assert!(!block_candidate(id,123)); }
    let user:tl::enums::InputPeer=tl::types::InputPeerUser{user_id:42,access_hash:17}.into();
    let chat:tl::enums::InputPeer=tl::types::InputPeerChat{chat_id:71}.into();
    let user=PeerRef::from(&user);
    for blocked in [true,false] {
        assert!(blocked_input(None,42,blocked,1).is_err());
        if blocked { assert!(blocked_input(Some(user),42,blocked,42).is_err()); }
        assert!(blocked_input(Some(user),43,blocked,1).is_err());
        assert!(matches!(blocked_input(Some(user),42,blocked,1), Ok(tl::enums::InputPeer::User(u)) if u.user_id==42 && u.access_hash==17));
        assert_eq!(blocked_input(Some(PeerRef::from(&chat)),-71,blocked,1).is_ok(),!blocked);
    }
}

pub async fn overview(
    client: &Client,
    account: i64,
    action: OverviewAction,
    reference: Option<PeerRef>,
) -> Result<OverviewValues, String> {
    match action {
        OverviewAction::AccountTtl(change) => account_ttl(client, change)
            .await
            .map(OverviewValues::AccountTtl),
        OverviewAction::HistoryTtl(change) => history_ttl(client, change)
            .await
            .map(OverviewValues::HistoryTtl),
        OverviewAction::DialogTtl{target,period}=>{
            let change=dialog_timer_request(reference,target,period)?;
            client.invoke(&change).await.map_err(|error|super::rpc_error(&error))?;
            Ok(OverviewValues::DialogTtlUpdated)
        }
        OverviewAction::Blocked => blocked_peers(client).await.map(OverviewValues::Blocked),
        OverviewAction::RemoveTop(target) | OverviewAction::RemoveTopApp(target) => {
            let req = remove_top_request(reference, target, matches!(action,OverviewAction::RemoveTopApp(_)))?;
            if !client.invoke(&req).await.map_err(|e| super::rpc_error(&e))? {
                return Err("Telegram не обновил подсказки при поиске.".into());
            }
            Ok(OverviewValues::TopRemoved(target))
        }
        OverviewAction::TopContacts(change)=>{
            let enabled=if let Some(enabled)=change{
                if !client.invoke(&tl::functions::contacts::ToggleTopPeers{enabled}).await.map_err(|e|super::rpc_error(&e))?{
                    return Err("Telegram не обновил подсказки при поиске.".into());
                }
                enabled
            }else{
                let mut request=super::search::top_request(tl::enums::TopPeerCategory::Correspondents);
                request.limit=1;
                !matches!(client.invoke(&request).await.map_err(|e|super::rpc_error(&e))?,tl::enums::contacts::TopPeers::Disabled)
            };
            Ok(OverviewValues::TopContacts(enabled))
        }
        OverviewAction::ClearPayments{shipping,credentials}=>{
            if let Some(request)=clear_request(shipping,credentials)
                && !client.invoke(&request).await.map_err(|e|super::rpc_error(&e))?{
                return Err("Telegram не подтвердил удаление платёжных данных.".into());
            }
            Ok(OverviewValues::PaymentsCleared)
        }
        OverviewAction::ChangeBlocked { target, blocked } => {
            let id = blocked_input(reference,target,blocked,account)?;
            let result = if blocked {
                client
                    .invoke(&tl::functions::contacts::Block {
                        my_stories_from: false,
                        id,
                    })
                    .await
            } else {
                client
                    .invoke(&tl::functions::contacts::Unblock {
                        my_stories_from: false,
                        id,
                    })
                    .await
            };
            if !result.map_err(|error| super::rpc_error(&error))? {
                return Err("Telegram не обновил чёрный список.".into());
            }
            blocked_peers(client).await.map(OverviewValues::Blocked)
        }
    }
}

fn clear_request(info:bool,credentials:bool)->Option<tl::functions::payments::ClearSavedInfo>{
    (info||credentials).then_some(tl::functions::payments::ClearSavedInfo{info,credentials})
}

#[test]
fn payment_deletion_maps_independent_flags_without_contacting_telegram(){
    for (info,credentials) in [(true,true),(false,true),(true,false)]{
        let request=clear_request(info,credentials).unwrap();
        assert_eq!((request.info,request.credentials),(info,credentials));
    }
    assert!(clear_request(false,false).is_none());
}

fn dialog_timer_request(reference:Option<PeerRef>,target:i64,period:i32)->Result<tl::functions::messages::SetHistoryTtl,String>{
    let peer=reference.filter(|p|p.id.bot_api_dialog_id()==Some(target) && period>=0)
        .ok_or("Не удалось получить данные чата.")?;
    Ok(tl::functions::messages::SetHistoryTtl{peer:peer.into(),period})
}

#[test]
fn dialog_timer_request_requires_exact_peer_and_nonnegative_period(){
    let input:tl::enums::InputPeer=tl::types::InputPeerChat{chat_id:71}.into();
    let peer=PeerRef::from(&input);
    assert!(dialog_timer_request(None,-71,86_400).is_err());
    assert!(dialog_timer_request(Some(peer),-72,86_400).is_err());
    assert!(dialog_timer_request(Some(peer),-71,-1).is_err());
    for period in [0,86_400,31*86_400,365*86_400] {
        let req=dialog_timer_request(Some(peer),-71,period).unwrap();
        assert_eq!(req.period,period);
        assert!(matches!(req.peer,tl::enums::InputPeer::Chat(c) if c.chat_id==71));
    }
}

async fn history_ttl(client: &Client, change: Option<i32>) -> Result<i32, String> {
    if let Some(period) = change {
        let updated = client
            .invoke(&tl::functions::messages::SetDefaultHistoryTtl { period })
            .await
            .map_err(|e| super::rpc_error(&e))?;
        if !updated {
            return Err("Telegram не сохранил время автоудаления сообщений.".into());
        }
    }
    let tl::enums::DefaultHistoryTtl::Ttl(value) = client
        .invoke(&tl::functions::messages::GetDefaultHistoryTtl {})
        .await
        .map_err(|e| super::rpc_error(&e))?;
    Ok(value.period)
}

async fn blocked_peers(client: &Client) -> Result<Vec<BlockedPeer>, String> {
    use tl::enums::contacts::Blocked;
    let mut offset = 0;
    let mut result = Vec::new();
    let mut seen = std::collections::HashSet::new();
    loop {
        let page = client
            .invoke(&tl::functions::contacts::GetBlocked {
                my_stories_from: false,
                offset,
                limit: 100,
            })
            .await
            .map_err(|error| super::rpc_error(&error))?;
        let (blocked, users, chats, total) = match page {
            Blocked::Blocked(page) => (page.blocked, page.users, page.chats, 0),
            Blocked::Slice(page) => (page.blocked, page.users, page.chats, page.count),
        };
        let count = blocked.len() as i32;
        let peers = users
            .into_iter()
            .map(|raw| Peer::User(User::from_raw(client, raw)))
            .chain(chats.into_iter().map(|raw| Peer::from_raw(client, raw)));
        let mut peers = peers
            .filter_map(|peer| Some((peer.id().bot_api_dialog_id()?, peer)))
            .collect::<HashMap<_, _>>();
        for tl::enums::PeerBlocked::Blocked(entry) in blocked {
            let id = super::peer_id(&entry.peer_id);
            if !seen.insert(id) {
                continue;
            }
            let data = peers.remove(&id);
            let name = match data.as_ref() {
                Some(Peer::User(user)) if !user.deleted() => user.full_name(),
                Some(Peer::User(_))|None => String::new(),
                Some(peer) => peer.name().unwrap_or_default().to_owned(),
            };
            let name = if name.is_empty(){"Удалённый аккаунт".to_owned()}else{name};
            let peer = match data.as_ref() {
                Some(peer) => peer.to_ref().await.ok().flatten(),
                None => None,
            };
            result.push(BlockedPeer { id, name, peer, data });
        }
        offset += count;
        if count == 0 || offset >= total {
            return Ok(result);
        }
    }
}

pub async fn account_ttl(client: &Client, change: Option<i32>) -> Result<i32, String> {
    if let Some(days) = change {
        if !ACCOUNT_TTL_DAYS.contains(&days) {
            return Err("Недопустимый срок удаления аккаунта.".into());
        }
        let updated = client
            .invoke(&tl::functions::account::SetAccountTtl {
                ttl: tl::types::AccountDaysTtl { days }.into(),
            })
            .await
            .map_err(|e| super::rpc_error(&e))?;
        if !updated {
            return Err("Telegram не сохранил срок удаления аккаунта.".into());
        }
    }
    let tl::enums::AccountDaysTtl::Ttl(value) = client
        .invoke(&tl::functions::account::GetAccountTtl {})
        .await
        .map_err(|e| super::rpc_error(&e))?;
    Ok(value.days)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audience {
    Everyone,
    Contacts,
    CloseFriends,
    Nobody,
}
impl Audience {
    fn from_rule(r: &Rule) -> Option<Self> {
        match r {
            Rule::PrivacyValueAllowAll => Some(Self::Everyone),
            Rule::PrivacyValueAllowContacts => Some(Self::Contacts),
            Rule::PrivacyValueAllowCloseFriends => Some(Self::CloseFriends),
            Rule::PrivacyValueDisallowAll => Some(Self::Nobody),
            _ => None,
        }
    }
    fn rule(self) -> Rule {
        match self {
            Self::Everyone => Rule::PrivacyValueAllowAll,
            Self::Contacts => Rule::PrivacyValueAllowContacts,
            Self::CloseFriends => Rule::PrivacyValueAllowCloseFriends,
            Self::Nobody => Rule::PrivacyValueDisallowAll,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Everyone => "Все",
            Self::Contacts => "Мои контакты",
            Self::CloseFriends => "Близкие друзья",
            Self::Nobody => "Никто",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Who {
    User(i64),
    Participants(i64),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exception {
    Always,
    Never,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Special {
    pub premiums: bool,
    pub bots: Option<Exception>,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub rules: Vec<Rule>,
    pub names: BTreeMap<Who, String>,
    pub deleted: std::collections::HashSet<i64>,
    /// Telegram sends bare group ids in privacy rules, but avatars need a dialog id.
    pub groups: BTreeMap<i64, (i64, i32)>,
}
impl Snapshot {
    pub fn special(&self) -> Special {
        Special {
            premiums: self.rules.contains(&Rule::PrivacyValueAllowPremium),
            bots: self.rules.iter().find_map(|r| match r {
                Rule::PrivacyValueAllowBots => Some(Exception::Always),
                Rule::PrivacyValueDisallowBots => Some(Exception::Never),
                _ => None,
            }),
        }
    }
    pub fn weight(&self, who: Who) -> i32 {
        match who {
            Who::User(_) => 1,
            Who::Participants(id) => self.groups.get(&id).map_or(0, |g| g.1.max(0)),
        }
    }
    pub fn summary(&self, key: Key) -> String {
        let other = self.special();
        let base = match self.audience() {
            Audience::Nobody if key == Key::P2P => "Не использовать",
            Audience::Everyone if other.bots == Some(Exception::Never) => "Все, кроме мини-приложений",
            Audience::Contacts if other.premiums => "Контакты и Premium",
            Audience::Contacts if other.bots == Some(Exception::Always) => "Контакты и мини-приложения",
            Audience::Nobody if other.premiums => "Premium",
            Audience::Nobody if other.bots == Some(Exception::Always) => "Мини-приложения",
            audience => audience.label(),
        };
        let exceptions = self.exceptions();
        let counts = [(Exception::Never,"-"),(Exception::Always,"+")].into_iter()
            .filter_map(|(side,sign)| {
                let n:i64=exceptions.iter().filter(|(_,value)| **value == side)
                    .map(|(who,_)|i64::from(self.weight(*who))).sum();
                (n>0).then(||format!("{sign}{n}"))
            }).collect::<Vec<_>>();
        if counts.is_empty() {base.to_owned()} else {format!("{base} ({})",counts.join(", "))}
    }
    pub fn audience(&self) -> Audience {
        self.rules
            .iter()
            .find_map(Audience::from_rule)
            .unwrap_or(Audience::Nobody)
    }
    // MultiSelect shows the peers in the order from the privacy rules.
    // Keep the first rule for duplicates, including across opposing lists.
    pub fn exceptions(&self) -> IndexMap<Who, Exception> {
        let mut list = IndexMap::new();
        for rule in &self.rules {
            let (ids, allow, group) = match rule {
                Rule::PrivacyValueAllowUsers(r) => (&r.users, true, false),
                Rule::PrivacyValueDisallowUsers(r) => (&r.users, false, false),
                Rule::PrivacyValueAllowChatParticipants(r) => (&r.chats, true, true),
                Rule::PrivacyValueDisallowChatParticipants(r) => (&r.chats, false, true),
                _ => continue,
            };
            for id in ids {
                list.entry(if group {
                    Who::Participants(*id)
                } else {
                    Who::User(*id)
                })
                .or_insert(if allow {
                    Exception::Always
                } else {
                    Exception::Never
                });
            }
        }
        list
    }
}
#[derive(Clone, Debug)]
pub struct Edit {
    pub original: Vec<Rule>,
    pub audience: Audience,
    pub changes: IndexMap<Who, Option<Exception>>,
    pub special: Option<Special>,
}
impl Edit {
    /// Build only the explicit deltas. Saving a more inclusive audience drops
    /// redundant allow rules, while closing a nested picker preserves the draft.
    pub fn between(snapshot:&Snapshot,audience:Audience,effective:&IndexMap<Who,Exception>,special:Special) -> Option<Self> {
        let mut changes=IndexMap::new();
        let original=snapshot.exceptions();
        for who in effective.keys().chain(original.keys()) {
            let value=effective.get(who).copied();
            if original.get(who).copied()!=value {changes.insert(*who,value);}
        }
        let special=(snapshot.special()!=special).then_some(special);
        (audience!=snapshot.audience() || !changes.is_empty() || special.is_some()).then(||Self{
            original:snapshot.rules.clone(),audience,changes,special
        })
    }
    pub fn user_ids(&self) -> std::collections::HashSet<i64> {
        let mut needed = std::collections::HashSet::new();
        for rule in &self.original {
            match rule {
                Rule::PrivacyValueAllowUsers(r) => needed.extend(r.users.iter().copied()),
                Rule::PrivacyValueDisallowUsers(r) => needed.extend(r.users.iter().copied()),
                _ => {}
            }
        }
        needed.extend(self.changes.keys().filter_map(|p| match p {
            Who::User(id) => Some(*id),
            _ => None,
        }));
        needed
    }
}
fn prepare(
    server: &[Rule],
    edit: &Edit,
    users: &HashMap<i64, tl::enums::InputUser>,
) -> Result<Vec<Input>, String> {
    if server != edit.original {
        return Err(
            "Настройки изменились на другом устройстве. Обновите правила перед сохранением.".into(),
        );
    }
    let mut raw = server.to_vec();
    let base = raw.iter().position(|r| Audience::from_rule(r).is_some());
    if base
        .and_then(|i| Audience::from_rule(&raw[i]))
        .unwrap_or(Audience::Nobody)
        != edit.audience
    {
        if let Some(i) = base {
            raw[i] = edit.audience.rule();
        } else {
            raw.push(edit.audience.rule());
        }
    }
    // Keep all untouched rules in their original order. Only explicit edits
    // remove an ID from the existing allow/deny lists.
    for rule in &mut raw {
        match rule {
            Rule::PrivacyValueAllowUsers(r) => r
                .users
                .retain(|id| !edit.changes.contains_key(&Who::User(*id))),
            Rule::PrivacyValueDisallowUsers(r) => r
                .users
                .retain(|id| !edit.changes.contains_key(&Who::User(*id))),
            Rule::PrivacyValueAllowChatParticipants(r) => r
                .chats
                .retain(|id| !edit.changes.contains_key(&Who::Participants(*id))),
            Rule::PrivacyValueDisallowChatParticipants(r) => r
                .chats
                .retain(|id| !edit.changes.contains_key(&Who::Participants(*id))),
            _ => {}
        }
    }
    let mut changed = vec![];
    for side in [Exception::Always, Exception::Never] {
        let mut add_users = vec![];
        let mut groups = vec![];
        for (who, value) in &edit.changes {
            if *value == Some(side) {
                match who {
                    Who::User(id) => add_users.push(*id),
                    Who::Participants(id) => groups.push(*id),
                }
            }
        }
        for rule in raw
            .iter_mut()
            .take_while(|r| Audience::from_rule(r).is_none())
        {
            match (side, rule) {
                (Exception::Always, Rule::PrivacyValueAllowUsers(r)) => {
                    r.users.append(&mut add_users)
                }
                (Exception::Never, Rule::PrivacyValueDisallowUsers(r)) => {
                    r.users.append(&mut add_users)
                }
                (Exception::Always, Rule::PrivacyValueAllowChatParticipants(r)) => {
                    r.chats.append(&mut groups)
                }
                (Exception::Never, Rule::PrivacyValueDisallowChatParticipants(r)) => {
                    r.chats.append(&mut groups)
                }
                _ => {}
            }
        }
        if !add_users.is_empty() {
            changed.push(if side == Exception::Always {
                tl::types::PrivacyValueAllowUsers { users: add_users }.into()
            } else {
                tl::types::PrivacyValueDisallowUsers { users: add_users }.into()
            });
        }
        if !groups.is_empty() {
            changed.push(if side == Exception::Always {
                tl::types::PrivacyValueAllowChatParticipants { chats: groups }.into()
            } else {
                tl::types::PrivacyValueDisallowChatParticipants { chats: groups }.into()
            });
        }
    }
    if let Some(special) = edit.special {
        let mut rules=Vec::new();
        if special.premiums {rules.push(Rule::PrivacyValueAllowPremium);}
        if let Some(side) = special.bots {rules.push(if side==Exception::Always {
            Rule::PrivacyValueAllowBots
        } else {Rule::PrivacyValueDisallowBots});}
        raw.retain(|r|!matches!(r,Rule::PrivacyValueAllowPremium|Rule::PrivacyValueAllowBots|Rule::PrivacyValueDisallowBots));
        let position=raw.iter().position(|r|Audience::from_rule(r).is_some()).unwrap_or(raw.len());
        raw.splice(position..position,rules);
    }
    changed.extend(raw);
    let resolve = |ids: Vec<i64>| {
        ids.into_iter().map(|id|users.get(&id).cloned().ok_or_else(||"Telegram не вернул данные пользователя, указанного в исключениях. Правила не отправлены.".to_owned())).collect::<Result<Vec<_>,_>>()
    };
    let mut output = vec![];
    for r in changed {
        let input = match r {
            Rule::PrivacyValueAllowUsers(r) if !r.users.is_empty() => {
                tl::types::InputPrivacyValueAllowUsers {
                    users: resolve(r.users)?,
                }
                .into()
            }
            Rule::PrivacyValueDisallowUsers(r) if !r.users.is_empty() => {
                tl::types::InputPrivacyValueDisallowUsers {
                    users: resolve(r.users)?,
                }
                .into()
            }
            Rule::PrivacyValueAllowChatParticipants(r) if !r.chats.is_empty() => {
                tl::types::InputPrivacyValueAllowChatParticipants { chats: r.chats }.into()
            }
            Rule::PrivacyValueDisallowChatParticipants(r) if !r.chats.is_empty() => {
                tl::types::InputPrivacyValueDisallowChatParticipants { chats: r.chats }.into()
            }
            Rule::PrivacyValueAllowAll => Input::InputPrivacyValueAllowAll,
            Rule::PrivacyValueDisallowAll => Input::InputPrivacyValueDisallowAll,
            Rule::PrivacyValueAllowContacts => Input::InputPrivacyValueAllowContacts,
            Rule::PrivacyValueDisallowContacts => Input::InputPrivacyValueDisallowContacts,
            Rule::PrivacyValueAllowCloseFriends => Input::InputPrivacyValueAllowCloseFriends,
            Rule::PrivacyValueAllowPremium => Input::InputPrivacyValueAllowPremium,
            Rule::PrivacyValueAllowBots => Input::InputPrivacyValueAllowBots,
            Rule::PrivacyValueDisallowBots => Input::InputPrivacyValueDisallowBots,
            Rule::PrivacyValueAllowUsers(_)
            | Rule::PrivacyValueDisallowUsers(_)
            | Rule::PrivacyValueAllowChatParticipants(_)
            | Rule::PrivacyValueDisallowChatParticipants(_) => continue,
        };
        output.push(input);
    }
    Ok(output)
}

fn snapshot(client: &Client, rules: tl::types::account::PrivacyRules) -> Snapshot {
    let mut names = BTreeMap::new();
    let mut deleted=std::collections::HashSet::new();
    for raw in rules.users {
        let u = User::from_raw(client, raw);
        if let Some(id) = u.id().bare_id() {
            let name=u.full_name();
            if u.deleted()||name.trim().is_empty(){
                deleted.insert(id);
                names.insert(Who::User(id),"Удалённый аккаунт".into());
            }else{names.insert(Who::User(id),name);}
        }
    }
    let mut groups = BTreeMap::new();
    for raw in rules.chats {
        let size=match &raw {
            tl::enums::Chat::Chat(c)=>c.participants_count,
            tl::enums::Chat::Channel(c)=>c.participants_count.unwrap_or_default(),
            _=>0,
        };
        let peer = Peer::from_raw(client, raw);
        if let (Some(bare),Some(id))=(peer.id().bare_id(),peer.id().bot_api_dialog_id()){
            groups.insert(bare,(id,size));
        }
        if let (Some(id), Some(name)) = (peer.id().bare_id(), peer.name()) {
            names.insert(Who::Participants(id), name.to_owned());
        }
    }
    Snapshot {
        rules: rules.rules,
        deleted,
        names,
        groups,
    }
}
pub async fn run(
    client: &Client,
    account: i64,
    key: Key,
    edit: Option<Edit>,
    known: HashMap<i64, PeerRef>,
) -> Result<Snapshot, String> {
    let tl::enums::account::PrivacyRules::Rules(current) = client
        .invoke(&tl::functions::account::GetPrivacy { key: key.input() })
        .await
        .map_err(|e| super::rpc_error(&e))?;
    if let Some(edit) = edit {
        let mut users = HashMap::new();
        users.insert(account, tl::enums::InputUser::UserSelf);
        for (id, reference) in known {
            if let tl::enums::InputPeer::User(p) = reference.into() {
                users.insert(
                    id,
                    tl::types::InputUser {
                        user_id: p.user_id,
                        access_hash: p.access_hash,
                    }
                    .into(),
                );
            }
        }
        for raw in &current.users {
            if let tl::enums::User::User(u) = raw
                && !u.min
                && let Some(hash) = u.access_hash
            {
                users.insert(
                    u.id,
                    tl::types::InputUser {
                        user_id: u.id,
                        access_hash: hash,
                    }
                    .into(),
                );
            }
        }
        let rules = prepare(&current.rules, &edit, &users)?;
        let tl::enums::account::PrivacyRules::Rules(updated) = client
            .invoke(&tl::functions::account::SetPrivacy {
                key: key.input(),
                rules,
            })
            .await
            .map_err(|e| super::rpc_error(&e))?;
        Ok(snapshot(client, updated))
    } else {
        Ok(snapshot(client, current))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn summaries_weight_chat_members_and_keep_the_desktop_order(){
        let snapshot=Snapshot{
            rules:vec![
                tl::types::PrivacyValueAllowUsers{users:vec![3,4]}.into(),
                tl::types::PrivacyValueDisallowUsers{users:vec![7]}.into(),
                tl::types::PrivacyValueDisallowChatParticipants{chats:vec![12]}.into(),
                Rule::PrivacyValueAllowContacts
            ],
            groups:BTreeMap::from([(12,(-12,37))]),..Default::default()
        };
        assert_eq!(snapshot.summary(Key::Calls),"Мои контакты (-38, +2)");
        assert_eq!(Snapshot::default().summary(Key::P2P),"Не использовать");
        assert!(Edit::between(&snapshot,snapshot.audience(),&snapshot.exceptions(),snapshot.special()).is_none());
    }

    #[test]
    fn ordered_exceptions_do_not_reorder_survivors_or_new_selections() {
        let s = Snapshot { rules:vec![
            tl::types::PrivacyValueAllowUsers{users:vec![57,81,17,57]}.into(),
            tl::types::PrivacyValueDisallowUsers{users:vec![57,8]}.into(),
            Rule::PrivacyValueAllowContacts
        ],..Default::default() };
        let mut draft = s.exceptions();
        assert_eq!(draft[&Who::User(57)],Exception::Always);
        assert_eq!(draft.keys().copied().collect::<Vec<_>>(),[57,81,17,8].map(Who::User));
        draft.shift_remove(&Who::User(81));
        for id in [42,11] {draft.insert(Who::User(id),Exception::Always);}
        let e=Edit::between(&s,s.audience(),&draft,s.special()).unwrap();
        assert_eq!(e.changes.keys().copied().collect::<Vec<_>>(),[42,11,81].map(Who::User));
    }

    fn user(id: i64) -> tl::enums::InputUser {
        tl::types::InputUser {
            user_id: id,
            access_hash: id + 100,
        }
        .into()
    }
    #[test]
    fn privacy_preserves_unloaded_exceptions_special_rules_and_precedence() {
        let original = vec![
            tl::types::PrivacyValueAllowUsers {
                users: vec![10, 99],
            }
            .into(),
            Rule::PrivacyValueAllowPremium,
            Rule::PrivacyValueDisallowContacts,
            tl::types::PrivacyValueDisallowChatParticipants { chats: vec![900] }.into(),
            Rule::PrivacyValueDisallowBots,
            Rule::PrivacyValueAllowContacts,
        ];
        let edit = Edit {
            original: original.clone(),
            special: None,
            audience: Audience::Nobody,
            changes: IndexMap::from([
                (Who::User(10), Some(Exception::Never)),
                (Who::User(15), Some(Exception::Always)),
            ]),
        };
        let users = HashMap::from([(10, user(10)), (15, user(15))]);
        assert!(prepare(&original, &edit, &users).is_err());
        let all = HashMap::from([(10, user(10)), (15, user(15)), (99, user(99))]);
        let rules = prepare(&original, &edit, &all).unwrap();
        assert_eq!(
            rules,
            vec![
                tl::types::InputPrivacyValueDisallowUsers {
                    users: vec![user(10)]
                }
                .into(),
                tl::types::InputPrivacyValueAllowUsers {
                    users: vec![user(99), user(15)]
                }
                .into(),
                Input::InputPrivacyValueAllowPremium,
                Input::InputPrivacyValueDisallowContacts,
                tl::types::InputPrivacyValueDisallowChatParticipants { chats: vec![900] }.into(),
                Input::InputPrivacyValueDisallowBots,
                Input::InputPrivacyValueDisallowAll,
            ]
        );
        let mut remote = original;
        remote.insert(0, Rule::PrivacyValueAllowBots);
        assert!(prepare(&remote, &edit, &all).is_err());
    }
}
