use super::*;
use super::recipients::{Hit,Row};
use crate::telegram::{call_log::{Action,Outcome},forum,saved,search::ChatType};
use crate::ui::channel_settings::{footer_response,modal_footer_button};
use grammers_client::peer::Peer;
use std::time::Duration;

mod share;
mod profile;
use crate::telegram::forwarding::links::Attachment;

enum Payload {Forward(Draft),Reply(i64,Box<Message>,Option<crate::telegram::reply::Quote>),Files(Vec<std::path::PathBuf>),Link(share::Link),Profile(Box<profile::Share>)}
// A media-only window can host the entire picker but has no compose bar.
// Only carry the chosen draft across the pane swap. Never send on handoff.
pub(in crate::ui) struct Handoff {
    account: i64,
    draft: Draft,
    id: i64,
    chat: Option<Chat>,
    topic: Option<i32>,
    direct: Option<saved::Source>,
}

impl Handoff {
    pub(in crate::ui) fn install(self, app: &mut App) {
        if self.account != app.account.id || app.peer_info.detached_media() || app.forwarding.selecting() {
            return;
        }
        let mut picker = Picker::new(self.draft);
        if !picker.install(app, self.id, self.chat, self.topic, self.direct) {
            app.forwarding.picker = Some(picker);
        }
    }
}

pub(super) struct Picker{
    payload:Payload,
    query:String,
    search:multi_select::Selection,
    selected:Vec<(i64,String)>,
    focus:bool,
    cursor:Option<usize>,
    folder:i32,
    comment:String,
    remote:Vec<Peer>,
    pending:Option<Instant>,
    pub(super) search_id:Option<u64>,
    error:Option<String>,
    threads:Option<threads::BoxState>,
    schedule:Option<schedule::When>,
}

enum ActionUi{
    Close,
    Toggle(i64,String),
    Open(i64,Option<Chat>),
    Send(Options),
    Schedule,
    None,
}

impl Picker{
    pub(super) fn new(draft:Draft)->Self{
        Self::with(Payload::Forward(draft))
    }
    pub(super) fn reply(chat:i64,message:Message,quote:Option<crate::telegram::reply::Quote>)->Self{
        Self::with(Payload::Reply(chat,Box::new(message),quote))
    }
    pub(super) fn reply_deleted(&self,chat:i64,ids:&std::collections::HashSet<i32>)->bool{
        matches!(&self.payload,Payload::Reply(source,m,_) if *source==chat && ids.contains(&m.id))
    }
    pub(super) fn files(files:Vec<std::path::PathBuf>)->Self{Self::with(Payload::Files(files))}
    pub(super) fn profile(app:&App,item:Attachment)->Self{Self::with(Payload::Profile(Box::new(profile::Share::new(app,item))))}
    pub(super) fn save_profile_item(app:&mut App,item:Attachment){
        let mut share=profile::Share::new(app,item);
        let mut error=None;
        if !share.choose(app,app.account.id,None,None,None,&mut error) {
            app.global_error=Some(error.unwrap_or_else(||"Не удалось добавить в Избранное".into()));
        }
    }
    pub(super) fn draft(&self)->Option<&Draft>{
        match &self.payload {
            Payload::Forward(d)=>Some(d),
            Payload::Link(link)=>link.timed.as_ref().map(|(draft,_)|draft),
            _=>None,
        }
    }
    pub(super) fn draft_mut(&mut self)->Option<&mut Draft>{
        match &mut self.payload {
            Payload::Forward(d)=>Some(d),
            Payload::Link(link)=>link.timed.as_mut().map(|(draft,_)|draft),
            _=>None,
        }
    }
    fn with(payload:Payload)->Self{
        Self{payload,query:String::new(),focus:true,search:Default::default(),selected:vec![],
            cursor:None,folder:0,comment:String::new(),remote:vec![],pending:None,search_id:None,error:None,
            threads:None,schedule:None}
    }
    fn reset_query(&mut self){
        self.query.clear();
        self.cursor=None;
        self.remote.clear();
        self.pending=None;
        self.search_id=None;
        self.error=None;
        self.focus=true;
    }
    fn toggle(&mut self,id:i64,name:String){
        if let Some(index)=self.selected.iter().position(|(s,_)|*s==id){
            self.selected.remove(index);
        }else if self.selected.len()<100{
            self.selected.push((id,name));
        }
        self.reset_query();
    }
    pub(super) fn awaiting(&self,chat:i64,token:u64)->bool{
        self.threads.as_ref().is_some_and(|t|t.chat.id==chat&&t.token==Some(token))
    }
    pub(super) fn forum(&mut self,result:Result<forum::Response,String>){
        if let Some(threads)=&mut self.threads{threads.forum(result);}
    }
    pub(super) fn direct(&mut self,result:saved::DirectSources){
        if let Some(threads)=&mut self.threads{threads.direct(result);}
    }
    pub(super) fn results(&mut self,result:Result<Outcome,String>){
        self.search_id=None;
        match result{
            Ok(Outcome::Found(peers))=>self.remote=peers,
            Err(error)=>self.error=Some(error),
            _=>()
        }
    }
    fn recipients(&self)->Vec<i64>{self.selected.iter().map(|s|s.0).collect()}
    fn process_query(&mut self,ctx:&egui::Context,app:&mut App,changed:bool){
        if changed{
            self.remote.clear();
            self.cursor=None;
            self.search_id=None;
            self.error=None;
            self.pending=(app.worker.is_some()&&self.query.trim().chars().count()>=3)
                .then(||Instant::now()+Duration::from_millis(400));
        }
        if let Some(at)=self.pending{
            let remaining=at.saturating_duration_since(Instant::now());
            if remaining.is_zero(){
                let request_id=app.next_request_id();
                self.search_id=Some(request_id);
                self.pending=None;
                app.send(Command::CallLogAction{request_id,action:Action::Search(self.query.trim().into(),ChatType::All)});
            }else{ctx.request_repaint_after(remaining);}
        }
    }
    fn send(&mut self,app:&mut App,options:Options)->bool{
        if matches!(self.payload,Payload::Link(_)){return self.submit_link(app,options);}
        let text=crate::text::composer::parse_outgoing(self.comment.trim());
        let Some(draft)=self.draft()else{return false};
        let ok=submit(app,draft,self.recipients(),None,text,options);
        if ok {app.storage_ui.downloads.drop_selection();}
        else if let Some((message,_))=app.status_notice.take(){self.error=Some(message);}
        ok
    }
    fn open(&mut self,app:&mut App,id:i64,chat:Option<Chat>)->bool{
        if let Some(draft)=self.draft() && draft.audio.is_some() && !music_allowed(app,id) {
            self.error=Some("В этот чат нельзя отправлять музыку.".into());
            return false;
        }
        if id==app.account.id && let Some(draft)=self.draft() &&
            (draft.sources.first().is_some_and(|s|s.chat!=id) || draft.audio.as_ref().is_some_and(|a|a.origin!=id)){
            let ok=submit(app,draft,vec![id],None,Default::default(),Options::default());
            if ok{app.storage_ui.downloads.drop_selection();}
            else if let Some((message,_))=app.status_notice.take(){self.error=Some(message);}
            return ok;
        }
        if let Some(chat)=chat.as_ref(){
            if !recipients::acceptable(app,chat)||chat.id!=id{return false;}
            if recipients::nested(chat){
                self.threads=Some(threads::BoxState::new(app,chat.clone()));
                return false;
            }
        }
        self.install(app,id,chat,None,None)
    }
    fn install(&mut self,app:&mut App,id:i64,chat:Option<Chat>,topic:Option<i32>,direct:Option<saved::Source>)->bool{
        if app.sending.contains(&id)||app.ayu.streamer_mode||id==0||chat.as_ref().is_some_and(|c|c.id!=id||!recipients::acceptable(app,c)){
            self.error=Some("Сейчас переслать сообщение нельзя.".into());
            return false;
        }
        if let Payload::Profile(share)=&mut self.payload {
            return share.choose(app, id, chat, topic, direct, &mut self.error);
        }
        if let Payload::Reply(source,message,_)=&self.payload && !app.allows_copy(*source,message){
            self.error=Some("Сообщение недоступно".into());return false;
        }
        if matches!(self.payload,Payload::Files(_)) && (!crate::ui::send_files::allowed(app,id)||app.attachments.active()||
            app.compose_message.as_ref().is_some_and(|(c,_,m)|*c==id&&*m==crate::app::ComposeMode::Edit)){
            self.error=Some(tr("lng_forward_send_files_cant","В этот чат нельзя отправлять файлы.").into());
            return false;
        }
        if app.peer_info.detached_media() && let Some(draft) = self.draft() {
            app.peer_info.open_forward_draft(Handoff {
                account: app.account.id,
                draft: draft.clone(),
                id,
                chat,
                topic,
                direct,
            });
            return true;
        }
        let dest=Destination{chat:id,topic,direct:direct.as_ref().map(|s|s.id)};
        if let Some(chat)=chat&&!app.chats.iter().chain(&app.archived_chats).any(|c|c.id==id){
            app.select_discovered_chat(chat);
        }else{app.select_chat(id);}
        if let Some(topic)=topic{app.select_forum_topic(id,topic);}
        if let Some(row)=direct{
            if app.direct_topics.chat!=Some(id){
                app.direct_topics=Default::default();
                app.direct_topics.chat=Some(id);
            }
            let peer=row.id;
            if !app.direct_topics.rows.iter().any(|p|p.id==peer){app.direct_topics.rows.push(row);}
            app.select_direct_topic(id,Some(peer));
        }
        if app.selected_chat!=Some(id)||Destination::active(app,id)!=dest{
            self.error=Some("Чат ещё не синхронизирован".into());
            return false;
        }
        if let Payload::Files(paths)=&mut self.payload{
            if !crate::ui::send_files::from_shell(app,id,paths){
                self.error=Some(tr("lng_forward_send_files_cant","В этот чат нельзя отправлять файлы.").into());
                return false;
            }
            if app.show_settings{crate::ui::ayu_settings::close_panel(app);}
            app.close_emoji_panel();
            return true;
        }
        if app.show_settings{crate::ui::ayu_settings::close_panel(app);}
        if let Payload::Forward(draft)=&self.payload{
            if draft.audio.is_some(){app.peer_info=Default::default();}
            app.forwarding.drafts.insert(dest,draft.clone());
        }
        if let Payload::Reply(source,message,quote)=&self.payload{
            app.forwarding.drafts.remove(&dest);
            app.reply_with(id,*source,(**message).clone(),quote.clone());
        }else{app.cancel_compose();}
        app.close_emoji_panel();
        app.context.memory_mut(|m|m.request_focus(chats::compose_field_id(id)));
        true
    }

    pub(super) fn show(&mut self,root:&egui::Ui,app:&mut App)->bool{
        if let Payload::Profile(share)=&mut self.payload && share.confirming() {
            return share.confirm(root,app,&mut self.error);
        }
        if let Some(thread)=&mut self.threads{
            let decision=thread.show(root,app);
            match decision{
                threads::Choice::Cancel=>{self.threads=None;self.focus=true;}
                threads::Choice::Stay=>{}
                threads::Choice::Open(chat,topic,direct)=>{
                    let label=thread.label(chat.id,topic,direct.as_ref());
                    self.threads=None;
                    if matches!(self.payload,Payload::Link(_)){
                        self.select_thread(app,chat,label,topic,direct);
                        return false;
                    }
                    if topic.is_none()&&direct.is_none(){return self.open(app,chat.id,Some(chat));}
                    return self.install(app,chat.id,Some(chat),topic,direct);
                }
            }
            return false;
        }
        if let Some(when)=&mut self.schedule{
            match when.show(root,app){
                schedule::Decision::Cancel=>{self.schedule=None;self.focus=true;}
                schedule::Decision::Stay=>{}
                schedule::Decision::Send(options)=>{self.schedule=None;return self.send(app,options);}
            }
            return false;
        }
        if matches!(self.payload,Payload::Link(_)){return self.link_box(root,app);}
        let mut action=ActionUi::None;
        let popup=egui::Popup::is_any_open(root.ctx());
        let modal=join::dialog(root,"forward-dialog").show(root.ctx(),|ui|{
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            let height=if matches!(self.payload,Payload::Forward(_)|Payload::Profile(_)){1001.}else{648.};
            let (r,_)=ui.allocate_exact_size(vec2(364.,height).min(crate::ui::window::body_rect(root).size()-vec2(20.,22.)),Sense::hover());
            join::heading(ui,r,if matches!(self.payload,Payload::Reply(..)){tr("lng_reply_in_another_title","Отправить ответ...")}else{tr("lng_forward_choose","Переслать...")});
            let mut reset=false;
            if !popup&&!self.query.is_empty()&&ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape)){
                self.reset_query();
                reset=true;
            }
            let top=Rect::from_min_size(r.min+vec2(0.,48.),vec2(r.width(),44.));
            let selected=self.selected.iter().map(|s|(s.0,s.1.as_str(),false)).collect::<Vec<_>>();
            let (h,remove,changed)=self.search.show(ui,app,top,&selected,&mut self.query,&mut self.focus);
            if let Some(i)=remove{self.selected.remove(i);self.focus=true;}
            self.process_query(ui.ctx(),app,changed);
            let tabs=Rect::from_min_size(top.min+vec2(0.,h),vec2(r.width(),34.));
            let folders=!matches!(self.payload,Payload::Reply(..)|Payload::Profile(..))&&self.query.is_empty()&&app.filters.len()>1;
            if folders&&recipients::tabs(ui,&app.filters,tabs,&mut self.folder){self.cursor=None;self.focus=true;reset=true;}
            let selected=!self.selected.is_empty();
            let footer=Rect::from_min_max(r.left_bottom()-vec2(0.,54.),r.max);
            let comment=Rect::from_min_max(footer.min-vec2(0.,46.),footer.right_top());
            let view=Rect::from_min_max(if folders{tabs.left_bottom()}else{tabs.min},
                if selected{comment.right_top()}else{footer.right_top()});
            let rows=recipients::rows(app,&self.query,self.folder,&self.remote);
            let comment_id=ui.scope_id().with("comment");
            let writing=ui.memory(|m|m.has_focus(comment_id));
            let mut reveal=false;
            if !popup&&!writing&&!rows.is_empty(){
                for (key,step) in [(egui::Key::ArrowDown,1),(egui::Key::ArrowUp,-1),
                    (egui::Key::PageDown,6),(egui::Key::PageUp,-6)]{
                    if ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,key)){
                        self.cursor=Some(self.cursor.map_or(0,|i|i.saturating_add_signed(step)).min(rows.len()-1));
                        reveal=true;
                    }
                }
                if let Some(row)=self.cursor.and_then(|i|rows.get(i))
                    &&ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Enter)){
                    action=choose(row,if selected{Hit::Select}else{Hit::Open});
                }
            }
            let mut list=ui.new_child(egui::UiBuilder::new().max_rect(view));
            list.set_clip_rect(view.intersect(ui.clip_rect()));
            let mut scroll=scroll::vertical(&list,"forward-recipients",false).auto_shrink([false,false]);
            if reset||changed{scroll=scroll.vertical_scroll_offset(0.);}
            let area=scroll.show(&mut list,|ui|{
                ui.spacing_mut().item_spacing=Vec2::ZERO;
                ui.add_space(9.);
                let mut remote=false;
                for (index,row) in rows.iter().enumerate(){
                    if row.remote&&!remote{
                        remote=true;
                        let (label,_)=ui.allocate_exact_size(vec2(ui.available_width(),32.),Sense::hover());
                        ui.painter().text(label.left_center()+vec2(16.,0.),Align2::LEFT_CENTER,"Глобальный поиск",semibold(13.),color("windowActiveTextFg"));
                    }
                    let (row_rect,_)=ui.allocate_exact_size(vec2(ui.available_width(),56.),Sense::hover());
                    let active=self.cursor==Some(index);
                    if reveal&&active{ui.scroll_to_rect(row_rect,None);}
                    if !ui.is_rect_visible(row_rect){continue;}
                    let checked=self.selected.iter().any(|s|s.0==row.id);
                    if let Some(hit)=recipients::paint(ui,app,row_rect,row,active,checked,selected,self.draft().is_some()){action=choose(row,hit);}
                }
                if rows.is_empty(){
                    ui.add_space(24.);
                    ui.vertical_centered(|ui|{
                        if self.pending.is_some()||self.search_id.is_some(){ui.spinner();}
                        else{ui.colored_label(color("windowSubTextFg"),"Ничего не найдено");}
                    });
                }
            });
            scroll::overlay(&list,&area,scroll::Kind::Dialogs);
            if let Some(error)=&self.error{
                let line=Rect::from_min_max(view.left_bottom()-vec2(0.,34.),view.max);
                ui.painter().rect_filled(line,0.,color("windowBg"));
                appearance::paint_left_elided(ui,line,error,FontId::proportional(13.),color("attentionButtonFg"),line.left()+16.,line.right()-16.);
            }
            let mut right=footer.right()-10.;
            if selected{
                ui.painter().hline(comment.x_range(),comment.top(),(1.,color("shadowFg")));
                let enter=!popup&&writing&&ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Enter));
                ui.put(comment.shrink2(vec2(14.,6.)),egui::TextEdit::multiline(&mut self.comment).id(comment_id)
                    .desired_rows(1).char_limit(4096).hint_text("Комментарий").frame(egui::Frame::NONE)
                    .font(FontId::proportional(13.)).text_color(color("windowFg")).align(Align2::LEFT_CENTER));
                let (send,left)=footer_response(ui,footer,right,tr("lng_forward_send","Отправить"),true,false);
                right=left-6.;
                if send.clicked()||enter{action=ActionUi::Send(Options::default());}
                let peers=self.recipients();
                egui::Popup::context_menu(&send).frame(history_menu::history_popup_frame()).style(history_menu::menu_style)
                    .align(egui::RectAlign::TOP_START).show(|ui|{
                        if let Some(draft)=self.draft_mut(){options(ui,draft);}
                        match schedule::menu(ui,app,&peers){
                            schedule::Entry::None=>(),
                            schedule::Entry::When=>action=ActionUi::Schedule,
                            schedule::Entry::Send(value)=>action=ActionUi::Send(value),
                        }
                    });
            }
            if modal_footer_button(ui,footer,right,"Отмена",true).0{action=ActionUi::Close;}
        });
        if modal.should_close()&&!popup{return true;}
        match action{
            ActionUi::Open(id,chat)=>return self.open(app,id,chat),
            ActionUi::Toggle(id,name)=>if let Some(draft)=self.draft(){
                if draft.audio.is_some() && !self.selected.iter().any(|row|row.0==id) && !music_allowed(app,id){
                    self.error=Some("В этот чат нельзя отправлять музыку.".into());
                } else {self.toggle(id,name);}
            },
            ActionUi::Close=>return true,
            ActionUi::Send(opts)=>return self.send(app,opts),
            ActionUi::Schedule=>{self.schedule=Some(schedule::When::new(app,&self.recipients()));}
            ActionUi::None=>(),
        }
        false
    }
}

fn choose(row:&Row<'_>,hit:Hit)->ActionUi{
    match hit{
        Hit::Open=>ActionUi::Open(row.id,row.resolve()),
        Hit::Select if !row.nested()=>ActionUi::Toggle(row.id,row.name.to_string()),
        Hit::Select=>ActionUi::None,
    }
}

pub(super) fn options(ui:&mut egui::Ui,draft:&mut Draft){
    if draft.audio.is_some(){return;}
    let label=if draft.names.len()>1{tr("lng_forward_show_senders","Показать имена отправителей")}
        else{tr("lng_forward_show_sender","Показать имя отправителя")};
    let caption=if draft.sources.len()>1{tr("lng_forward_show_captions","Показать подписи")}
        else{tr("lng_forward_show_caption","Показать подпись")};
    let width=ui.painter().layout_no_wrap(label.into(),FontId::proportional(13.),color("windowFg")).size().x+71.;
    ui.set_width(width.max(239.).ceil());
    ui.spacing_mut().item_spacing=Vec2::ZERO;
    for (i,(text,on)) in [(label,!draft.hide_author),(caption,!draft.hide_caption)].into_iter().enumerate(){
        if i==1&&!draft.captions{break;}
        let hit=chats::menu_row(ui,None,"",color("windowFg"));
        if on{
            paint_icon(ui.painter(),&controls::check_icon(ui),
                Rect::from_center_size(hit.rect.left_center()+vec2(27.,0.),vec2(14.,10.)),color("activeButtonBg"));
        }
        ui.painter().text(hit.rect.left_center()+vec2(54.,0.),Align2::LEFT_CENTER,text,FontId::proportional(13.),color("windowFg"));
        if hit.clicked(){
            if i==0{draft.hide_author=on;if !on{draft.hide_caption=false;}}
            else{draft.hide_caption=on;if on{draft.hide_author=true;}}
            ui.close();
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use egui::{Event,Key,PointerButton,Pos2,pos2};
    use crate::app::test_dialog;

    fn draft()->Draft{
        Draft{audio:None,sources:vec![Source{chat:8,message:11,media:Some(100)}],
            names:vec!["Тест".into()],preview:"Текст".into(),captions:true,
            hide_author:false,hide_caption:false}
    }

    #[test]
    fn playlist_uses_forward_picker_and_an_audio_draft_without_synthetic_messages(){
        let ctx=egui::Context::default();
        let mut app=App::isolated(&ctx);
        app.account.id=5;
        app.selected_chat=Some(8);
        app.chats=vec![test_dialog(8),test_dialog(19)];
        let file=grammers_tl_types::types::InputDocument{id:72,access_hash:81,file_reference:vec![1,2]};
        forward_track(&mut app,8,file,"Тест".into());
        let mut picker=app.forwarding.picker.take().unwrap();
        let d=picker.draft().unwrap();
        assert!(d.sources.is_empty()&&d.audio.as_ref().unwrap().input.id==72);
        let target=app.chats[1].clone();
        assert!(picker.open(&mut app,19,Some(target)));
        assert!(has_draft(&app,19)&&!has_draft(&app,8));
        let dst=Destination::active(&app,19);
        assert_eq!(app.forwarding.drafts[&dst].preview,"Тест");
        assert!(app.forwarding.pending.is_empty()&&app.sending.is_empty());
        send_draft(&mut app,19,"Текст".into());
        assert!(has_draft(&app,19));
        assert_eq!(app.take_composer_draft(19),"Текст");
        assert!(app.forwarding.pending.is_empty());
    }

    #[test]
    fn picker_keeps_separate_compose_drafts_and_clears_only_deleted_sources(){
        let ctx=egui::Context::default();
        let mut app=App::isolated(&ctx);
        app.account.id=5;
        app.selected_chat=Some(8);
        app.chats=vec![test_dialog(8),test_dialog(19)];
        let mut picker=Picker::new(draft());
        let target=app.chats[1].clone();
        assert!(picker.open(&mut app,19,Some(target)));
        assert!(has_draft(&app,19)&&!has_draft(&app,8));
        assert_eq!(app.selected_chat,Some(19));
        assert!(app.forwarding.pending.is_empty());
        send_draft(&mut app,19,"ещё текст".into());
        assert!(has_draft(&app,19));
        assert_eq!(app.take_composer_draft(19),"ещё текст");
        app.forum.chat=Some(19);
        app.forum.all=false;
        app.forum.selected=Some(33);
        assert!(!has_draft(&app,19));
        let key=Destination::active(&app,19);
        let mut other=draft();
        other.sources[0].chat=7;
        app.forwarding.drafts.insert(key,other);
        assert!(has_draft(&app,19));
        app.forum.selected=Some(34);
        assert!(!has_draft(&app,19));
        app.forwarding.picker=Some(picker);
        app.forwarding.deleted(8,&[11].into_iter().collect());
        assert!(!app.forwarding.selecting());
        assert_eq!(app.forwarding.drafts.len(),1);
        app.forum.selected=Some(33);
        assert!(has_draft(&app,19));
        cancel(&mut app,19);
        assert!(app.forwarding.drafts.is_empty());
    }

    #[test]
    fn late_search_and_topic_results_cannot_take_over_another_chat(){
        let ctx=egui::Context::default();
        let mut app=App::isolated(&ctx);
        app.account.id=5;
        let mut picker=Picker::new(draft());
        picker.search_id=Some(999);
        picker.toggle(7,"Первая запись".into());
        picker.toggle(9,"Вторая запись".into());
        picker.toggle(7,"Первая запись".into());
        assert_eq!(picker.recipients(),[9]);
        assert!(picker.search_id.is_none());
        picker.toggle(9,String::new());
        let mut forum=test_dialog(-1000000000077);
        forum.kind=ChatKind::Group;
        forum.forum=true;
        let chat=forum.id;
        app.chats.push(forum.clone());
        app.selected_chat=Some(7);
        assert!(!picker.open(&mut app,chat,Some(forum)));
        let first=picker.threads.as_ref().unwrap().token.unwrap();
        app.forwarding.picker=Some(picker);
        assert!(app.forwarding.awaiting(chat,first));
        assert!(!app.forwarding.awaiting(7,first));
        assert!(!app.forwarding.awaiting(chat,first+1));
        app.forwarding.close_picker();
        assert!(!app.forwarding.awaiting(chat,first));
        assert_eq!(app.selected_chat,Some(7));
        assert_ne!(app.forum.chat,Some(chat));
    }

    #[test]
    fn context_choose_saved_opens_comment_then_reminder_and_escape_returns_to_selection(){
        let ctx=egui::Context::default();
        let mut app=App::isolated(&ctx);
        app.account.id=5;
        app.account.premium=true;
        app.chats=vec![test_dialog(7),test_dialog(489000),test_dialog(1271266957)];
        let rows=recipients::rows(&app,"",0,&[]);
        assert_eq!(rows.iter().map(|r|r.id).collect::<Vec<_>>(),[5,7]);
        app.forwarding.picker=Some(Picker::new(draft()));
        let mut time=0.;
        let mut frame=|app:&mut App,pos:Pos2,events:Vec<Event>|{
            time+=0.2;
            let mut out=ctx.run_ui(egui::RawInput{
                screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(910.,760.))),
                time:Some(time),events:std::iter::once(Event::PointerMoved(pos)).chain(events).collect(),
                ..Default::default()},|ui|show(ui,app));
            out.textures_delta.clear();
            out.shapes.into_iter().filter_map(|s|if let egui::Shape::Text(t)=s.shape{
                Some((t.galley.job.text.clone(),t.pos+t.galley.size()*0.5))
            }else{None}).collect::<Vec<_>>()
        };
        let mut go=|app:&mut App,label:&str,button:Option<PointerButton>|{
            let at=pos2(50.,150.);
            frame(app,at,vec![]);
            let labels=frame(app,at,vec![]);
            let pos=labels.iter().find_map(|(s,p)|(s==label).then_some(*p))
                .unwrap_or_else(||panic!("missing {label} in {labels:?}"));
            if let Some(button)=button{
                frame(app,pos,vec![]);
                for pressed in [true,false]{
                    frame(app,pos,vec![Event::PointerButton{button,pressed,pos,modifiers:Default::default()}]);
                }
            }else{
                for pressed in [true,false]{
                    frame(app,pos,vec![Event::Key{key:Key::Escape,physical_key:None,repeat:false,pressed,modifiers:Default::default()}]);
                }
            }
        };
        go(&mut app,"Избранное",Some(PointerButton::Secondary));
        go(&mut app,"Выберите чат",Some(PointerButton::Primary));
        assert_eq!(app.forwarding.picker.as_ref().unwrap().recipients(),[5]);
        go(&mut app,"Отправить",Some(PointerButton::Secondary));
        go(&mut app,"Задать напоминание",Some(PointerButton::Primary));
        go(&mut app,"Время напоминания",None);
        assert_eq!(app.forwarding.picker.as_ref().unwrap().recipients(),[5]);
        go(&mut app,"Избранное",None);
        assert!(!app.forwarding.selecting());
        assert!(app.forwarding.pending.is_empty()&&app.status_notice.is_none());

        // The same recipient list presented by Explorer never shows
        // "select" or forwards immediately, including to Saved Messages.
        let path=std::env::current_dir().unwrap().join("Cargo.toml");
        offer_files(&mut app,vec![path]);
        go(&mut app,"Избранное",Some(PointerButton::Secondary));
        assert!(!egui::Popup::is_any_open(&ctx));
        assert!(app.forwarding.selecting()&&!app.attachments.active());
        go(&mut app,"Избранное",Some(PointerButton::Primary));
        assert_eq!(app.selected_chat,Some(5));
        assert!(!app.forwarding.selecting()&&app.attachments.active());
        assert!(app.forwarding.pending.is_empty()&&app.sending.is_empty());
    }
}
