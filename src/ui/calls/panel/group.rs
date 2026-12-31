use super::*;
use crate::ui::chats::plural_ru;
use crate::telegram::calls::InvitationKind;
use crate::telegram::calls::Participant;

// calls.style · createCallListItem, groupCallMembersTopSkip, groupCallAddMember
const MEMBER_HEIGHT: f32 = 52.;
const MEMBERS_SKIP: f32 = 6.;
const INVITE_HEIGHT: f32 = 17. + 22. + 11.;

fn group_title(ui:&egui::Ui,r:Rect,title:&str,recording:bool) {
    // Group::Panel::computeTitleRect / refreshTitleGeometry. Centre short
    // names on the window, then shift only as far as the caption buttons require.
    let left = r.left()+13.+36.+4.;
    let right = r.right()-4.*CAPTION_WIDTH-4.-if recording {14.} else {0.};
    let fg = color("groupCallMembersFg");
    let font = semibold(14.);
    let (title,width) = elided_text(ui,title,font.clone(),fg,(right-left).max(0.));
    let x = (r.center().x-width/2.).min(right-width).max(left);
    ui.painter().text(pos2(x,r.top()+8.),Align2::LEFT_TOP,title,font,fg);
    if recording {
        ui.painter().circle_filled(pos2(x+width+7.,r.top()+16.),3.,color("groupCallMemberMutedIcon"));
    }
}

impl Panel {
    pub(super) fn group(&mut self,ui:&mut egui::Ui,app:&mut RAyugramApp,r:Rect,view:&View){
        let room=&view.room;
        let scheduled=room.scheduled.is_some();
        let messages=room.messages && !scheduled;
        let p=r.min;
        let x=r.center().x;
        let title=if app.ayu.streamer_mode{"…"}else{&view.title};
        group_title(ui,r,title,room.recording);
        let n=room.total.max(room.members.len() as i32).max(1);
        let subtitle=if scheduled || view.stage.finished() || view.attempt.cancelled(){status(view)}
            else{format!("{n} {}",plural_ru(n,"участник","участника","участников"))};
        label(ui,pos2(x,p.y+35.),Align2::CENTER_CENTER,&subtitle,FontId::proportional(13.),color("groupCallMemberNotJoinedStatus"),r.width()-110.);
        let dots=ui.interact(Rect::from_center_size(p+vec2(31.,26.),Vec2::splat(36.)),ui.scope_id().with("call-menu"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if dots.hovered() || self.menu {ui.painter().circle_filled(dots.rect.center(),15.,color("groupCallMembersBg"));}
        icon!(ui,dots.rect.center(),Vec2::splat(32.),"info/edit/dotsmini",color("groupCallMemberInactiveIcon"));
        if dots.clicked(){self.menu=!self.menu;}
        if !messages {self.chat_open=false;}
        if self.dialog.is_none() && !self.menu && ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape)){
            if self.emoji_open {self.emoji_open=false;}else if self.chat_open{self.chat_open=false;}
        }
        let cy=r.bottom()-79.-if self.chat_open{42.}else{0.};
        let content=Rect::from_min_max(p+vec2(16.,51.),pos2(r.right()-16.,cy-55.));
        let mut members=content;
        if !view.video.frames().is_empty(){
            let mut video=content;
            if r.width()>=780. {
                video.max.x-=324.;
                members.min.x=video.right()+12.;
            }else{
                video.max.y-=88.;
                members.min.y=video.bottom()+8.;
            }
            self.video.show(ui,view,video);
        }
        if let Some(date)=room.scheduled{
            if let Some(time)=chrono::DateTime::from_timestamp(i64::from(date),0){
                let in_zone=time.with_timezone(&chrono::Local);
                let ahead=(time.timestamp()-chrono::Local::now().timestamp()).max(0);
                ui.painter().text(content.center(),Align2::CENTER_CENTER,format!("{:02}:{:02}:{:02}",ahead/3600,ahead/60%60,ahead%60),semibold(32.),color("groupCallMembersFg"));
                ui.painter().text(content.center()+vec2(0.,38.),Align2::CENTER_CENTER,format!("{} в {}",crate::model::full_day(in_zone,chrono::Datelike::year(&chrono::Local::now())),in_zone.format("%H:%M")),FontId::proportional(14.),color("groupCallMemberNotJoinedStatus"));
            }
        }else if self.chat_open{
            self.chat(ui,app,view,members,r);
        }else{
            self.members(ui,app,view,members);
        }
        if view.stage.finished(){return;}
        if self.menu {self.menu(ui,app,view,p+vec2(9.,39.),&dots);}
        let c=pos2(x,cy);
        let leave=|at|button(ui,at,"Выйти",Button::End,Style::GroupEnd).clicked();
        if scheduled {
            if button(ui,c-vec2(108.,0.),"Поделиться",Button::Share,Style::Group).clicked(){self.dialog=Some(Dialog::Link);}
            let action=if room.manager{"Начать"}else if room.subscribed{"Отменить"}else{"Напомнить"};
            if button(ui,c,action,Button::Answer,Style::Mic(true,false,false)).clicked(){
                if room.manager{self.dialog=Some(Dialog::StartNow);}
                else{send(app,view,Control::Subscribe(!room.subscribed));}
            }
            if leave(c+vec2(108.,0.)){self.dialog=Some(Dialog::Exit(false));}
            return;
        }
        let camera=room.can_video || view.camera;
        let four=messages && !camera;
        let mut targets=if four{vec![-114.,-38.,38.,114.]}else if messages{vec![-150.,-76.,0.,76.,150.]}else{vec![-110.,0.,110.]};
        let mut next=||c+vec2(targets.remove(0),0.);
        if camera{
            let style=if view.camera{Style::Active}else{Style::Group};
            if button(ui,next(),"Видео",Button::Camera(view.camera),style).clicked(){
                if room.locked{app.calls.notice=Some(("Вы не можете включить видео, пока администратор отключил Ваш микрофон.".into(),Instant::now()));}
                else{send(app,view,Control::Camera(!view.camera));}
            }
        }
        if messages || !camera{
            if button(ui,next(),"Настройки",Button::Settings,Style::Group).clicked(){self.dialog=Some(Dialog::Settings);}
        }
        let connected=view.stage==Stage::Connected && !view.attempt.cancelled();
        let mic_text=if !connected {tr("lng_group_call_connecting","Соединение...")}
            else if room.locked{if room.raised{"Опустить руку"}else{"Поднять руку"}}
            else if view.muted{tr("lng_group_call_unmute","Вкл. звук")}else{tr("lng_group_call_you_are_live","Выкл. звук")};
        let mic_icon=if room.locked{Button::Hand}else{Button::Mic(view.muted)};
        if button(ui,next(),mic_text,mic_icon,Style::Mic(view.muted,room.locked,connected)).clicked(){
            send(app,view,Control::Muted(!view.muted));
        }
        if messages && button(ui,next(),"Сообщение",Button::Message,if self.chat_open{Style::Active}else{Style::Group}).clicked(){
            self.chat_open=!self.chat_open;
            self.chat_focus=self.chat_open;
            self.emoji_open=false;
        }
        if leave(next()){self.dialog=Some(Dialog::Exit(false));}
        self.hotkey(ui,app,view);
    }

    fn members(&mut self,ui:&mut egui::Ui,app:&mut RAyugramApp,view:&View,area:Rect){
        let invite=view.invitation_kind(app.account.id);
        let items=view.room.members.len();
        let actions=match invite{None=>0,Some(InvitationKind::Conference)=>2,_=>1};
        let top=if items>0{MEMBERS_SKIP}else{0.};
        let bottom=if actions==0{top}else{0.};
        let height=(top+MEMBER_HEIGHT*items as f32+INVITE_HEIGHT*actions as f32+bottom).min(area.height());
        if height<=top+bottom{return;}
        let card=Rect::from_min_size(area.min,vec2(area.width(),height));
        ui.painter().rect_filled(card,6.,color("groupCallMembersBg"));
        let viewport=Rect::from_min_max(card.min+vec2(0.,top),card.max-vec2(0.,bottom));
        let mut list=ui.new_child(egui::UiBuilder::new().max_rect(viewport));
        list.spacing_mut().item_spacing=Vec2::ZERO;
        egui::ScrollArea::vertical().id_salt("group-members").show(&mut list,|ui|{
            for participant in &view.room.members {
                let (row,response)=ui.allocate_exact_size(vec2(card.width(),MEMBER_HEIGHT),Sense::click());
                if !ui.is_rect_visible(row){continue;}
                if response.hovered(){ui.painter().rect_filled(row,0.,color("groupCallMembersBgOver"));}
                member(ui,app,row,participant,response.hovered());
                if response.clicked()||response.secondary_clicked(){
                    self.dialog=Some(Dialog::Member(participant.id,participant.volume));
                }
            }
            if let Some(invite)=invite{
                let conf=invite==InvitationKind::Conference;
                if add_member_button(ui,card.width(),if conf{tr("lng_group_call_invite_conf","Добавить участников")}else{tr("lng_group_call_invite","Пригласить")},false){
                    if invite==InvitationKind::Link{self.dialog=Some(Dialog::Link);}
                    else{self.dialog=Some(Dialog::invite(app,view,conf));}
                }
                if conf && add_member_button(ui,card.width(),tr("lng_group_invite_share","Поделиться ссылкой"),true){self.dialog=Some(Dialog::Link);}
            }
        });
    }

    fn menu(&mut self,ui:&egui::Ui,app:&mut RAyugramApp,view:&View,at:Pos2,dots:&egui::Response){
        let room=&view.room;
        let menu=egui::Area::new(ui.scope_id().with("group-panel-menu")).fixed_pos(at).order(egui::Order::Foreground)
        .show(ui.ctx(),|ui|{
            let frame=egui::Frame::new().corner_radius(6.).fill(color("groupCallMenuBg")).inner_margin(egui::Margin::symmetric(0,6));
            frame.show(ui,|ui|{
                ui.spacing_mut().item_spacing=Vec2::ZERO;
                let editable=room.manager && view.kind!=Kind::Conference;
                let rename=rename_label(view);
                let share=if view.sharing{tr("lng_group_call_screen_share_stop","Завершить показ экрана")}else{tr("lng_group_call_screen_share_start","Транслировать экран")};
                let mut width=209_f32;
                for text in [editable.then_some(rename),Some(end_label(view)),Some(share)].into_iter().flatten(){
                    width=width.max(ui.painter().layout_no_wrap(text.into(),FontId::proportional(13.),color("groupCallMembersFg")).size().x.ceil()+34.);
                }
                if room.aliases.len()>1{
                    let (row,response)=ui.allocate_exact_size(vec2(width,50.),Sense::click());
                    if response.hovered(){ui.painter().rect_filled(row,0.,color("groupCallMenuBgOver"));}
                    let id=room.join_as;
                    let alias=room.aliases.iter().find(|p|p.id().bot_api_dialog_id()==Some(id)).map(|p|name(p,app.ayu.streamer_mode)).unwrap_or_default();
                    let fg=color("groupCallMembersFg");
                    let center=row.left_center()+vec2(29.,0.);
                    if !app.ayu.streamer_mode{
                        app.request_avatar(id);
                        widgets::avatar(ui,Rect::from_center_size(center,Vec2::splat(32.)),app.avatar_for(id),&alias,id);
                    }
                    label(ui,row.min+vec2(54.,15.),Align2::LEFT_CENTER,"Показывать меня как...",FontId::proportional(12.),fg,width-60.);
                    label(ui,row.min+vec2(54.,35.),Align2::LEFT_CENTER,&alias,FontId::proportional(13.),color("groupCallMemberNotJoinedStatus"),width-60.);
                    if response.clicked(){self.dialog=Some(Dialog::As(id));self.menu=false;}
                    let (line,_)=ui.allocate_exact_size(vec2(width,6.),Sense::hover());
                    ui.painter().rect_filled(line,0.,color("groupCallBg"));
                }
                let mut item=|caption:&str,red:bool|{
                    let (row,response)=ui.allocate_exact_size(vec2(width,33.),Sense::click());
                    if response.hovered(){ui.painter().rect_filled(row,0.,color("groupCallMenuBgOver"));}
                    ui.painter().text(row.left_center()+vec2(17.,0.),Align2::LEFT_CENTER,caption,FontId::proportional(13.),
                        color(if red{"groupCallMemberMutedIcon"}else{"groupCallMembersFg"}));
                    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
                };
                if editable && item(rename,false){self.dialog=Some(Dialog::Rename(room.title.clone()));}
                if editable && room.scheduled.is_none() && item(if room.recording{tr("lng_group_call_recording_stop","Остановить запись")}else{tr("lng_group_call_recording_start","Начать запись")},false){
                    self.dialog=Some(if room.recording{Dialog::StopRecord}else{Dialog::RecordSetup{video:false,portrait:false}});
                }
                if (view.sharing||room.can_video && !room.locked) && room.scheduled.is_none() && item(share,false){
                    self.share(app,view);self.menu=false;
                }
                if item(tr("lng_group_call_settings","Настройки"),false){self.dialog=Some(Dialog::Settings);}
                if item(end_label(view),true){self.dialog=Some(Dialog::Exit(room.manager));}
                if self.dialog.is_some(){self.menu=false;}
            });
        });
        if !dots.clicked() && (menu.response.clicked_elsewhere() || ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape))){self.menu=false;}
    }

    fn chat(&mut self,ui:&mut egui::Ui,app:&mut RAyugramApp,view:&View,area:Rect,window:Rect){
        let mut child=ui.new_child(egui::UiBuilder::new().max_rect(area));
        egui::ScrollArea::vertical().id_salt("call-messages").stick_to_bottom(true).show(&mut child,|ui|{
            for line in &view.room.chat{
                let author=view.room.members.iter().find(|v|v.id==line.from).map(|v|v.name.as_str()).unwrap_or("");
                let from=if app.ayu.streamer_mode{"…"}else{author};
                let text=ui.painter().layout(line.text.clone(),FontId::proportional(13.),color("groupCallMembersFg"),area.width()-28.);
                let (row,_)=ui.allocate_exact_size(vec2(area.width(),text.size().y+32.),Sense::hover());
                ui.painter().rect_filled(row,6.,color("groupCallMembersBg"));
                label(ui,row.min+vec2(12.,12.),Align2::LEFT_CENTER,from,semibold(13.),color("groupCallMemberInactiveStatus"),row.width()-72.);
                if let Some(dt)=chrono::DateTime::from_timestamp(i64::from(line.date),0){
                    ui.painter().text(row.right_top()+vec2(-10.,12.),Align2::RIGHT_CENTER,dt.with_timezone(&chrono::Local).format("%H:%M").to_string(),FontId::proportional(11.),color("groupCallMemberNotJoinedStatus"));
                }
                ui.painter().galley(row.min+vec2(12.,23.),text,color("groupCallMembersFg"));
            }
        });
        let r=Rect::from_min_size(pos2(area.left(),window.bottom()-65.),vec2(area.width(),42.));
        ui.painter().rect_filled(r,21.,color("groupCallMembersBg"));
        let input=Rect::from_min_max(r.min+vec2(14.,3.),r.max-vec2(85.,12.));
        let field=ui.put(input,egui::TextEdit::singleline(&mut self.chat_input).frame(egui::Frame::NONE).interactive(!self.chat_sending)
            .hint_text("Сообщение...").font(FontId::proportional(14.)).text_color(color("groupCallMembersFg")).align(Align2::LEFT_CENTER));
        if self.chat_focus{field.request_focus();self.chat_focus=false;}
        let icons=|x:f32,tex:&egui::TextureHandle,send:bool|{
            let rect=Rect::from_center_size(r.right_center()-vec2(x,0.),Vec2::splat(38.));
            let res=ui.interact(rect,ui.scope_id().with(("call-input",send)),Sense::click());
            if send {ui.painter().circle_filled(rect.center(),17.,color("activeButtonBg"));}
            paint_icon(ui.painter(),tex,Rect::from_center_size(rect.center(),Vec2::splat(if send{24.}else{44.})),color(if res.hovered()||send{"groupCallMembersFg"}else{"groupCallMemberNotJoinedStatus"}));
            res.on_hover_cursor(egui::CursorIcon::PointingHand)
        };
        let smile=icons(59.,&app.assets.smile,false);
        if smile.clicked(){self.emoji_open=!self.emoji_open;}
        let submit=icons(21.,&app.assets.send,true);
        if (submit.clicked() || field.lost_focus()&&ui.input(|i|i.key_pressed(egui::Key::Enter))) && !self.chat_sending && !self.chat_input.trim().is_empty(){
            send(app,view,Control::Message(self.chat_input.clone()));self.chat_sending=true;
        }
        if self.emoji_open {
            let picked=egui::Area::new(ui.scope_id().with("call-emoji")).order(egui::Order::Foreground)
                .pivot(Align2::RIGHT_BOTTOM).fixed_pos(r.right_top()-vec2(0.,6.)).show(ui.ctx(),|ui|{
                egui::Frame::new().fill(color("groupCallMenuBg")).corner_radius(6.).show(ui,|ui|{
                    if let Some(text)=crate::ui::emoji_panel::pick_text_emoji(ui,&mut app.emoji_panel,view.peer_id){
                        let mut state=egui::TextEdit::load_state(ui.ctx(),field.id).unwrap_or_default();
                        let mut selected=state.cursor.char_range().map(|r|r.as_sorted_char_range());
                        let byte=|n:usize|self.chat_input.char_indices().nth(n).map_or(self.chat_input.len(),|(p,_)|p);
                        let (from,to)=selected.take().map_or((self.chat_input.len(),self.chat_input.len()),|r|(byte(r.start.0),byte(r.end.0)));
                        self.chat_input.replace_range(from..to,text);
                        let end=self.chat_input[..from+text.len()].chars().count();
                        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(end))));
                        state.store(ui.ctx(),field.id);
                        self.chat_focus=true;self.emoji_open=false;
                    }
                });
            });
            if !smile.clicked()&&picked.response.clicked_elsewhere(){self.emoji_open=false;}
        }
    }

    pub(in crate::ui::calls) fn message_result(&mut self,ok:bool){
        if self.chat_sending && ok{self.chat_input.clear();self.chat_focus=true;}
        self.chat_sending=false;
    }
}

fn add_member_button(ui:&mut egui::Ui,width:f32,text:&str,share:bool)->bool{
    let (row,response)=ui.allocate_exact_size(vec2(width,INVITE_HEIGHT),Sense::click());
    if response.hovered(){ui.painter().rect_filled(row,0.,color("groupCallMembersBgOver"));}
    let tint=color("groupCallMemberInactiveIcon");
    let p=row.left_center()+vec2(32.,3.);
    if share{icon!(ui,p,Vec2::splat(32.),"info/edit/group_manage_links",tint);}
    else{icon!(ui,p,Vec2::splat(32.),"info/info_add_member",tint);}
    ui.painter().text(row.left_center()+vec2(63.,3.),Align2::LEFT_CENTER,text,semibold(13.),color("groupCallMemberNotJoinedStatus"));
    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

pub(super) fn rename_label(view:&View)->&'static str{
    if view.broadcast(){tr("lng_group_call_edit_title_channel","Изменить название трансляции")}
    else{tr("lng_group_call_edit_title","Изменить название чата")}
}

pub(super) fn end_label(view:&View)->&'static str{
    if !view.room.manager{return tr("lng_group_call_leave","Выйти");}
    match (view.room.scheduled.is_some(),view.broadcast()){
        (true,true)=>tr("lng_group_call_cancel_channel","Отменить трансляцию"),
        (true,false)=>tr("lng_group_call_cancel","Отменить видеочат"),
        (false,true)=>tr("lng_group_call_end_channel","Завершить трансляцию"),
        (false,false)=>tr("lng_group_call_end","Завершить видеочат"),
    }
}

fn member(ui:&mut egui::Ui,app:&RAyugramApp,row:Rect,item:&Participant,over:bool){
    let c=row.left_center()+vec2(32.,0.);
    let title=if app.ayu.streamer_mode{"…"}else{&item.name};
    if !app.ayu.streamer_mode {
        app.request_avatar(item.id);
        widgets::avatar(ui,Rect::from_center_size(c,Vec2::splat(40.)),app.avatar_for(item.id),title,item.id);
    }
    let name=row.min+vec2(63.,7.);
    let width=(row.width()-63.-56.).max(0.);
    let flags=item.peer.as_ref().map(crate::telegram::peer_flags);
    crate::ui::peer_list_badges::Badges::for_peer(app,item.id,None,flags).paint(
        ui,app,title,Rect::from_min_size(name,vec2(width,18.)),color("groupCallMembersFg"),over,
    );
    let state=if item.muted_by_me{"Звук отключён для Вас"}else if item.raised{"Хочет говорить"}
        else if !item.about.is_empty() && !app.ayu.streamer_mode{&item.about}else if item.me{"Это Вы"}else{"слушает"};
    label(ui,name+vec2(0.,19.),Align2::LEFT_TOP,state,FontId::proportional(13.),color("groupCallMemberNotJoinedStatus"),width);
    let at=row.right_center()-vec2(28.,0.);
    let tint=color(if item.locked||item.muted_by_me{"groupCallMemberMutedIcon"}else{"groupCallMemberInactiveIcon"});
    if item.raised{icon!(ui,at,Vec2::splat(24.),"calls/group_calls_raised_hand",tint);}
    else if item.muted || item.muted_by_me{icon!(ui,at,Vec2::splat(30.),"calls/call_record_muted",tint);}
    else{icon!(ui,at,Vec2::splat(24.),"calls/group_calls_unmuted",tint);}
}
