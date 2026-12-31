//! InlineBots::ResolveIcon, ParseAttachBot and PeerMatchesTypes.
//! Bot identity and allowed peers come from the same Telegram snapshot.
use super::*;
use crate::model::ChatKind;

#[derive(Debug,Clone)]
pub(crate) struct Attachment {
    pub bot: Bot,
    pub peers: Vec<e::AttachMenuPeerType>,
    pub inactive: bool,
    pub write: bool,
}
impl Attachment {
    pub(crate) fn matches(&self,chat:&Chat)->bool{
        use e::AttachMenuPeerType as T;
        let wanted=match chat.kind{
            ChatKind::Saved=>T::Pm,
            ChatKind::Private if chat.id==self.bot.id=>T::SameBotPm,
            ChatKind::Private if chat.bot=>T::BotPm,
            ChatKind::Private=>T::Pm,
            _ if chat.broadcast=>T::Broadcast,
            _=>T::Chat,
        };
        self.peers.contains(&wanted)
    }
}
#[derive(Debug,Clone,Default)]
pub(crate) struct Lists {
    pub drawer:Vec<Bot>,
    pub attachments:Vec<Attachment>,
    pub icons:Vec<(i64,e::Document)>,
}
pub(super) fn parse(data:e::AttachMenuBots)->Lists{
    let mut result=Lists::default();
    let e::AttachMenuBots::Bots(data)=data else{return result};
    for e::AttachMenuBot::Bot(raw) in data.bots {
        let Some(e::User::User(user))=data.users.iter().find(|u|u.id()==raw.bot_id) else{continue};
        let Some(hash)=user.access_hash else{continue};
        if !user.bot || user.deleted || !user.bot_attach_menu || user.min {continue}
        let icon=raw.icons.into_iter().find_map(|e::AttachMenuBotIcon::Icon(i)|
            (i.name=="default_static").then_some(i.icon));
        let bot=Bot{id:raw.bot_id,title:raw.short_name,
            input:t::InputUser{user_id:raw.bot_id,access_hash:hash}.into(),
            disclaimer:raw.side_menu_disclaimer_needed};
        if raw.show_in_side_menu && icon.is_some(){
            result.drawer.push(bot.clone());
        }
        if raw.show_in_attach_menu{
            result.attachments.push(Attachment{
                bot,peers:raw.peer_types.unwrap_or_default(),
                inactive:raw.inactive,write:raw.request_write_access,
            });
        }
        if (raw.show_in_attach_menu||raw.show_in_side_menu) && let Some(icon)=icon{
            result.icons.push((raw.bot_id,icon));
        }
    }
    result
}

pub(super) fn toggle(bot:&Bot,enabled:bool,allow_writing:bool)->f::messages::ToggleBotInAttachMenu{
    f::messages::ToggleBotInAttachMenu{bot:bot.input.clone(),enabled,write_allowed:enabled&&allow_writing}
}

pub(super) async fn icon(client:&Client,doc:e::Document)->Option<eframe::egui::ColorImage>{
    const MAX:u64=256*1024;
    let e::Document::Document(d)=&doc else{return None};
    if d.size<=0||d.size as u64>MAX{return None}
    let doc=super::super::media::from_raw_document(doc);
    let mut download=client.iter_download(&doc);
    let mut data=Vec::new();
    while let Some(chunk)=download.next().await.ok()?{
        if data.len()+chunk.len()>MAX as usize{return None}
        data.extend_from_slice(&chunk);
    }
    tokio::task::spawn_blocking(move||render(&data)).await.ok()?
}
fn render(data:&[u8])->Option<eframe::egui::ColorImage>{
    // Use only the alpha channel of the vector, like MenuBotIcon::validate.
    // No image references, local files or fonts from a third-party icon.
    const SIZE:u32=72;
    let mut options=resvg::usvg::Options::default();
    options.image_href_resolver.resolve_data=Box::new(|_,_,_|None);
    options.image_href_resolver.resolve_string=Box::new(|_,_|None);
    let tree=resvg::usvg::Tree::from_str(std::str::from_utf8(data).ok()?,&options).ok()?;
    let mut pixmap=resvg::tiny_skia::Pixmap::new(SIZE,SIZE)?;
    resvg::render(&tree,resvg::tiny_skia::Transform::from_scale(
        SIZE as f32/tree.size().width(), SIZE as f32/tree.size().height()),&mut pixmap.as_mut());
    let pixels=pixmap.pixels().iter().map(|p|eframe::egui::Color32::from_white_alpha(p.alpha())).collect();
    Some(eframe::egui::ColorImage::new([SIZE as usize;2],pixels))
}
#[test]
fn mask_is_monochrome_and_remote_content_never_uses_a_bundled_icon_assertion(){
    let icon=render(br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><circle cx="4" cy="4" r="3" fill="red"/></svg>"#).unwrap();
    assert_eq!(icon[(36,36)],eframe::egui::Color32::WHITE);
    assert_eq!(icon[(0,0)],eframe::egui::Color32::TRANSPARENT);
    assert!(render(b"corrupt").is_none());
}
#[test]
fn peer_types_distinguish_owner_other_bots_users_groups_and_broadcasts(){
    use e::AttachMenuPeerType as T;
    let mut a=Attachment{bot:Bot{id:17,input:e::InputUser::UserSelf,title:"Test".into(),disclaimer:false},
        peers:vec![T::SameBotPm,T::Broadcast],write:true,inactive:false};
    let mut c=crate::app::test_dialog(17);c.bot=true;
    assert!(a.matches(&c));
    c.id=18;
    assert!(!a.matches(&c));
    a.peers.push(T::BotPm);assert!(a.matches(&c));
    c.bot=false;assert!(!a.matches(&c));
    c.kind=ChatKind::Group;assert!(!a.matches(&c));
    c.kind=ChatKind::Channel;c.broadcast=true;assert!(a.matches(&c));
    let remove=toggle(&a.bot,false,true);
    assert!(!remove.enabled&&!remove.write_allowed);
    let accept=toggle(&a.bot,true,false);
    assert!(accept.enabled&&!accept.write_allowed);
}
