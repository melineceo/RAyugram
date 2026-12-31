use super::*;
use std::collections::{HashMap, HashSet};
use grammers_client::peer::User;
use grammers_tl_types as tl;
use crate::text::names::peer::{Index, Query, display_name};

#[derive(Clone)]
struct Choice { id:i64, label:String, video:bool }

#[derive(Default)]
pub(super) struct Picker {
    query:String,
    pending:Option<Instant>,
    selected:Vec<Choice>,
    last_video:bool,
    pub request:Option<u64>,
    pub priority_request:Option<u64>,
    pub priority:Vec<Peer>,
    restart:bool,
    existing:Option<conference::Existing>,
    pub matches:Vec<Peer>,
    local_index: HashMap<i64, LocalEntry>,
    pub error:Option<String>,
    pub closed:bool,
    focus:bool,
    selection:crate::ui::multi_select::Selection,
    cursor:Option<usize>,
    reveal:bool,
}

pub(in crate::ui) fn eligible(user:&User,owner:i64)->bool {
    user.id().bot_api_dialog_id().is_some_and(|id|id>0 && id!=owner && id%1000!=0)
        && !user.is_self() && !user.deleted() && !user.is_bot()
}


pub(in crate::ui) fn search_matches(name:&str,username:&str,term:&str)->bool{
    term.split_whitespace().all(|word|{
        let word=word.trim_start_matches('@');
        name.split_whitespace().any(|token|token.starts_with(word)) || username.starts_with(word)
    })
}

// PeerData::fillNames indexes the first active username, which may be a
// collectible. Contact names and handles can change on a directory refresh.
fn active_handle<'a>(handles: Option<&'a [tl::enums::Username]>, single: Option<&'a str>) -> &'a str {
    if let Some(handles) = handles {
        return handles.iter().find_map(|name| {
            let tl::enums::Username::Username(name) = name;
            name.active.then_some(name.username.as_str())
        }).unwrap_or_default();
    }
    single.unwrap_or_default()
}

struct LocalEntry {
    name: String,
    handle: String,
    index: Index,
}

fn local_match(
    entries: &mut HashMap<i64, LocalEntry>,
    id: i64,
    name: &str,
    handle: &str,
    words: &Query,
) -> bool {
    if words.empty() {
        return true;
    }
    // Keep the index only as long as this picker. Repainting a hover or an
    // animated avatar must not transliterate the entire contact list again.
    let create = || LocalEntry {
        name: name.to_owned(),
        handle: handle.to_owned(),
        index: Index::new(name, [handle]),
    };
    let item = entries.entry(id).or_insert_with(create);
    if item.name != name || item.handle != handle {
        *item = create();
    }
    words.matches(&item.index)
}

struct Contact<'a>{ name:String, user:&'a User, id:i64, remote:bool }

// PeerListContent::selectSkip passes through the first row when moving
// between an empty cursor and the rest of the list, even with Page Down.
fn skip_row(current: Option<usize>, delta: isize, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let Some(index) = current.map(|i| i.min(last)) else {
        return (delta > 0).then_some(0);
    };
    if index == 0 && delta < 0 {
        return None;
    }
    Some(index.saturating_add_signed(delta).min(last))
}

impl Picker {
    pub fn new()->Self{Self{focus:true,..Default::default()}}
    pub fn restart(existing:Option<conference::Existing>,request:u64)->Self{
        Self{restart:true,priority_request:Some(request),existing,..Self::new()}
    }
    pub fn selected_name(&self,id:i64)->Option<&str>{
        self.selected.iter().find(|u|u.id==id).map(|u|u.label.as_str())
    }
    fn clear_search(&mut self){
        self.query.clear();
        self.request=None;
        self.pending=None;
        self.matches.clear();
        self.error=None;
        self.cursor=None;
        self.focus=true;
    }
    fn choose(&mut self,id:i64,label:String,mode:Option<bool>,limit:usize)->bool{
        if let Some(idx)=self.selected.iter().position(|p|p.id==id){
            if let Some(video)=mode{
                self.selected[idx].video=video;
                self.last_video=video;
            }else{self.selected.remove(idx);}
        }else{
            if self.selected.len()>=limit{return false;}
            let video=mode.unwrap_or(self.last_video);
            self.last_video=video;
            self.selected.push(Choice{id,label,video});
        }
        self.clear_search();
        true
    }
    fn target(&self)->Target{
        if let Some(room)=&self.existing{
            return room.target(self.selected.iter().map(|p|(p.id,p.video)).collect());
        }
        if let [peer]=&self.selected[..] && !self.restart {Target::User{id:peer.id,video:peer.video}}
        else{Target::Conference(self.selected.iter().map(|p|(p.id,p.video)).collect())}
    }

    fn search(&mut self,ui:&mut egui::Ui,app:&mut RAyugramApp,top:Rect)->f32{
        let selected=self.selected.iter().map(|p|(p.id,p.label.as_str(),false)).collect::<Vec<_>>();
        let (max_height,remove,changed)=self.selection.show(ui,app,top,&selected,&mut self.query,&mut self.focus);
        if let Some(i)=remove{self.selected.remove(i);self.focus=true;}
        if changed{
            self.request=None;self.matches.clear();self.error=None;
            self.cursor=None;
            self.pending=(self.query.trim().chars().count()>=3).then(||Instant::now()+Duration::from_millis(400));
        }
        if let Some(deadline)=self.pending{
            if deadline<=Instant::now(){
                self.pending=None;
                self.request=Some(submit(app,Action::Search(self.query.trim().into(),crate::telegram::search::ChatType::Private)));
            }else{ui.ctx().request_repaint_after(deadline.saturating_duration_since(Instant::now()));}
        }
        max_height
    }

    fn size(&mut self, root: &egui::Ui, app: &RAyugramApp) -> Vec2 {
        // PeerListBox measures the list before search. Do not freeze a
        // loading placeholder when the initial contact request is pending.
        if (app.directory.peers.is_empty() && app.directory.pending.is_some())
            || self.priority_request.is_some()
        {
            return crate::ui::multi_select::Selection::default().list_size(root, || 0.);
        }
        let peers = self.priority.iter().chain(&app.directory.peers);
        self.selection.list_size(root, || {
            let ids = peers.filter_map(|peer| match peer {
                Peer::User(user) if eligible(user,app.account.id) => user.id().bot_api_dialog_id(),
                _ => None,
            }).collect::<HashSet<_>>();
            if self.restart {
                12. + 52. * ids.len() as f32
            } else {
                3. * ROW_MARGIN + NEW_CALL + ROW * ids.len() as f32
            }
        })
    }

    pub(super) fn show(&mut self,root:&egui::Ui,app:&mut RAyugramApp,dialogs:&mut Dialogs)->Intent{
        let mut result=Intent::Stay;
        let mut input=Pick::None;
        let mut back=false;
        let mut escape_query=false;
        let modal=join::dialog(root,"create-call-box").show(root.ctx(),|ui|{
            let r=bounds(ui,self.size(root,app));
            let top=if self.restart{conference::inactive(ui,r)}
            else{join::heading(ui,r,crate::telegram::settings_security::labels::tr("lng_confcall_create_title","Новый звонок"));48.};
            let search=Rect::from_min_size(r.min+vec2(0.,top),vec2(r.width(),44.));
            // Give the text field menu the key first, even in the frame
            // where the popup is dismissed.
            let menu_open = egui::Popup::is_any_open(ui.ctx());
            let old_query = !self.query.is_empty();
            if menu_open && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.focus = true;
            }
            if old_query && !menu_open && ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape)){
                self.clear_search();escape_query=true;
            }
            let height=self.search(ui,app,search);
            let words = Query::new(&self.query);
            let mut seen=HashSet::new();
            let mut users=Vec::new();
            for (p,remote) in self.priority.iter().chain(app.directory.peers.iter()).map(|p|(p,false)).chain(self.matches.iter().map(|p|(p,true))) {
                let Peer::User(user)=p else{continue};
                if !eligible(user,app.account.id){continue;}
                let Some(id)=user.id().bot_api_dialog_id()else{continue};
                let name = display_name(user.first_name(), user.last_name());
                if !remote && !words.empty() {
                    let tl::enums::User::User(raw) = &user.raw else { continue };
                    let handle = active_handle(raw.usernames.as_deref(), raw.username.as_deref());
                    if !local_match(&mut self.local_index, id, &name, handle, &words) { continue; }
                }
                if seen.insert(id){users.push(Contact{id,user,name,remote});}
            }
            let priority=self.priority.iter().enumerate().filter_map(|(i,p)|Some((p.id().bot_api_dialog_id()?,i))).collect::<std::collections::HashMap<_,_>>();
            users.sort_by_cached_key(|p|(p.remote,priority.get(&p.id).copied().unwrap_or(usize::MAX),
                if p.remote{Vec::new()}else{crate::text::names::sort_key(&p.name)}));
            let count=users.len();
            let row_height = if self.restart { 52. } else { ROW };
            if count == 0 {
                self.cursor = None;
            } else if !menu_open && !egui::Popup::is_any_open(ui.ctx()) {
                // PeerListBox receives the content height without the title
                // or footer, including the search input.
                let page = ((r.height() - top - 54.).max(0.) / row_height) as isize;
                let delta = ui.input_mut(|i| {
                    if i.pointer.any_down() { return 0; }
                    for (key, delta) in [
                        (egui::Key::ArrowDown, 1), (egui::Key::ArrowUp, -1),
                        (egui::Key::PageDown, page), (egui::Key::PageUp, -page),
                    ] {
                        if i.consume_key(egui::Modifiers::NONE, key) { return delta; }
                    }
                    0
                });
                if delta != 0 {
                    self.cursor = skip_row(self.cursor, delta, count);
                    self.reveal = self.cursor.is_some();
                }
                if ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Enter)){
                    let p=&users[self.cursor.unwrap_or(0).min(count-1)];
                    input=Pick::Person(p.id,p.name.clone(),None);
                    self.focus=true;
                }
            }
            let view=Rect::from_min_max(search.min+vec2(0.,height),r.max-vec2(0.,54.));
            let mut child=ui.new_child(egui::UiBuilder::new().max_rect(view));
            let mut scroll=scroll::vertical(&child,"call-picker",false).auto_shrink([false,false]);
            if self.focus || old_query!=!words.empty(){scroll=scroll.vertical_scroll_offset(0.);}
            let area=scroll.show(&mut child,|ui|{
                ui.spacing_mut().item_spacing=Vec2::ZERO;
                if !self.restart && words.empty() {
                    ui.add_space(ROW_MARGIN);
                    if link_row(ui,"Пригласить по ссылке",NEW_CALL) && dialogs.pending.is_none() {
                        input=Pick::Link;
                    }
                }
                ui.add_space(if self.restart { SKIP } else { ROW_MARGIN });
                let now=Local::now();
                let mut global=false;
                for (i,p) in users.iter().enumerate(){
                    if p.remote && !global{
                        global=true;
                        let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),32.),Sense::hover());
                        ui.painter().text(r.left_center()+vec2(16.,0.),Align2::LEFT_CENTER,"Глобальный поиск",semibold(13.),color("windowActiveTextFg"));
                    }
                    let selected=self.selected.iter().find(|item|item.id==p.id).map(|item|item.video);
                    let active=self.cursor==Some(i);
                    let (row,_)=ui.allocate_exact_size(vec2(ui.available_width(),row_height),Sense::hover());
                    if active && self.reveal {
                        let mut target = row;
                        let margin = if self.restart { SKIP } else { ROW_MARGIN };
                        if i == 0 { target.min.y -= margin; }
                        if i + 1 == count { target.max.y += margin; }
                        ui.scroll_to_rect(target, None);
                        self.reveal = false;
                    }
                    if !ui.is_rect_visible(row){continue;}
                    if let Some(mode)=contact(ui,app,row,p,active,selected,now){input=Pick::Person(p.id,p.name.clone(),mode);}
                }
                ui.add_space(if self.restart { SKIP } else { ROW_MARGIN });
                if let Some(error)=dialogs.error.as_ref().or(self.error.as_ref()).or(app.directory.error.as_ref()){
                    ui.colored_label(color("attentionButtonFg"),error);
                }else if count==0{
                    ui.add_space(22.);
                    ui.vertical_centered(|ui|{
                        if self.pending.is_some() || self.request.is_some() || app.directory.pending.is_some(){
                            ui.spinner();
                        }else{ui.colored_label(color("windowSubTextFg"),if words.empty(){"Нет контактов"}else{"Ничего не найдено"});}
                    });
                }
            });
            scroll::overlay(&child,&area,scroll::Kind::Dialogs);
            scroll_edges(ui,&area,true);
            let bar=Rect::from_min_max(view.left_bottom(),r.max);
            let (create,left)=button(ui,bar,r.right()-10.,if self.selected.is_empty(){"Создать"}else{"Позвонить"},dialogs.pending.is_none());
            if create {result=Intent::Call(self.target());}
            back=button(ui,bar,left-6.,"Закрыть",true).0;
        });
        if (modal.should_close()&&!escape_query)||back{
            if dialogs.pending.is_none(){self.closed=true;dialogs.error=None;}
            return Intent::Stay;
        }
        match input{
            Pick::None=>(),
            Pick::Person(id,name,video)=>{
                if !self.choose(id,name,video,limit(app)){
                    self.error=Some("Достигнуто максимальное количество участников звонка.".into());
                }
            }
            Pick::Link=>{
                dialogs.pending=Some(submit(app,Action::CreateLink));
                dialogs.error=None;
            }
        }
        result
    }
}

enum Pick {None, Link, Person(i64,String,Option<bool>)}
fn contact(ui:&mut egui::Ui,app:&RAyugramApp,r:Rect,person:&Contact,active:bool,selected:Option<bool>,now:DateTime<Local>)->Option<Option<bool>>{
    let id=person.id;
    let key=ui.scope_id().with(("person",id));
    let hit=ui.interact(Rect::from_min_max(r.min,r.max-vec2(86.,0.)),key,Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let icon=|shift:f32|Rect::from_center_size(r.right_top()+vec2(-shift,26.),vec2(36.,52.));
    let audio=ui.interact(icon(68.),key.with("audio"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let video=ui.interact(icon(28.),key.with("video"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if active||hit.hovered()||audio.hovered()||video.hovered(){
        ui.painter().rect_filled(r,0.,color("windowBgOver"));
    }
    let name=app.display_text(&person.name);
    let small=r.height()==52.;
    let (photo,left,y1,y2)=if small{(40.,63.,16.,35.)}else{(42.,74.,18.,39.)};
    let at=r.left_center()+vec2(if small{32.}else{37.},0.);
    avatar(ui,app,at,id,name,if selected.is_some(){photo-6.}else{photo});
    if selected.is_some(){
        ui.painter().circle_stroke(at,photo*0.5,(2.,color("activeButtonBg")));
        let pos=at+vec2(13.,13.);
        ui.painter().circle_filled(pos,11.,color("windowBg"));
        ui.painter().circle_filled(pos,9.,color("activeButtonBg"));
        ui.painter().add(egui::Shape::line(vec![pos+vec2(-4.,0.),pos+vec2(-1.,3.),pos+vec2(5.,-3.)],(1.5,color("activeButtonFg"))));
    }
    let fg=color(if selected.is_some(){"windowActiveTextFg"}else{"windowFg"});
    let title=elided_text(ui,name,semibold(13.),fg,r.width()-left-86.).0;
    list_text(ui,r.min+vec2(left,y1),&title,semibold(13.),fg);
    let (status,online)=if person.remote && person.user.username().is_some(){
        (format!("@{}",person.user.username().unwrap_or_default()),true)
    }else{
        profile::presence_text(&profile::presence_from_raw(person.user.status()),now).unwrap_or_default()
    };
    let fg=color(if online{"windowActiveTextFg"}else{"windowSubTextFg"});
    let status=elided_text(ui,app.display_text(&status),FontId::proportional(13.),fg,r.width()-left-86.).0;
    list_text(ui,r.min+vec2(left,y2),&status,FontId::proportional(13.),fg);
    for (resp,v,texture,size) in [(&audio,false,mask!(ui,"menu/phone"),24.),(&video,true,mask!(ui,"info/info_media_video"),32.)]{
        let fg=color(if selected==Some(v){"windowActiveTextFg"}else if resp.hovered(){"menuIconFgOver"}else{"menuIconFg"});
        paint_icon(ui.painter(),&texture,Rect::from_center_size(resp.rect.center(),Vec2::splat(size)),fg);
        if selected!=Some(v) && activate_call(resp){return Some(Some(v));}
    }
    hit.clicked().then_some(None)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn same_person_switches_mode_without_duplicate_or_automatic_call(){
        let mut p=Picker::new();
        assert!(p.choose(7,"one".into(),Some(true),2));
        assert!(matches!(p.target(),Target::User{id:7,video:true}));
        assert!(p.choose(7,"one".into(),Some(false),2));
        assert!(matches!(p.target(),Target::User{id:7,video:false}));
        assert!(p.choose(3,"two".into(),Some(true),2));
        assert!(!p.choose(6,"three".into(),None,2));
        assert!(matches!(p.target(),Target::Conference(v) if v==vec![(7,false),(3,true)]));
        assert!(p.choose(3,"two".into(),None,2));
        assert!(p.choose(7,"one".into(),None,2));
        assert!(matches!(p.target(),Target::Conference(v) if v.is_empty()));
        assert!(search_matches("анна иванова","anna123","ив ан"));
        assert!(search_matches("анна иванова","anna123","@anna"));
        assert!(!search_matches("анна иванова","anna123","ванова"));
    }

    #[test]
    fn picker_matches_active_handle_words_and_refreshes_same_id() {
        let handle = |s: &str, active| tl::enums::Username::Username(tl::types::Username {
            active, editable: false, deletable: false, expired: false, username: s.to_owned(),
        });
        let aliases = [handle("gone", false), handle("member_77", true), handle("other", true)];
        let primary = active_handle(Some(&aliases), Some("other"));
        assert_eq!(primary, "member_77");
        assert_eq!(active_handle(None, Some("single")), "single");
        assert_eq!(active_handle(Some(&aliases[..1]), None), "");
        let mut names = HashMap::new();
        for term in ["7", "иван 77", "ivan", "bdfy", "@member", "JOSE"] {
            assert!(local_match(&mut names, 10, "Иван-José", primary, &Query::new(term)), "{term}");
        }
        assert!(!local_match(&mut names, 10, "Иван-José", primary, &Query::new("other")));
        assert!(!local_match(&mut names, 10, "Иван-José", "member", &Query::new("7")));
        assert!(!local_match(&mut names, 10, "Мария", "member", &Query::new("иван")));
        assert!(local_match(&mut names, 10, "Мария", "member", &Query::new("мар")));
        assert_eq!(names.len(), 1);
    }

    #[test]
    fn keyboard_paging_stops_on_first_row_and_never_wraps() {
        assert_eq!(skip_row(None, -1, 50), None);
        assert_eq!(skip_row(None, 16, 50), Some(0));
        assert_eq!(skip_row(Some(0), 16, 50), Some(16));
        assert_eq!(skip_row(Some(15), -16, 50), Some(0));
        assert_eq!(skip_row(Some(0), -1, 50), None);
        assert_eq!(skip_row(Some(16), 16, 20), Some(19));
        assert_eq!(skip_row(Some(19), 1, 0), None);
    }

    #[test]
    fn picker_consumes_escape_in_order_menu_search_then_list() {
        use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput};
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut picker = Picker::new();
        let mut dialogs = Dialogs::default();
        picker.query = "7".into();
        let mut frame = |picker: &mut Picker, events: Vec<Event>| {
            let mut output = ctx.run_ui(RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
                events,
                ..Default::default()
            }, |ui| {
                assert!(matches!(picker.show(ui, &mut app, &mut dialogs), Intent::Stay));
            });
            output.textures_delta.clear();
            output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(text) if text.galley.job.text == "7" => Some(text.pos + vec2(4., 7.)),
                _ => None,
            })
        };
        let secondary = |pos, pressed| Event::PointerButton {
            pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE,
        };
        let escape = || [true, false].map(|pressed| Event::Key {
            key: Key::Escape, physical_key: Some(Key::Escape), pressed, repeat: false, modifiers: Modifiers::NONE,
        }).to_vec();
        for _ in 0..3 { frame(&mut picker, vec![]); }
        let pos = frame(&mut picker, vec![]).expect("search field");
        frame(&mut picker, vec![Event::PointerMoved(pos), secondary(pos, true)]);
        frame(&mut picker, vec![secondary(pos, false)]);
        frame(&mut picker, vec![]);
        assert!(egui::Popup::is_any_open(&ctx));
        frame(&mut picker, escape());
        frame(&mut picker, vec![]);
        assert!(!egui::Popup::is_any_open(&ctx));
        assert_eq!(picker.query, "7");
        frame(&mut picker, vec![Event::Text("5".into())]);
        assert_eq!(picker.query, "75");
        assert!(!picker.closed);
        frame(&mut picker, escape());
        assert!(picker.query.is_empty());
        assert!(!picker.closed);
        frame(&mut picker, escape());
        assert!(picker.closed);
    }
}
