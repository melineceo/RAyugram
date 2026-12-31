use super::*;
use super::group::{end_label, rename_label};
mod recording;
mod invite;
use crate::{
    media::voice::{self, AudioDevice},
    ui::{controls,settings_media::MeterState},
};

pub(super) enum Dialog{
    Settings,
    Device(bool,Vec<AudioDevice>),
    Exit(bool),
    StartNow,
    Screens,
    As(i64),
    Rename(String),
    RecordSetup{video:bool,portrait:bool},
    RecordTitle(String,Option<bool>),
    StopRecord,
    Invite(Box<invite::Picker>),
    ConfirmInvite(Box<invite::Picker>),
    Link,
    Member(i64,i32),
}

#[derive(Default)]
pub(super) struct Changes{muted:Option<bool>,messages:Option<bool>}

impl Changes{
    pub fn apply(&mut self,app:&RAyugramApp,v:&View){
        if let Some(value)=self.muted.take() && value!=v.room.join_muted && v.room.manager && v.room.can_change_join_muted{
            send(app,v,Control::JoinMuted(value));
        }
        if let Some(value)=self.messages.take() && value!=v.room.messages && v.room.can_change_messages{
            send(app,v,Control::Messages(value));
        }
    }
}

fn body(ui:&mut egui::Ui,width:f32,height:f32,title:&str)->Rect{
    let (rect,_)=ui.allocate_exact_size(vec2(width,height.min(ui.ctx().content_rect().height()-66.)),Sense::hover());
    label(ui,rect.min+vec2(24.,24.),Align2::LEFT_CENTER,title,semibold(16.),color("groupCallMembersFg"),rect.width()-48.);
    rect
}

fn scroll(ui:&mut egui::Ui,rect:Rect,contents:impl FnOnce(&mut egui::Ui)){
    let mut inner=ui.new_child(egui::UiBuilder::new().max_rect(rect));
    inner.spacing_mut().item_spacing=Vec2::ZERO;
    egui::ScrollArea::vertical().id_salt("group-settings").auto_shrink([false,false]).show(&mut inner,contents);
}

fn row(ui:&mut egui::Ui,title:&str,value:&str,fg:Color32,check:Option<&mut bool>)->bool{
    let (rect,res)=ui.allocate_exact_size(vec2(ui.available_width(),38.),Sense::click());
    if !ui.is_rect_visible(rect){return false;}
    if res.hovered(){ui.painter().rect_filled(rect,0.,color("groupCallMembersBgOver"));}
    let res=res.on_hover_cursor(egui::CursorIcon::PointingHand);
    let font=FontId::proportional(13.);
    let title_width=ui.painter().layout_no_wrap(title.to_owned(),font.clone(),fg).size().x;
    let width=rect.width()-48.;
    label(ui,rect.left_center()+vec2(24.,0.),Align2::LEFT_CENTER,title,font.clone(),fg,width-if check.is_some(){40.}else{0.});
    if let Some(toggle)=check{
        if res.clicked(){*toggle=!*toggle;}
        controls::paint_toggle(ui,res.id,Rect::from_center_size(rect.right_center()-vec2(40.,0.),vec2(32.,18.)),*toggle,
            color("groupCallActiveFg"),color("groupCallMemberNotJoinedStatus"));
    }else if !value.is_empty(){
        label(ui,rect.right_center()-vec2(24.,0.),Align2::RIGHT_CENTER,value,font,color("groupCallActiveFg"),width-title_width-15.);
    }
    res.clicked()
}

fn divider(ui:&mut egui::Ui){
    let (line,_)=ui.allocate_exact_size(vec2(ui.available_width(),8.),Sense::hover());
    ui.painter().rect_filled(line,0.,color("groupCallBg"));
}

fn option(ui:&mut egui::Ui,name:&str,chosen:bool)->bool{
    let (r,resp)=ui.allocate_exact_size(vec2(ui.available_width(),42.),Sense::click());
    if !ui.is_rect_visible(r){return false;}
    if resp.hovered(){ui.painter().rect_filled(r,0.,color("groupCallMembersBgOver"));}
    let at=r.left_center()+vec2(35.,0.);
    let tint=color(if chosen{"groupCallActiveFg"}else{"groupCallMemberInactiveIcon"});
    ui.painter().circle_stroke(at,10.,(2.,tint));
    if chosen{ui.painter().circle_filled(at,6.,tint);}
    label(ui,r.left_center()+vec2(58.,0.),Align2::LEFT_CENTER,name,FontId::proportional(14.),color("groupCallMembersFg"),r.width()-76.);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn message(ui:&egui::Ui,text:&str)->std::sync::Arc<egui::Galley>{
    let mut job=egui::text::LayoutJob::simple(text.to_owned(),FontId::proportional(14.),color("groupCallMembersFg"),272.);
    job.sections[0].format.line_height=Some(22.);
    ui.painter().layout_job(job)
}

fn check(ui:&mut egui::Ui,row:Rect,value:&mut bool,caption:&str){
    let hit=ui.interact(row,ui.scope_id().with(("call-check",caption)),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.clicked(){*value=!*value;}
    controls::group_call_check(ui,hit.id,Rect::from_center_size(row.left_center()+vec2(11.,0.),Vec2::splat(22.)),*value,hit.hovered());
    label(ui,row.left_center()+vec2(34.,0.),Align2::LEFT_CENTER,caption,FontId::proportional(14.),color("groupCallMembersFg"),row.width()-34.);
}

// st::groupCallLayerBox uses its own button colors even with a light main window.
fn box_button(ui:&mut egui::Ui,r:Rect,right:f32,text:&str,enabled:bool)->(bool,f32) {
    let fg=color(if enabled{"groupCallActiveFg"}else{"groupCallMemberNotJoinedStatus"});
    let galley=ui.painter().layout_no_wrap(text.to_owned(),semibold(14.),fg);
    let width=galley.size().x.ceil()+30.;
    let rect=Rect::from_min_size(pos2(right-width,r.bottom()-42.),vec2(width,34.));
    let mut hit=ui.interact(rect,ui.scope_id().with(("call-box-button",text)),if enabled{Sense::click()}else{Sense::hover()});
    hit.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,enabled,text));
    if enabled{
        hit=hit.on_hover_cursor(egui::CursorIcon::PointingHand);
        if hit.is_pointer_button_down_on() || hit.hovered() || hit.has_focus(){
            ui.painter().rect_filled(rect,4.,color(if hit.is_pointer_button_down_on(){"groupCallMembersBgRipple"}else{"groupCallMembersBgOver"}));
        }
    }
    ui.painter().galley(rect.center()-galley.size()*0.5,galley,fg);
    (enabled && hit.clicked(),rect.left())
}
fn footer(ui:&mut egui::Ui,r:Rect,caption:&str,enabled:bool)->(bool,bool){
    let (submit,x)=box_button(ui,r,r.right()-8.,caption,enabled);
    let (cancel,_)=box_button(ui,r,x-8.,tr("lng_cancel","Отмена"),true);
    (submit,cancel)
}

fn done(ui:&mut egui::Ui,r:Rect,text:&str)->bool{
    box_button(ui,r,r.right()-8.,text,true).0
}

fn saved(app:&mut RAyugramApp,devices:bool){
    if devices{app.send(Command::Call(Action::Devices(app.settings.audio.clone())));}
    app.settings_save_after=Some(Instant::now()+Duration::from_millis(400));
}

fn leave_text(v:&View)->(&'static str,&'static str,&'static str) {
    match (v.room.scheduled.is_some(),v.broadcast(),v.kind==Kind::Conference){
        (true,true,_)=>("",tr("lng_group_call_close_sure_channel","Трансляция запланирована. Вы можете отменить её или просто закрыть это окно."),tr("lng_group_call_also_cancel_channel","Отменить трансляцию")),
        (true,false,_)=>("",tr("lng_group_call_close_sure","Видеочат запланирован. Вы можете отменить его или просто закрыть это окно."),tr("lng_group_call_also_cancel","Отменить видеочат")),
        (_,true,_)=> (tr("lng_group_call_leave_title_channel","Выход из трансляции"),tr("lng_group_call_leave_sure_channel","Вы точно хотите выйти из этой трансляции?"),tr("lng_group_call_also_end_channel","Завершить трансляцию")),
        (_,_,true)=> (tr("lng_group_call_leave_title_call","Выход из звонка"),tr("lng_group_call_leave_sure_call","Вы точно хотите выйти из этого звонка?"),tr("lng_group_call_also_end","Завершить видеочат")),
        _=> (tr("lng_group_call_leave_title","Выход из видеочата"),tr("lng_group_call_leave_sure","Вы точно хотите выйти из этого видеочата?"),tr("lng_group_call_also_end","Завершить видеочат")),
    }
}

fn content(r:Rect)->Rect{Rect::from_min_max(r.min+vec2(0.,50.),r.max-vec2(0.,54.))}

impl Panel{
    fn settings(&mut self,ui:&mut egui::Ui,app:&mut RAyugramApp,v:&View,close:&mut bool,next:&mut Option<Dialog>){
        let room=&v.room;
        let fg=color("groupCallMembersFg");
        let join=room.manager && room.can_change_join_muted && v.kind!=Kind::Conference;
        let messages=room.can_change_messages && (room.manager || v.kind==Kind::Conference);
        let advanced=join || messages;
        let ptt=!v.direct() && app.settings.audio.push_to_talk.enabled;
        let h=94.+(if advanced{8.}else{0.})+38.*(u8::from(join)+u8::from(messages)) as f32
            +76.+32.+8.+if v.direct(){0.}else{76.+8.+38.+if room.manager{38.}else{0.}+if ptt{96.}else{0.}};
        let rect=body(ui,320.,h,tr("lng_group_call_settings_title","Настройки"));
        let devices=app.settings.audio.call_devices();
        if self.meter.is_none(){
            let mut meter=MeterState::default();
            meter.start(devices.input.as_ref());
            self.meter=Some(meter);
        }
        let level=self.meter.as_mut().map_or(0.,|m|m.level(ui.ctx()));
        let mut area=content(rect);
        area.min.y+=4.;
        area.max.y+=16.;
        scroll(ui,area,|ui|{
            if join{
                let mut val=self.changes.muted.unwrap_or(room.join_muted);
                if row(ui,"Новые участники не говорят","",fg,Some(&mut val)){self.changes.muted=Some(val);}
            }
            if messages{
                let mut val=self.changes.messages.unwrap_or(room.messages);
                if row(ui,"Отправка сообщений","",fg,Some(&mut val)){self.changes.messages=Some(val);}
            }
            if advanced{divider(ui);}
            for (input,label,chosen) in [(false,"Динамик",devices.output.as_ref()),(true,"Микрофон",devices.input.as_ref())]{
                if row(ui,label,chosen.map_or("По умолчанию",|d|d.name.as_str()),fg,None){
                    match voice::devices(input){
                        Ok(items)=>*next=Some(Dialog::Device(input,items)),
                        Err(e)=>app.calls.notice=Some((format!("Не удалось получить список устройств. {e}"),Instant::now())),
                    }
                }
            }
            let (bar,_)=ui.allocate_exact_size(vec2(ui.available_width(),32.),Sense::hover());
            for i in 0..35{
                let pos=bar.min+vec2(22.+i as f32*8.,8.);
                let role=if (i+1) as f32<=35.*level {"groupCallActiveFg"}else{"groupCallMemberInactiveIcon"};
                ui.painter().rect_filled(Rect::from_min_size(pos,vec2(3.,18.)),1.,color(role));
            }
            divider(ui);
            if v.direct(){return;}
            if row(ui,"Шумоподавление","",fg,Some(&mut app.settings.audio.noise_suppression)){saved(app,true);}
            if row(ui,"Горячие клавиши","",fg,Some(&mut app.settings.audio.push_to_talk.enabled)){
                self.recording_key=false;
                saved(app,false);
            }
            if ptt{
                let pref=&app.settings.audio.push_to_talk;
                let name=pref.combination.as_ref().map_or("",|(_,_,s)|s.as_str());
                if row(ui,if self.recording_key{"Нажмите сочетание клавиш"}else{"Назначить клавиши"},name,fg,None){self.recording_key=!self.recording_key;}
                if self.recording_key && let Some(combo)=shortcuts::record(ui){
                    app.settings.audio.push_to_talk.combination=Some(combo);
                    self.recording_key=false;
                    saved(app,false);
                }
                let (box_rect,_)=ui.allocate_exact_size(vec2(ui.available_width(),58.),Sense::hover());
                let time=app.settings.audio.push_to_talk.delay_ms.min(2000);
                let duration=if time<1000{format!("{time} мс")}else{format!("{:.2} с",time as f32/1000.)};
                label(ui,box_rect.min+vec2(24.,13.),Align2::LEFT_CENTER,&format!("Задержка отключения — {duration}"),FontId::proportional(13.),fg,272.);
                let mut child=ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(box_rect.min+vec2(24.,28.),box_rect.max-vec2(24.,4.))));
                let mut slot=time/10;
                if controls::settings_slider(&mut child,ui.scope_id().with("ptt"),&mut slot,0..=200,true).changed(){
                    app.settings.audio.push_to_talk.delay_ms=slot*10;
                    saved(app,false);
                }
            }
            divider(ui);
            if row(ui,"Ссылка-приглашение","",color("groupCallActiveFg"),None){*next=Some(Dialog::Link);}
            if room.manager && row(ui,end_label(v),"",color("groupCallMemberMutedIcon"),None){*next=Some(Dialog::Exit(true));}
        });
        *close=done(ui,rect,"Готово");
    }

    pub(super) fn dialogs(&mut self,root:&egui::Ui,app:&mut RAyugramApp,v:&View){
        let Some(mut dialog)=self.dialog.take() else{self.meter=None;self.recording_key=false;return;};
        if v.stage.finished(){self.meter=None;return;}
        let settings=matches!(dialog,Dialog::Settings|Dialog::Device(..));
        let mut close=false;
        let mut next=None;
        let room=&v.room;
        let id=root.scope_id().with(("call-box",std::mem::discriminant(&dialog)));
        let modal=egui::Modal::new(id)
            .frame(egui::Frame::new().fill(color("groupCallMembersBg")).corner_radius(6.))
            .backdrop_color(Color32::from_black_alpha(128))
            .show(root.ctx(),|ui|{
                let fg=color("groupCallMembersFg");
                match &mut dialog{
                    Dialog::Settings=>{self.settings(ui,app,v,&mut close,&mut next);}
                    Dialog::Device(input,items)=>{
                        let r=body(ui,320.,110.+42.*(items.len()+1) as f32,if *input{"Устройство записи"}else{"Устройство воспроизведения"});
                        let devices=app.settings.audio.call_devices();
                        let current=if *input{devices.input}else{devices.output};
                        scroll(ui,content(r),|ui|{
                            for device in std::iter::once(None).chain(items.iter().map(Some)){
                                if option(ui,device.map_or("По умолчанию",|d|d.name.as_str()),current.as_ref()==device){
                                    app.settings.audio.set_call_device(*input,device.cloned(),false);
                                    saved(app,true);
                                    if *input{self.meter=None;}
                                    next=Some(Dialog::Settings);
                                }
                            }
                        });
                        close=done(ui,r,"ОК");
                    }
                    Dialog::Exit(end)=>{
                        let scheduled=room.scheduled.is_some();
                        let (title,question,checkbox)=leave_text(v);
                        let content=message(ui,question);
                        let y=if scheduled{22.}else{48.};
                        let check_y=y+content.size().y+24.;
                        let r=body(ui,320.,check_y+if room.manager{72.}else{50.},title);
                        ui.painter().galley(r.min+vec2(24.,y),content,fg);
                        if room.manager{
                            check(ui,Rect::from_min_size(r.min+vec2(24.,check_y),vec2(272.,22.)),end,checkbox);
                        }
                        let caption=if scheduled{tr("lng_group_call_close","Закрыть")}else{tr("lng_group_call_leave","Выйти")};
                        let (yes,cancel)=footer(ui,r,caption,true);
                        if yes{send(app,v,Control::Leave{end_for_all:room.manager && *end});}
                        close=yes||cancel;
                    }
                    Dialog::Screens=>{
                        let r=body(ui,320.,144.+38.*v.screens.len().min(8) as f32,"Транслировать экран");
                        if v.screens.is_empty(){
                            label(ui,r.min+vec2(24.,67.),Align2::LEFT_CENTER,"Нет доступных экранов",FontId::proportional(13.),fg,272.);
                        }else{
                            scroll(ui,content(r),|ui|{
                                for (index,(name,meta)) in v.screens.iter().enumerate(){
                                    let screen=if name.is_empty(){format!("Экран {}",index+1)}else{name.clone()};
                                    if row(ui,&screen,"",fg,None){send(app,v,Control::Share(Some(meta.clone())));close=true;}
                                }
                            });
                        }
                        close|=done(ui,r,"Отмена");
                    }
                    Dialog::StartNow=>{
                        let r=body(ui,320.,158.,if v.broadcast(){"Начать трансляцию"}else{"Начать видеочат"});
                        join::wrap(ui,r.min+vec2(24.,54.),if v.broadcast(){"Начать запланированную трансляцию сейчас?"}else{"Начать запланированный видеочат сейчас?"},14.,272.,21.);
                        let (yes,cancel)=footer(ui,r,"Начать",true);
                        if yes{send(app,v,Control::StartScheduled);}
                        close=yes||cancel;
                    }
                    Dialog::As(selected)=>{
                        let r=body(ui,330.,110.+room.aliases.len() as f32*56.,"Показывать меня как...");
                        scroll(ui,content(r),|ui|{
                            for peer in &room.aliases{
                                let Some(id)=peer.id().bot_api_dialog_id()else{continue;};
                                let (row,_)=ui.allocate_exact_size(vec2(330.,56.),Sense::hover());
                                if join::alias(ui,app,row,peer,id==*selected){*selected=id;}
                            }
                        });
                        let (yes,cancel)=footer(ui,r,tr("lng_continue","Продолжить"),true);
                        if yes && room.join_as!=*selected{send(app,v,Control::JoinAs(*selected));}
                        close=yes||cancel;
                    }
                    Dialog::Rename(title)=>{
                        let hint=v.peer.as_ref().map(|peer|name(peer,app.ayu.streamer_mode)).unwrap_or_default();
                        let (yes,cancel)=recording::input(ui,title,rename_label(v),&hint,true);
                        if yes && title.trim()!=room.title && room.manager{send(app,v,Control::Rename(title.trim().to_owned()));}
                        close=yes||cancel||!room.manager;
                    }
                    Dialog::RecordSetup{video,portrait}=>{
                        let (yes,cancel)=recording::setup(ui,video,portrait);
                        close=cancel||room.recording||!room.manager||room.scheduled.is_some();
                        if yes && !close{next=Some(Dialog::RecordTitle(room.title.clone(),video.then_some(*portrait)));}
                    }
                    Dialog::RecordTitle(title,portrait)=>{
                        let (yes,cancel)=recording::input(ui,title,tr("lng_group_call_recording_start_title","Укажите название"),tr("lng_group_call_recording_start_field","Название файла"),false);
                        close=cancel||room.recording||!room.manager||room.scheduled.is_some();
                        if yes && !close{
                            let text=title.trim();
                            send(app,v,Control::Record{start:true,title:(!text.is_empty()).then(||text.to_owned()),portrait:*portrait});
                            close=true;
                        }
                    }
                    Dialog::StopRecord=>{
                        let (yes,cancel)=recording::stop(ui);
                        close=cancel||!room.recording||!room.manager;
                        if yes && !close{send(app,v,Control::Record{start:false,title:None,portrait:None});close=true;}
                    }
                    Dialog::Invite(picker)=>{
                        match picker.show(ui,app,v){
                            invite::Result::Cancel=>close=true,
                            invite::Result::Link=>next=Some(Dialog::Link),
                            invite::Result::Confirm=>next=Some(Dialog::ConfirmInvite(std::mem::take(picker))),
                            invite::Result::Stay=>(),
                        }
                    }
                    Dialog::ConfirmInvite(picker)=>{
                        let (yes,cancel)=picker.confirm(ui,app,v);
                        if yes{close=true;}
                        else if cancel {next=Some(Dialog::Invite(std::mem::take(picker)));}
                    }
                    Dialog::Link=>{
                        let choose=room.manager && room.join_muted;
                        let r=body(ui,320.,if choose{190.}else{152.},"Ссылка-приглашение");
                        scroll(ui,content(r),|ui|{
                            if choose && row(ui,"Скопировать ссылку для спикеров","",color("groupCallActiveFg"),None){
                                send(app,v,Control::InviteLink{speaker:true});close=true;
                            }
                            if row(ui,if choose{"Ссылка для слушателей"}else{"Скопировать ссылку"},"",color("groupCallActiveFg"),None){
                                if let Some(link)=room.link.as_ref().filter(|s|!s.is_empty()){
                                    ui.ctx().copy_text(link.clone());
                                    app.calls.notice=Some(("Ссылка скопирована".into(),Instant::now()));
                                }else{send(app,v,Control::InviteLink{speaker:false});}
                                close=true;
                            }
                        });
                        close|=done(ui,r,"Закрыть");
                    }
                    Dialog::Member(id,volume)=>{
                        let Some(member)=room.members.iter().find(|p|p.id==*id) else{close=true;return;};
                        let r=body(ui,250.,if member.me{244.}else{320.},"");
                        let title=if app.ayu.streamer_mode{"…"}else{&member.name};
                        if !app.ayu.streamer_mode{
                            widgets::avatar(ui,Rect::from_center_size(r.center_top()+vec2(0.,50.),Vec2::splat(70.)),app.avatar_for(*id),title,*id);
                        }
                        label(ui,r.center_top()+vec2(0.,104.),Align2::CENTER_CENTER,title,semibold(15.),fg,216.);
                        if !app.ayu.streamer_mode{
                            label(ui,r.center_top()+vec2(0.,132.),Align2::CENTER_CENTER,&member.about,FontId::proportional(13.),color("groupCallMemberNotJoinedStatus"),218.);
                        }
                        let mut inner=ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(r.min+vec2(0.,152.),r.max-vec2(0.,48.))));
                        let slider=Rect::from_min_size(r.min+vec2(20.,155.),vec2(210.,22.));
                        let mut seek=inner.new_child(egui::UiBuilder::new().max_rect(slider));
                        let mut level=(*volume).clamp(1,20000) as u16;
                        let control=controls::settings_slider(&mut seek,ui.scope_id().with("volume"),&mut level,1..=20000,!member.me);
                        *volume=i32::from(level);
                        if !member.me && (control.drag_stopped()||control.changed()&&!control.dragged()){
                            send(app,v,Control::EditMember{id:*id,muted:None,volume:Some(*volume)});
                        }
                        if !member.me{
                            inner.add_space(30.);
                            let muted=if room.manager{member.locked}else{member.muted_by_me};
                            if row(&mut inner,if muted{"Включить звук"}else{"Отключить звук"},"",fg,None){
                                send(app,v,Control::EditMember{id:*id,muted:Some(!muted),volume:None});close=true;
                            }
                        }
                        close|=done(ui,r,"Закрыть");
                    }
                }
            });
        if close||modal.should_close(){
            if matches!(dialog,Dialog::Device(..)){next=Some(Dialog::Settings);}
            else if !close && let Dialog::ConfirmInvite(picker)=&mut dialog {next=Some(Dialog::Invite(std::mem::take(picker)));}
        }else if next.is_none(){next=Some(dialog);}
        if settings && !matches!(next,Some(Dialog::Settings|Dialog::Device(..))){
            self.changes.apply(app,v);self.recording_key=false;self.meter=None;
        }
        self.dialog=next;
    }
}
