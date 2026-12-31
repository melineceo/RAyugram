//! EditPrivacyBox::PrivacyExceptionsBoxController, with local selection until Save.
use std::{collections::BTreeMap,time::{Instant,Duration}};
use eframe::egui::{self,Align2,FontId,Rect,Sense,Vec2,vec2};
use grammers_client::peer::Peer;
use crate::{app::RAyugramApp,model::ChatKind,telegram::{
    Command,PeerFlags,profile,search::ChatType,call_log::{Action,Outcome as SearchResult},
    settings_privacy::{Who,Exception,Snapshot,Key}},
    ui::{appearance::{elided_text,source_texture},call_log::{avatar,contacts::search_matches},
        calls::join,chats,scroll,theme::{color,semibold}}
};
use super::editor::{Draft,State};

pub(super) enum Outcome {Stay,Cancel,Save(Draft)}
pub(super) struct Picker {
    draft:Draft,side:Exception,
    items:Vec<Item>,known:BTreeMap<Who,usize>,selected:Vec<Option<Who>>,
    term:String,focus:bool,response:Option<u64>,deadline:Option<Instant>,error:Option<String>,
    visible:Vec<usize>,dirty:bool,active:Option<usize>,reveal:bool,
    contacts:usize,
    deleted:std::collections::HashSet<i64>,
    selection:crate::ui::multi_select::Selection,
}
struct Item{
    id:i64,key:Who,title:String,username:String,details:String,online:bool,
    remote:bool,flags:PeerFlags,
}
pub(super) fn ident(id:i64)->Option<Who>{
    if matches!(id,0|1_271_266_957|489_000){return None;}
    let raw=grammers_session::types::PeerId::from_bot_api_dialog_id(id)?.bare_id()?;
    Some(if id<0{Who::Participants(raw)}else{Who::User(raw)})
}

impl State{
    pub(crate) fn update_presence(&mut self,id:i64,presence:profile::Presence){
        if let Some(picker)=&mut self.picker
            && let Some(&index)=picker.known.get(&Who::User(id))
            && !picker.deleted.contains(&id)
        {
            let item=&mut picker.items[index];
            item.flags.presence=Some(presence);
            // Remove the old status even when privacy settings now hide it.
            item.details.clear();
            item.online=false;
        }
    }
    pub(crate) fn accepts_search(&self,id:u64)->bool{
        self.picker.as_ref().is_some_and(|p|p.response==Some(id))
    }
    pub(crate) fn receive_search(&mut self,id:u64,result:Result<SearchResult,String>){
        if let Some(p)=self.picker.as_mut().filter(|p|p.response==Some(id)){
            p.response=None;
            match result{
                Ok(SearchResult::Found(peers))=>{
                    for peer in &peers {p.add_peer(peer,true);}
                    p.dirty=true;
                }
                Err(err)=>p.error=Some(err),
                _=>()
            }
        }
    }
}

impl Picker{
    pub(super) fn new(draft:&Draft,side:Exception,snapshot:&Snapshot,app:&RAyugramApp)->Self{
        let mut this=Self{draft:draft.clone(),side,items:vec![],known:BTreeMap::new(),selected:vec![],
            term:String::new(),focus:true,response:None,deadline:None,error:None,
            visible:vec![],dirty:true,active:None,reveal:false,contacts:0,deleted:snapshot.deleted.clone(),selection:Default::default()};
        for c in app.chats.iter().chain(&app.archived_chats){
            if c.id==app.account.id||!matches!(c.kind,ChatKind::Private|ChatKind::Group)||c.broadcast{continue;}
            let Some(key)=ident(c.id)else{continue;};
            // PrivacyExceptionsBoxController overrides the usual megagroup status.
            let participants = c.members_count.filter(|n| *n > 0)
                .or_else(|| Some(snapshot.weight(key)).filter(|n| *n > 0));
            let (details,online)=match (c.kind,participants) {
                (ChatKind::Group, Some(n)) => (chats::members_label(n), false),
                _ => chats::peer_list_status(c),
            };
            this.add(Item{id:c.id,key,title:app.chat_display_title(c).to_owned(),username:c.username.clone().unwrap_or_default(),details,online,remote:false,flags:PeerFlags::from(c)});
        }
        this.add_contacts(app);
        for (&who,name) in &snapshot.names{
            let id=match who{Who::User(id)=>id,Who::Participants(bare)=>snapshot.groups.get(&bare).map_or(-bare,|v|v.0)};
            let details=if matches!(who,Who::Participants(_)) && snapshot.weight(who)>0{chats::members_label(snapshot.weight(who))}else{String::new()};
            if id!=app.account.id && ident(id).is_some(){
                if this.deleted.contains(&id) && let Some(&idx)=this.known.get(&who){
                    this.items[idx].title=name.clone();
                    this.items[idx].online=false;
                    this.items[idx].details.clear();
                }
                this.add(Item{id,key:who,title:name.clone(),username:String::new(),details,online:false,remote:false,flags:PeerFlags::default()});
            }
        }
        if this.special_selected(){this.selected.push(None);}
        for (&who,&s) in &draft.exceptions{
            if s==side{this.selected.push(Some(who));}
        }
        this
    }
    fn add(&mut self,item:Item){
        if let std::collections::btree_map::Entry::Vacant(v)=self.known.entry(item.key){
            v.insert(self.items.len());
            self.items.push(item);
        }
    }
    fn add_contacts(&mut self,app:&RAyugramApp){
        for p in &app.directory.peers{self.add_peer(p,false);}
        self.contacts=app.directory.peers.len();self.dirty=true;
    }
    fn add_peer(&mut self,p:&Peer,remote:bool){
        let Some(id)=p.id().bot_api_dialog_id() else{return;};
        let Some(key)=ident(id) else{return;};
        let username=p.username().unwrap_or_default().to_string();
        let (details,online)=match p{
            Peer::User(u) if !u.is_self() && !u.deleted()=>{
                if u.is_bot(){
                    chats::bot_status(match &u.raw{
                        grammers_tl_types::enums::User::User(raw)=>raw.bot_active_users,
                        _=>None,
                    })
                }else{
                    profile::presence_text(&profile::presence_from_raw(u.status()),chrono::Local::now()).unwrap_or_default()
                }
            }
            Peer::Group(g)=>{
                use grammers_tl_types::enums::Chat as Raw;
                let count = match &g.raw {
                    Raw::Chat(c) => Some(c.participants_count),
                    Raw::Channel(c) if c.megagroup => c.participants_count,
                    _ => return,
                };
                match count.filter(|&n| n>0) {
                    Some(n) => (chats::members_label(n),false),
                    // A minimal search result must not replace an already resolved count.
                    None if self.known.contains_key(&key) => return,
                    None => ("группа".into(),false),
                }
            },
            _=>return,
        };
        if let Some(i)=self.known.get(&key){
            if !remote{
                let v=&mut self.items[*i];
                let mut refreshed=crate::telegram::peer_flags(p);
                refreshed.presence=v.flags.presence.or(refreshed.presence);
                v.details=details;
                v.online=online;v.remote=false;v.flags=refreshed;
            }
            return;
        }
        self.add(Item{id,key,title:p.name().unwrap_or_default().to_owned(),username,details,online,remote,flags:crate::telegram::peer_flags(p)});
    }
    fn special(&self)->Option<(&'static str,&'static str)>{
        match (self.draft.key,self.side){
            (Key::Invites,Exception::Always)=>Some(("Premium-пользователи","все пользователи с Telegram Premium")),
            (Key::Gifts,_)=>Some(("Мини-приложения","все мини-приложения")),
            _=>None
        }
    }
    fn special_selected(&self)->bool{
        match self.draft.key{
            Key::Invites=>self.side==Exception::Always&&self.draft.special.premiums,
            Key::Gifts=>self.draft.special.bots==Some(self.side),
            _=>false
        }
    }
    fn toggle(&mut self,who:Option<Who>){
        let removing=self.selected.contains(&who);
        if removing{self.selected.retain(|w|*w!=who);}
        else{self.selected.push(who);}
        match who{
            Some(person)=>{
                if removing{self.draft.exceptions.shift_remove(&person);}
                else{self.draft.exceptions.insert(person,self.side);}
            }
            None if self.draft.key==Key::Invites=>self.draft.special.premiums=!removing,
            None=>self.draft.special.bots=(!removing).then_some(self.side),
        }
        self.term.clear();self.focus=true;
        self.search();
    }
    fn search(&mut self){
        self.response=None;
        self.error=None;
        self.active=None;
        self.dirty=true;
        self.reveal=false;
        self.deadline=(self.term.trim().chars().count()>=3).then(||Instant::now()+Duration::from_millis(400));
        // Keep selected search results as normal local rows. Stale results from
        // unselected global queries must not leak into a subsequent search.
        self.items.retain(|p|!p.remote||self.selected.contains(&Some(p.key)));
        self.known.clear();
        for (i,p) in self.items.iter_mut().enumerate(){p.remote=false;self.known.insert(p.key,i);}
    }
    fn refresh(&mut self,ui:&egui::Ui,app:&mut RAyugramApp){
        if self.contacts!=app.directory.peers.len(){self.add_contacts(app);}
        if let Some(due)=self.deadline{
            if Instant::now()>=due{
                let id=app.next_request_id();self.response=Some(id);self.deadline=None;
                app.send(Command::CallLogAction{request_id:id,action:Action::Search(self.term.trim().into(),ChatType::All)});
            }else{ui.ctx().request_repaint_after(due.saturating_duration_since(Instant::now()));}
        }
        if self.dirty{
            self.dirty=false;
            let query=self.term.trim().to_lowercase();
            self.visible=self.items.iter().enumerate().filter_map(|(idx,p)|{
                (query.is_empty()||p.remote||search_matches(&p.title.to_lowercase(),&p.username.to_lowercase(),&query)).then_some(idx)
            }).collect();
        }
    }

    pub(super) fn show(&mut self,root:&egui::Ui,app:&mut RAyugramApp)->Outcome{
        let mut action=Outcome::Stay;
        let modal=join::dialog(root,"privacy-exceptions").show(root.ctx(),|ui|{
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            let nested=egui::Popup::is_any_open(ui.ctx());
            let above=if self.special().is_some(){132.}else{0.};
            let size=self.selection.list_size(root,||20.+above+56.*self.items.len() as f32);
            let (r,_)=ui.allocate_exact_size(size,Sense::hover());
            join::heading(ui,r,self.draft.label(self.side));
            if !nested && !self.term.is_empty() && ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape)){
                self.term.clear();self.search();self.focus=true;
            }
            let category=self.special().map_or("",|x|x.0);
            let choices=self.selected.iter().map(|who|match who{
                None=>(0,category,false),
                Some(who)=>self.known.get(who).map(|i|{
                    let item=&self.items[*i];
                    (item.id,item.title.as_str(),self.deleted.contains(&item.id))
                }).unwrap_or_else(||match who{Who::User(id)=>(*id,"Удалённый аккаунт",true),Who::Participants(id)=>(-*id,"Группа",false)})
            }).collect::<Vec<_>>();
            let top=Rect::from_min_size(r.min+vec2(0.,48.),vec2(r.width(),44.));
            let (height,remove,changed)=self.selection.show(ui,app,top,&choices,&mut self.term,&mut self.focus);
            if let Some(i)=remove{self.toggle(self.selected[i]);}
            if changed{self.search();}
            self.refresh(ui,app);
            let clip=Rect::from_min_max(top.min+vec2(0.,height+1.),r.max-vec2(0.,54.));
            let mut panel=ui.new_child(egui::UiBuilder::new().max_rect(clip));panel.set_clip_rect(clip);
            let mut clicked=None;
            let count=self.visible.len();
            let next=!nested && ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::ArrowDown));
            let prev=!nested && ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::ArrowUp));
            if count>0 && (next||prev) {
                self.active=Some(if next{self.active.map_or(0,|i|i+1).min(count-1)}else{self.active.unwrap_or(count).saturating_sub(1).min(count-1)});
                self.reveal=true;
            }
            if !nested && ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Enter)){
                if let Some(idx)=self.active.or_else(||(!self.term.is_empty()).then_some(0)).and_then(|n|self.visible.get(n)){
                    clicked=Some(Some(self.items[*idx].key));
                }else if self.term.is_empty(){action=Outcome::Save(self.draft.clone());}
            }
            let mut area=scroll::vertical(&panel,"privacy-peers",false).auto_shrink([false,false]);
            if changed{area=area.vertical_scroll_offset(0.);}
            let area=area.show(&mut panel,|ui|{
                if self.term.is_empty() && let Some((name,desc))=self.special(){
                    separator(ui,"Категории пользователей");
                    ui.add_space(10.);
                    if peer(ui,app,0,name,desc,false,self.special_selected(),false,false,None){clicked=Some(None);}
                    ui.add_space(10.);
                    separator(ui,"Пользователи и группы");
                }
                ui.add_space(9.);
                let mut global=false;
                for (n,idx) in self.visible.iter().enumerate(){
                    let item=&self.items[*idx];
                    if !global && item.remote{global=true;separator(ui,"Глобальный поиск");}
                    let selected=self.draft.exceptions.get(&item.key)==Some(&self.side);
                    let active=self.active==Some(n);
                    if active&&self.reveal{
                        ui.scroll_to_rect(Rect::from_min_size(ui.cursor().min,vec2(1.,56.)),None);
                        self.reveal=false;
                    }
                    if peer(ui,app,item.id,&item.title,&item.details,item.online,selected,active,self.deleted.contains(&item.id),Some(item.flags)){clicked=Some(Some(item.key));}
                }
                if let Some(error)=&self.error{ui.colored_label(color("attentionButtonFg"),error);}
                else if count==0{
                    ui.add_space(18.);
                    ui.vertical_centered(|ui|{
                        if self.deadline.is_some()||self.response.is_some(){ui.spinner();}
                        else{ui.colored_label(color("windowSubTextFg"),"Ничего не найдено");}
                    });
                }
            });
            scroll::overlay(&panel,&area,scroll::Kind::Dialogs);
            if let Some(choice)=clicked{self.toggle(choice);}
            let (done,cancel)=join::footer(ui,r,"Сохранить",true);
            if done{action=Outcome::Save(self.draft.clone());}
            if cancel{action=Outcome::Cancel;}
        });
        if modal.should_close(){Outcome::Cancel}else{action}
    }
}

pub(super) fn separator(ui:&mut egui::Ui,label:&str){
    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),28.),Sense::hover());
    ui.painter().rect_filled(r,0.,color("boxDividerBg"));
    ui.painter().text(r.left_center()+vec2(22.,0.),Align2::LEFT_CENTER,label,semibold(13.),color("windowSubTextFg"));
}

pub(in crate::ui) fn category_icon(ui:&egui::Ui,_:&RAyugramApp,at:egui::Pos2,size:f32,label:&str,chip:bool){
    let rect=Rect::from_center_size(at,Vec2::splat(size));
    let premium=label.starts_with("Premium");
    let radius=if chip{size/2.}else{size/4.};
    let c1=color(if premium{"premiumButtonBg1"}else{"activeButtonBg"});
    let c2=color(if premium{"premiumButtonBg3"}else{"windowActiveTextFg"});
    for row in 0..size.ceil() as i32{
        let dy=(row as f32+0.5-size*0.5).abs();
        let inset=radius-(radius*radius-(dy-size/2.+radius).max(0.).powi(2)).max(0.).sqrt();
        let x=rect.left()+inset..=rect.right()-inset;
        ui.painter().hline(x,rect.top()+row as f32+0.5,(1.,c1.lerp_to_gamma(c2,row as f32/size)));
    }
    let icon=Rect::from_center_size(at,Vec2::splat(if premium{15.}else{22.}));
    if premium{crate::ui::settings_store::premium_star(ui,icon,true);}
    else{
        let mask=source_texture(ui,include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/bot@2x.png"));
        crate::ui::paint_icon(ui.painter(),&mask,icon,color("activeButtonFg"));
    }
}

#[allow(clippy::too_many_arguments)]
fn peer(ui:&mut egui::Ui,app:&RAyugramApp,id:i64,name:&str,details:&str,online:bool,selected:bool,active:bool,deleted:bool,flags:Option<PeerFlags>)->bool{
    let (r,hit)=ui.allocate_exact_size(vec2(ui.available_width(),56.),Sense::click());
    if !ui.is_rect_visible(r){return false;}
    if hit.hovered()||active{ui.painter().rect_filled(r,0.,color("windowBgOver"));}
    let status=flags.and_then(|f|f.presence)
        .filter(|_|!deleted)
        .map(|p|profile::presence_text(&p,chrono::Local::now()).unwrap_or_default());
    let (details,online)=status.as_ref().map_or((details,online),|(text,active)|(text.as_str(),*active));
    let center=r.left_center()+vec2(37.,0.);
    let size=if selected{36.}else{42.};
    if id==0{category_icon(ui,app,center,size,name,false);}
    else if deleted{crate::ui::multi_select::deleted_userpic(ui,app,center,id,size);}
    else{avatar(ui,app,center,id,name,size);}
    if selected{
        let accent=color("activeButtonBg");
        if id==0{ui.painter().rect_stroke(Rect::from_center_size(center,Vec2::splat(42.)),11,(2.,accent),egui::StrokeKind::Middle);}
        else{ui.painter().circle_stroke(center,21.,(2.,accent));}
        let pos=center+vec2(13.,13.);
        ui.painter().circle_filled(pos,11.,color("windowBg"));
        ui.painter().circle_filled(pos,9.,accent);
        ui.painter().add(egui::Shape::line(vec![pos+vec2(-4.,0.),pos+vec2(-1.,3.),pos+vec2(5.,-3.)],(1.5,color("activeButtonFg"))));
    }
    let fg=color(if selected{"windowActiveTextFg"}else{"windowFg"});
    let caption=Rect::from_min_size(r.min+vec2(74.,if details.is_empty(){16.}else{6.}),vec2(r.width()-90.,24.));
    crate::ui::peer_list_badges::Badges::for_peer(app,id,None,flags)
        .paint(ui,app,name,caption,fg,hit.hovered()||active);
    let fg=color(if online{"windowActiveTextFg"}else{"windowSubTextFg"});
    let status=elided_text(ui,app.display_text(details),FontId::proportional(13.),fg,r.width()-90.).0;
    ui.painter().text(r.min+vec2(74.,39.),Align2::LEFT_CENTER,status,FontId::proportional(13.),fg);
    hit.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

#[test]
fn birthday_exceptions_follow_live_status_and_cancel_discards_selection() {
    use crate::ui::{SettingsPage,settings_profile::scenario::Scenario};
    use egui::PointerButton::{Primary,Secondary};
    let mut s=Scenario::new(SettingsPage::Privacy);
    s.app.chats=(101..=130).map(crate::app::test_dialog).collect();
    s.app.chats[0].presence=Some(profile::Presence::Recently);
    let mut group=crate::app::test_dialog(-1_000_000_000_033);
    group.kind=ChatKind::Group;
    group.members_count=Some(2572);
    s.app.chats[1]=group;
    let mut snapshot=Snapshot::default();
    let mut small=crate::app::test_dialog(-43);
    small.kind=ChatKind::Group;
    snapshot.groups.insert(43,(-43,1));
    s.app.chats[2]=small;
    let draft=Draft::new(Key::Birthday,&snapshot);
    s.app.privacy.picker=Some(Picker::new(&draft,Exception::Always,&snapshot,&s.app));
    let p=s.point("101");
    assert!((p.y-155.).abs()<2.);
    assert!((s.point("был(а) недавно").y-176.).abs()<2.);
    s.point(&chats::members_label(2572));
    s.point("1 участник");
    s.app.privacy.update_presence(101,profile::Presence::LastWeek);
    s.point("был(а) на этой неделе");
    for (button,n) in [(Secondary,0),(Primary,1)] {
        s.click(p,button);
        assert_eq!(s.app.privacy.picker.as_ref().unwrap().selected.len(),n);
    }
    s.click(egui::pos2(472.,105.),Secondary);
    s.point("Выбрать всё");
    s.key(egui::Key::Escape);
    let cancel=s.point("Отмена");
    assert!((cancel.y-1010.).abs()<2.);
    s.click(cancel,Primary);
    assert!(s.app.privacy.picker.is_none());
    assert!(draft.exceptions.is_empty());
    assert!(s.app.worker.is_none());
}
