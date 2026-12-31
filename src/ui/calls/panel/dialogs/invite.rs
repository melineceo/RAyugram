//! calls_group_invite_controller.cpp. The group member list and contacts
//! have different semantics, including the extra add-to-chat confirmation.
use super::*;
use crate::{
    telegram::{calls::{InvitePage, Invitee, InvitationKind}, profile},
    ui::{call_log,multi_select,scroll as scroll_style},
};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Default)]
pub(in crate::ui::calls::panel) struct Picker{
    conference:bool,
    selection:multi_select::Selection,
    query:String,
    focus:bool,
    selected:Vec<Invitee>,
    known:HashSet<i64>,
    base:InvitePage,
    matches:InvitePage,
    request:Option<Uuid>,
    pending:Option<Instant>,
    error:Option<String>,
    cursor:Option<usize>,
    last_video:bool,
}

pub(super) enum Result { Stay, Confirm, Cancel, Link }

impl Dialog{
    pub(in crate::ui::calls::panel) fn invite(app:&RAyugramApp,v:&View,conference:bool)->Self{
        let mut picker=Picker{
            conference,focus:true,selection:multi_select::Selection::for_call(),
            ..Default::default()
        };
        picker.search(app,v,0);
        Self::Invite(Box::new(picker))
    }
}

impl Panel{
    pub(in crate::ui::calls) fn invite_page(&mut self,request:Uuid,result:std::result::Result<InvitePage,String>){
        if let Some(Dialog::Invite(picker))=&mut self.dialog{
            picker.receive(request,result);
        }
    }
}

fn id(peer:&Peer)->i64{peer.id().bot_api_dialog_id().unwrap_or_default()}

fn match_peer(p:&Peer,query:&str)->bool{
    let Peer::User(user)=p else{return false};
    query.is_empty() || call_log::contacts::search_matches(&user.full_name().to_lowercase(),&user.username().unwrap_or_default().to_lowercase(),query)
}

struct Row<'a>{
    peer:&'a Peer,
    member:bool,
    disabled:bool,
}

impl Picker{
    fn receive(&mut self,request:Uuid,result:std::result::Result<InvitePage,String>){
        if self.request!=Some(request){return;}
        self.request=None;
        match result{
            Ok(mut page)=>{
                self.known.extend(page.members.iter().map(id));
                let target=if self.query.trim().is_empty(){&mut self.base}else{&mut self.matches};
                target.next=page.next;
                target.members.append(&mut page.members);
                target.contacts.append(&mut page.contacts);
            }
            Err(error)=>self.error=Some(error),
        }
    }

    fn search(&mut self,app:&RAyugramApp,v:&View,offset:i32){
        let request=Uuid::new_v4();
        self.request=Some(request);
        self.pending=None;
        self.error=None;
        send(app,v,Control::FindInvitees{request,query:self.query.trim().to_owned(),offset});
    }

    fn changed(&mut self,app:&RAyugramApp,v:&View){
        self.error=None;
        self.matches=Default::default();
        self.cursor=None;
        self.request=None;
        if self.query.trim().is_empty(){
            self.pending=None;
            if self.base.contacts.is_empty() && self.base.members.is_empty(){self.search(app,v,0);}
        }else{
            self.pending=Some(Instant::now()+Duration::from_millis(250));
        }
    }

    fn rows(&self,v:&View)->Vec<Row<'_>>{
        let query=self.query.trim().to_lowercase();
        let mut seen=HashSet::new();
        let mut rows=Vec::new();
        for (users,member,remote) in [(&self.base.members,true,false),(&self.matches.members,true,true),(&self.base.contacts,false,false),(&self.matches.contacts,false,true)]{
            for p in users{
                let user=id(p);
                if (!remote && !match_peer(p,&query)) || !seen.insert(user){continue;}
                let disabled=v.room.members.iter().any(|m|m.id==user);
                rows.push(Row{peer:p,member:member||self.known.contains(&user),disabled});
            }
        }
        rows.sort_by_key(|row|!row.member);
        rows
    }

    fn toggle(&mut self,app:&mut RAyugramApp,v:&View,peer:Peer,video:Option<bool>){
        if let Some(index)=self.selected.iter().position(|p|id(&p.peer)==id(&peer)){
            if let Some(on)=video{
                self.selected[index].video=on;
                self.last_video=on;
            }else{self.selected.remove(index);}
        }else{
            // ConfInviteController::fullCount counts the current account too.
            if self.conference {
                let present=v.room.members.iter().map(|p|p.id).chain([app.account.id]).collect::<HashSet<_>>();
                if present.len()+self.selected.len()+1>=call_log::limit(app){
                    app.calls.notice=Some((tr("lng_group_call_invite_limit","Достигнуто максимальное количество участников.").to_owned(),Instant::now()));
                    return;
                }
            }
            if let Some(on)=video{self.last_video=on;}
            self.selected.push(Invitee{peer,video:self.conference && self.last_video});
        }
        self.focus=true;
        if !self.query.is_empty(){self.query.clear();self.changed(app,v);}
    }

    fn nonmembers(&self)->Vec<i64>{
        if self.conference{return Vec::new();}
        self.selected.iter().map(|item|id(&item.peer)).filter(|id|!self.known.contains(id)).collect()
    }
    fn send(&mut self,app:&RAyugramApp,v:&View,add:Vec<i64>){
        if self.selected.is_empty(){return;}
        send(app,v,Control::Invite{users:std::mem::take(&mut self.selected),add});
    }
    pub(super) fn confirm(&mut self,ui:&mut egui::Ui,app:&RAyugramApp,v:&View)->(bool,bool){
        let extra=self.nonmembers();
        if v.invitation_kind(app.account.id)!=Some(InvitationKind::Members)||extra.is_empty(){return (false,true);}
        let message_text=if let [target]=extra.as_slice(){
            let short=self.selected.iter().find(|item|id(&item.peer)==*target)
                .and_then(|p|match &p.peer{Peer::User(user)=>user.first_name(),_=>None}).unwrap_or_default();
            tr("lng_group_call_add_to_group_one","{user} не состоит в группе «{group}». Добавить этого пользователя в группу?").replace("{user}",app.display_text(short))
        }else if extra.len()==self.selected.len(){
            tr("lng_group_call_add_to_group_all","Эти пользователи не состоят в группе «{group}». Добавить их в группу?").to_owned()
        }else{tr("lng_group_call_add_to_group_some","Некоторые из этих пользователей не состоят в группе «{group}». Добавить их в группу?").to_owned()};
        let group=v.peer.as_ref().map(|p|name(p,app.ayu.streamer_mode)).unwrap_or_else(||app.display_text(&v.title).to_owned());
        let body_text=message(ui,&message_text.replace("{group}",&group));
        let r=body(ui,320.,94.+body_text.size().y,"");
        ui.painter().galley(r.min+vec2(24.,22.),body_text,color("groupCallMembersFg"));
        let (yes,cancel)=footer(ui,r,tr("lng_participant_invite","Пригласить"),true);
        if yes{self.send(app,v,extra);}
        (yes,cancel)
    }

    pub(super) fn show(&mut self,ui:&mut egui::Ui,app:&mut RAyugramApp,v:&View)->Result{
        let expected=if self.conference{InvitationKind::Conference}else{InvitationKind::Members};
        if v.invitation_kind(app.account.id)!=Some(expected){return Result::Cancel;}
        self.selected.retain(|item|!v.room.members.iter().any(|p|p.id==id(&item.peer)));
        let title=if self.conference {tr("lng_group_call_invite_conf","Добавить участников")}
            else{tr("lng_group_call_invite_title","Пригласить участников")};
        let r=body(ui,364.,f32::INFINITY,title);
        let top=Rect::from_min_size(r.min+vec2(0.,48.),vec2(r.width(),44.));
        if !self.query.is_empty() && ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape)){
            self.query.clear();
            self.focus=true;
            self.changed(app,v);
        }
        let labels=self.selected.iter().map(|x|(id(&x.peer),name(&x.peer,app.ayu.streamer_mode),false)).collect::<Vec<_>>();
        let chips=labels.iter().map(|(id,n,d)|(*id,n.as_str(),*d)).collect::<Vec<_>>();
        let (height,remove,changed)=self.selection.show(ui,app,top,&chips,&mut self.query,&mut self.focus);
        if let Some(i)=remove{self.selected.remove(i);}
        if changed{self.changed(app,v);}
        if let Some(at)=self.pending{
            if Instant::now()>=at{self.search(app,v,0);}
            else{ui.ctx().request_repaint_after(at.saturating_duration_since(Instant::now()));}
        }
        let list=Rect::from_min_max(r.min+vec2(0.,49.+height),r.max-vec2(0.,50.));
        let mut panel=ui.new_child(egui::UiBuilder::new().max_rect(list));
        panel.spacing_mut().item_spacing=Vec2::ZERO;
        let mut cursor=self.cursor;
        let rows=self.rows(v);
        let up=ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::ArrowUp));
        let down=ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::ArrowDown));
        if up||down{
            cursor=if up{
                (0..self.cursor.unwrap_or(rows.len())).rev().find(|i|rows.get(*i).is_some_and(|r|!r.disabled))
            }else{
                (self.cursor.map_or(0,|x|x+1)..rows.len()).find(|&i|!rows[i].disabled)
            };
            // Defer changing the keyboard cursor until the borrowed rows are drawn.
        }
        let mut pick=None;
        let mut section=None;
        let empty=self.query.trim().is_empty();
        let next=if empty{self.base.next}else{self.matches.next};
        let mut load=false;
        let enter=ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Enter));
        let mut retry=false;
        let mut via_link=false;
        let output=scroll_style::vertical(&panel,("invite-call",v.token(),&self.query),false).auto_shrink([false,false]).show(&mut panel,|ui|{
            let width=list.width();
            if self.conference && empty{
                ui.add_space(10.);
                let (line,button)=ui.allocate_exact_size(vec2(width,37.),Sense::click());
                if button.hovered(){ui.painter().rect_filled(line,0.,color("groupCallMembersBgOver"));}
                let fg=color("mediaviewTextLinkFg");
                icon!(ui,line.left_center()+vec2(35.,0.),Vec2::splat(24.),"info/edit/group_manage_links",fg);
                label(ui,line.left_center()+vec2(63.,0.),Align2::LEFT_CENTER,tr("lng_profile_add_via_link","Пригласить по ссылке"),semibold(14.),fg,width-74.);
                via_link=button.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
            }
            for (index,item) in rows.iter().enumerate(){
                if !self.conference && section!=Some(item.member){
                    if section.is_some(){ui.add_space(10.);}
                    let title=if item.member {tr("lng_group_call_invite_members","Участники группы")}
                        else if empty{tr("lng_contacts_header","Контакты")}else{tr("lng_group_call_invite_search_results","Результаты поиска")};
                    let (header,_)=ui.allocate_exact_size(vec2(width,27.),Sense::hover());
                    ui.painter().rect_filled(header,0.,color("groupCallMembersBgOver"));
                    ui.painter().text(header.left_bottom()+vec2(17.,-10.),Align2::LEFT_CENTER,title,FontId::proportional(14.),color("groupCallMembersFg"));
                    section=Some(item.member);
                    ui.add_space(10.);
                }
                let (r,_)=ui.allocate_exact_size(vec2(width,52.),Sense::hover());
                let focus=cursor==Some(index);
                if focus && (up||down){ui.scroll_to_rect(r,None);}
                if enter && focus && !item.disabled {pick=Some((item.peer.clone(),None));}
                if ui.is_rect_visible(r){
                    let selected=self.selected.iter().find(|p|id(&p.peer)==id(item.peer)).map(|p|p.video);
                    if let Some(mode)=person(ui,app,r,item,focus,selected,self.conference){pick=Some((item.peer.clone(),mode));}
                }
                if item.member {load=r.bottom()<=ui.clip_rect().bottom()+5.*52.;}
            }
            if rows.is_empty(){load=true;}
            if let Some(error)=&self.error{
                retry=row(ui,error,"",color("groupCallMemberMutedIcon"),None);
            }else if rows.is_empty(){
                let text=if self.request.is_some()||self.pending.is_some(){tr("lng_contacts_loading","Загрузка...")}else{tr("lng_contacts_not_found","Контакты не найдены")};
                let (r,_)=ui.allocate_exact_size(vec2(width,68.),Sense::hover());
                ui.painter().text(r.center(),Align2::CENTER_CENTER,text,FontId::proportional(13.),color("groupCallMemberNotJoinedStatus"));
            }
        });
        scroll_style::overlay(&panel,&output,scroll_style::Kind::Dialogs);
        if via_link {return Result::Link;}
        self.cursor=cursor;
        if let Some((peer,mode))=pick{self.toggle(app,v,peer,mode);}
        else if retry{self.search(app,v,next.unwrap_or_default());}
        else if load && self.error.is_none() && self.request.is_none() && self.pending.is_none() && let Some(offset)=next{
            self.search(app,v,offset);
        }
        let (invite,cancel)=if self.conference && self.selected.is_empty(){
            (false,done(ui,r,tr("lng_cancel","Отмена")))
        }else if self.conference{
            footer(ui,r,tr("lng_group_call_confcall_add","Позвонить"),true)
        }else{footer(ui,r,tr("lng_group_call_invite_button","Пригласить"),true)};
        if cancel{return Result::Cancel;}
        if invite{
            if !self.nonmembers().is_empty(){return Result::Confirm;}
            self.send(app,v,Vec::new());
            return Result::Cancel;
        }
        Result::Stay
    }
}

fn person(ui:&mut egui::Ui,app:&RAyugramApp,r:Rect,item:&Row<'_>,focused:bool,selected:Option<bool>,conference:bool)->Option<Option<bool>>{
    let Peer::User(user)=item.peer else{return None};
    let id=id(item.peer);
    let key=ui.scope_id().with(("invite-person",id));
    let right=if conference && !item.disabled{86.}else{0.};
    let sense=if item.disabled{Sense::hover()}else{Sense::click()};
    let hit=ui.interact(Rect::from_min_max(r.min,r.max-vec2(right,0.)),key,sense);
    if !item.disabled && (focused||hit.hovered()){
        ui.painter().rect_filled(r,0.,color("groupCallMembersBgOver"));
        if hit.hovered(){ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);}
    }
    let center=r.left_center()+vec2(32.,0.);
    let title=name(item.peer,app.ayu.streamer_mode);
    let checked=item.disabled || selected.is_some();
    call_log::avatar(ui,app,center,id,&title,if checked{34.}else{40.});
    if checked {
        let fg=color(if item.disabled{"groupCallMemberNotJoinedStatus"}else{"groupCallActiveFg"});
        ui.painter().circle_stroke(center,19.,(2.,fg));
        let p=center+vec2(13.,13.);
        ui.painter().circle_filled(p,10.,color("groupCallMembersBg"));
        ui.painter().circle_filled(p,8.,fg);
        ui.painter().add(egui::Shape::line(vec![p-vec2(4.,0.),p+vec2(-1.,3.),p+vec2(4.,-3.)],(1.5,color("groupCallMembersFg"))));
    }
    let width=r.width()-80.-right;
    label(ui,r.left_center()+vec2(63.,-10.),Align2::LEFT_CENTER,&title,semibold(13.),color("groupCallMembersFg"),width);
    let (status,online)=profile::presence_text(&profile::presence_from_raw(user.status()),chrono::Local::now()).unwrap_or_else(||("был(а) давно".into(),false));
    label(ui,r.left_center()+vec2(63.,10.),Align2::LEFT_CENTER,app.display_text(&status),FontId::proportional(13.),color(if online{"groupCallMemberInactiveStatus"}else{"groupCallMemberNotJoinedStatus"}),width);
    if item.disabled{return None;}
    if conference{
        for (video,x) in [(false,68.),(true,28.)]{
            let pos=r.right_center()-vec2(x,0.);
            let chosen=selected==Some(video);
            let hit=ui.interact(Rect::from_center_size(pos,vec2(36.,52.)),key.with(video),if chosen{Sense::hover()}else{Sense::click()});
            if hit.hovered() && !chosen{
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                ui.painter().circle_filled(pos,18.,color(if hit.is_pointer_button_down_on(){"groupCallMembersBgRipple"}else{"groupCallMembersBgOver"}));
            }
            let tint=color(if chosen{"groupCallActiveFg"}else{"groupCallMemberInactiveIcon"});
            if video{icon!(ui,pos,Vec2::splat(32.),"info/info_media_video",tint);}
            else{icon!(ui,pos,Vec2::splat(24.),"menu/phone",tint);}
            if hit.clicked(){return Some(Some(video));}
        }
    }
    hit.clicked().then_some(None)
}
