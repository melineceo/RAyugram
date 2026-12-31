//! history_view_webpage_processor.cpp and history_view_draft_options.cpp.
//! Resolve through Telegram. Never issue an HTTP request to the typed site.
use super::*;
use super::planned::Target;
use crate::{model::WebPagePreview,telegram::{web_page::Selection, extras,settings_security::labels::tr},
    text::{entities::{TextWithEntities, EntityKind}, offsets::Utf16Map},ui::{calls::join,channel_tools::resource}};
use egui::vec2;
use std::{collections::HashMap,time::{Instant,Duration},sync::LazyLock};

#[derive(Default)]
pub(crate) struct State{
    entries:HashMap<Target,Draft>,
    edit:Option<Options>,
}
struct Options{target:Target,link:String,page:Box<WebPagePreview>,switch:Option<String>}
struct Draft{
    text:String,
    links:Vec<String>,
    loaded:HashMap<String,Option<Box<WebPagePreview>>>,
    request:Option<(u64,String)>,
    chosen:Option<String>,
    removed:bool,
    changed:Instant,
    improve:bool,
    retry:Option<Instant>,
}

fn acceptable(raw:&str)->bool{
    if raw.len()>8192 || raw.chars().any(|c|c.is_whitespace()||c.is_control()){return false;}
    // lib_ui/ui/text/text_entity.cpp, CreateValidTopDomains. Explicit
    // HTTP(S) links do not require a recognized top-level domain.
    static TLD:LazyLock<std::collections::HashSet<&'static str>>=LazyLock::new(||include_str!("draft_page/tlds.txt").lines().collect());
    let explicit=raw.contains("://");
    let normalized;
    let raw=if raw.contains("://"){raw}else{
        normalized=format!("https://{raw}");&normalized
    };
    reqwest::Url::parse(raw).is_ok_and(|url|
        matches!(url.scheme(),"https"|"http")&&url.username().is_empty()&&url.password().is_none()&&
        url.domain().is_some_and(|host|host.contains('.')&&!host.ends_with(".local")&&!host.ends_with(".internal")&&(explicit||host.rsplit_once('.').is_some_and(|(_,s)|TLD.contains(s)))))
}
fn trim_end(mut text:&str)->&str{
    loop {
        text=text.trim_end_matches(['.',',','!',':',';','?', '…','»','”','’','\'']);
        let Some(c)=text.chars().last() else{break};
        let open=match c{')'=>'(',']'=>'[','}'=>'{',_=>break};
        if text.matches(c).count()<=text.matches(open).count(){break;}
        text=&text[..text.len()-1];
    }
    text
}
pub(in crate::ui) fn spans(message:&TextWithEntities)->Vec<(std::ops::Range<usize>,&str)>{
    static LINK:LazyLock<regex::Regex>=LazyLock::new(||regex::Regex::new(
        r#"(?i)(?:https?://[^\s<>"«]+|(?:[\p{L}\p{N}_\-]+\.)+(?:[\p{L}]{2,24}|xn--[a-z0-9\-]+)\b(?:[:/?#][^\s<>"«]*)?)"#
    ).unwrap());
    let map=Utf16Map::new(&message.text);
    let mut found=Vec::new();
    let mut covered=Vec::new();
    for entity in &message.entities {
        let Ok(range)=map.range_to_utf8(entity.range) else{continue;};
        let candidate=match &entity.kind{
            EntityKind::TextUrl{url}=>Some(url.as_str()),
            EntityKind::Url=>message.text.get(range.clone()),
            EntityKind::Code|EntityKind::Pre{..}|EntityKind::Email|EntityKind::MentionName(..)=>None,
            _=>continue,
        };
        if let Some(url)=candidate.filter(|u|acceptable(u)){found.push((range.clone(),url));}
        covered.push(range);
    }
    for m in LINK.find_iter(&message.text){
        if covered.iter().any(|r|m.start()<r.end&&m.end()>r.start){continue;}
        let before=&message.text[..m.start()];
        if before.ends_with('@')||before.ends_with("://")||before.chars().last().is_some_and(|c|c.is_alphanumeric()||c=='_'){continue;}
        let url=trim_end(m.as_str());
        if acceptable(url){found.push((m.start()..m.start()+url.len(),url));}
    }
    found.sort_by_key(|f|f.0.start);
    found
}
fn links(message:&TextWithEntities)->Vec<String>{
    let found=spans(message);
    let mut out=Vec::new();
    for (_,s) in found {
        if !out.iter().any(|other|s==other){out.push(s.to_owned());}
        if out.len()>=32{break;}
    }
    out
}
fn blocked(app:&RAyugramApp,chat:i64)->bool{
    use grammers_client::peer::Peer;
    use grammers_tl_types::enums as e;
    let restricted=|rights:&Option<e::ChatBannedRights>|rights.as_ref().is_some_and(|e::ChatBannedRights::Rights(r)|
        (r.embed_links||r.send_plain)&&(r.until_date==0||i64::from(r.until_date)>chrono::Utc::now().timestamp()));
    let channel=|c:&grammers_tl_types::types::Channel|!c.creator&&c.admin_rights.is_none()&&
        (restricted(&c.banned_rights)||restricted(&c.default_banned_rights));
    match app.directory.peers.iter().find(|p|p.id().bot_api_dialog_id()==Some(chat)){
        Some(Peer::Group(g))=>match &g.raw{
            e::Chat::Channel(c)=>channel(c),
            e::Chat::Chat(c)=>!c.creator&&c.admin_rights.is_none()&&restricted(&c.default_banned_rights),
            _=>true,
        },
        Some(Peer::Channel(c))=>channel(&c.raw),
        _=>false,
    }
}
impl State {
    pub(crate) fn updated(&mut self,id:i64,data:Option<&crate::model::WebPageContent>){
        for draft in self.entries.values_mut(){
            for page in draft.loaded.values_mut(){
                if let Some(old)=page.as_mut().filter(|p|p.id==id){
                    if let Some(data)=data{old.pending_until=None;old.data=Some(data.clone());}
                    else{*page=None;}
                }
            }
            if draft.chosen.as_ref().is_some_and(|link|matches!(draft.loaded.get(link), Some(None))) {draft.chosen=None;}
        }
        if let Some(edit)=self.edit.as_mut().filter(|e|e.page.id==id) {
            if let Some(data)=data {edit.page.data=Some(data.clone());} else {self.edit=None;}
        }
    }
}
impl Draft {
    fn new(improve:bool)->Self{
        Self{text:String::new(),links:Vec::new(),loaded:HashMap::new(),request:None,chosen:None,
            removed:false,changed:Instant::now(),improve,retry:None}
    }
    fn update(&mut self,text:&str,parsed:Vec<String>){
        self.text=text.to_owned();
        if self.links==parsed{return;}
        self.links=parsed;
        self.changed=Instant::now();
        self.retry=None;
        if self.links.is_empty(){self.removed=false;}
        if self.chosen.as_ref().is_some_and(|c|!self.links.contains(c)){self.chosen=None;}
        self.loaded.retain(|url,_|self.links.contains(url));
        if self.request.as_ref().is_some_and(|(_,url)|!self.links.contains(url)){self.request=None;}
    }
    fn url(&self)->Option<&str>{
        if self.removed{return None;}
        self.chosen.as_ref().or_else(||self.links.iter().find(|url|!matches!(self.loaded.get(*url),Some(None)))).map(String::as_str)
    }
    fn active(&self)->Option<&WebPagePreview>{
        self.loaded.get(self.url()?)?.as_deref()
    }
    fn toggle(&mut self)->bool{
        if self.removed{
            self.removed=false;
            self.chosen=None;
        }else if self.active().is_some(){
            self.removed=true;
            self.request=None;
        }else{return false;}
        true
    }
    fn fetch(&mut self,app:&mut RAyugramApp){
        if self.request.is_some()||self.removed||app.worker.is_none(){return;}
        let Some(url)=self.url().map(str::to_owned) else{return;};
        let mut deadline=self.retry.unwrap_or(self.changed+Duration::from_millis(650));
        if let Some(page)=self.active(){
            let Some(date)=page.pending_until else{return;};
            let wait=(i64::from(date)-chrono::Utc::now().timestamp()).clamp(0,60);
            deadline=deadline.max(self.changed+Duration::from_secs(1));
            if wait>0{app.context.request_repaint_after(Duration::from_secs(wait as u64));return;}
        }
        if let Some(wait)=deadline.checked_duration_since(Instant::now()){
            app.context.request_repaint_after(wait);return;
        }
        self.request(app,url);
    }
    fn request(&mut self,app:&mut RAyugramApp,url:String){
        let token=app.next_request_id();
        let query=self.improve.then(||extras::better_url(&url)).flatten().unwrap_or_else(||url.clone());
        self.request=Some((token,url));
        crate::ui::extras::request(app,extras::Request::Preview(app.auth_generation,token,query));
    }
}
pub(crate) fn received(app:&mut RAyugramApp,token:u64,result:Result<Option<Box<WebPagePreview>>,()>){
    let Some(draft)=app.draft_pages.entries.values_mut().find(|s|s.request.as_ref().is_some_and(|(id,_)|*id==token)) else{return;};
    let Some((_,url))=draft.request.take() else{return;};
    draft.changed=Instant::now()-Duration::from_millis(650);
    match result{
        Ok(page)=>{
            if page.is_none()&&draft.chosen.as_ref()==Some(&url){draft.chosen=None;}
            draft.retry=page.as_deref().and_then(|p|p.pending_until).map(|_|Instant::now()+Duration::from_secs(3));
            draft.loaded.insert(url,page);
        }
        Err(())=>draft.retry=Some(Instant::now()+Duration::from_secs(30)),
    }
    app.context.request_repaint();
}
pub(in crate::ui) fn toggle(app:&mut RAyugramApp)->bool{
    let Some(chat)=app.selected_chat else{return false;};
    let key=Target::new(app,chat);
    if app.chat_search_active || !key.can_send(app){return false;}
    app.draft_pages.entries.get_mut(&key).is_some_and(Draft::toggle)
}
pub(crate) fn outgoing(app:&RAyugramApp,chat:i64,formatted:&TextWithEntities)->Option<Selection>{
    if blocked(app,chat){return Some(Selection::Disabled);}
    if let Some(draft)=app.draft_pages.entries.get(&Target::new(app,chat)) {
        if draft.removed{return Some(Selection::Disabled);}
        if let Some(link)=draft.url() && let Some(page)=draft.active()
            &&(draft.chosen.is_some()||page.force_small.is_some()||page.above||draft.improve)
            &&links(formatted).iter().any(|v|v==link){
            let url=draft.improve.then(||extras::better_url(link)).flatten().unwrap_or_else(||link.to_owned());
            return Some(Selection::Show{url,above:page.above,small:page.force_small});
        }
    }
    app.ayu.improve_link_previews.then(||extras::preview(formatted)).flatten().map(Selection::automatic)
}
fn synchronize(app:&mut RAyugramApp,key:Target,text:&str){
    if text.is_empty() {if !app.sending.contains(&key.chat){app.draft_pages.entries.remove(&key);}return;}
    let improve=app.ayu.improve_link_previews;
    let mut current=app.draft_pages.entries.remove(&key).filter(|s|s.improve==improve);
    if current.as_ref().is_none_or(|d|d.text!=text){
        if !text.contains('.')&&!text.contains("://") && !app.composer_emoji.contains_key(&(key.chat,key.topic)){return;}
        let editing=app.compose_message.as_ref().filter(|(_,m,_)|Some(m.id)==key.edit);
        if blocked(app,key.chat)||editing.is_some_and(|(_,m,_)|m.media.is_some()){return;}
        let formatted=app.composer_emoji_preview(key.chat,text).unwrap_or_else(||crate::text::composer::parse_outgoing(text));
        let parsed=links(&formatted);
        if parsed.is_empty(){
            // Keep a negative result until the draft changes, without
            // keeping previous user text attached to an inactive input.
            let mut empty=Draft::new(improve);
            empty.text=text.to_owned();
            if app.draft_pages.entries.len()<32 {app.draft_pages.entries.insert(key,empty);}
            return;
        }
        let new=current.as_ref().is_none_or(|s|s.links.is_empty());
        let draft=current.get_or_insert_with(||Draft::new(improve));
        draft.update(text,parsed);
        if new&&let Some((_,msg,_))=editing&&text==msg.text{
            if let Some(page)=&msg.web_page{
                let link=draft.links.iter().find(|link|page.data.as_ref().is_some_and(|p|&p.url==*link))
                    .unwrap_or(&draft.links[0]).clone();
                draft.chosen=Some(link.clone());
                draft.loaded.insert(link,Some(page.clone()));
            }else{
                draft.removed=true;
            }
        }
    }
    let Some(mut draft)=current else{return;};
    draft.fetch(app);
    if app.draft_pages.entries.len()>=32&&let Some(old)=app.draft_pages.entries.iter().min_by_key(|(_,d)|d.changed).map(|(k,_)|*k){
        app.draft_pages.entries.remove(&old);
    }
    app.draft_pages.entries.insert(key,draft);
}
pub(super) fn bar(ui:&mut egui::Ui,app:&mut RAyugramApp,chat:i64,text:&str,icons:&ChatIcons,sending:bool)->bool{
    let key=Target::new(app,chat);
    synchronize(app,key,text);
    let Some(draft)=app.draft_pages.entries.get(&key) else{return false;};
    let Some(page)=draft.active().filter(|_|!text.is_empty()) else{return false;};
    let url=draft.url().unwrap_or_default();
    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),REPLY_BAR_HEIGHT),Sense::hover());
    let cancel=Rect::from_min_size(r.right_top()-vec2(REPLY_BAR_HEIGHT,0.),Vec2::splat(REPLY_BAR_HEIGHT));
    paint_icon(ui.painter(),&icons.link,Rect::from_min_size(r.min+vec2(7.,7.),Vec2::splat(40.)),palette_color("windowBgActive"));
    let mut x=r.left()+REPLY_BAR_SKIP;
    let (title,description)=if let Some(data)=page.data.as_ref(){
        if let Some(image)=&data.image&&web_page::draft_image(ui,app,page.id,image,Rect::from_center_size(egui::pos2(x+16.,r.center().y),Vec2::splat(32.))){x+=40.;}
        let mut labels=[&data.site,&data.title,&data.description].into_iter().map(String::as_str).filter(|s|!s.is_empty());
        (labels.next().unwrap_or(url),labels.next().unwrap_or(url))
    }else{(tr("lng_preview_loading","Загрузка предпросмотра…"),url)};
    let area=r.with_max_x(cancel.left());
    let painter=ui.painter_at(area);
    for (index,label) in [title,description].into_iter().enumerate(){
        let font=if index==0{semibold(13.)}else{FontId::proportional(13.)};
        painter.text(egui::pos2(x,r.top()+REPLY_BAR_PADDING_TOP+index as f32*17.),Align2::LEFT_TOP,
            ellipsize(ui,&app.display_text(label).replace(['\n','\r']," "),font.clone(),(area.right()-x-6.).max(0.)),font,
            palette_color(if index==0{"windowBgActive"}else{"windowFg"}));
    }
    let close=ui.interact(cancel,ui.scope_id().with(("preview-cancel",key)),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    paint_icon(ui.painter(),&icons.cancel,Rect::from_center_size(cancel.center(),Vec2::splat(24.)),
        palette_color(if close.hovered(){"menuIconFgOver"}else{"menuIconFg"}));
    if !sending&&page.data.is_some()&&ui.interact(area,ui.scope_id().with(("preview-options",key)),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked(){
        app.draft_pages.edit=Some(Options{target:key,link:url.to_owned(),page:Box::new(page.clone()),switch:None});
    }
    if !sending&&close.on_hover_text("Отмена").clicked(){
        if let Some(d)=app.draft_pages.entries.get_mut(&key){d.toggle();}
        ui.memory_mut(|m|m.request_focus(compose_field_id(chat)));
    }
    true
}
mod options;
pub(super) use options::show as options;

#[cfg(test)]
mod tests;
