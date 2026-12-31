//! Calls::Panel and Calls::Group::Panel share a frameless native title bar.
//! The window is a child viewport, never an overlay in the conversation.
use super::*;
use crate::ui::{appearance::elided_text,assets::{load_adaptive_mask,load_mask_for_dpr},channel_tools::resource,
    emoji_panel::emoji, paint_icon,theme::{color,semibold},widgets};
use egui::{Align2,Color32,FontId,Pos2,Rect,Sense,Vec2,ViewportCommand as Window,pos2,vec2};

const CAPTION_WIDTH: f32 = 36.;

macro_rules! icon {
    ($ui:expr,$at:expr,$size:expr,$file:literal,$fg:expr) => {{
        let mask=load_adaptive_mask($ui.ctx(),$file,resource!($file));
        paint_icon($ui.painter(),&mask,Rect::from_center_size($at,$size),$fg);
    }};
}

mod group;
mod blobs;
mod devices;
#[cfg(test)]
mod tests;
mod dialogs;
use crate::telegram::settings_security::labels::tr;
mod shortcuts;
use dialogs::Dialog;

#[derive(Default)]
pub(super) struct Panel {
    initial:Option<Rect>,
    top:bool,
    video:video::Video,
    dialog:Option<Dialog>,
    menu:bool,
    chat_open:bool,
    chat_input:String,
    chat_focus:bool,
    meter:Option<crate::ui::settings_media::MeterState>,
    recording_key:bool,
    changes:dialogs::Changes,
    release_key:Option<Instant>,
    key_held:bool,
    emoji_open:bool,
    chat_sending:bool,
}

#[derive(Clone,Copy)]
enum Button {Camera(bool),Cancel,Answer,StartVideo,End,Mic(bool),Present,Settings,Share,Message,Hand}
#[derive(Clone,Copy)]
enum Style {Answer,End,Plain,Active,Group,GroupEnd,Mic(bool,bool,bool)}

fn button(ui:&egui::Ui,at:Pos2,label:&str,button:Button,style:Style)->egui::Response{
    let rect=Rect::from_center_size(at+vec2(0.,5.5),vec2(68.,79.));
    let enabled = !matches!(style,Style::Mic(_,_,false)) || matches!(button,Button::Answer);
    let response=ui.interact(rect,ui.scope_id().with(("call-button",label)),
        if enabled{Sense::click()}else{Sense::hover()});
    let response=if enabled{response.on_hover_cursor(egui::CursorIcon::PointingHand)}else{response};
    response.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,enabled,label));
    let pressed=response.is_pointer_button_down_on();
    let active=matches!(style,Style::Active);
    let fg=color(if active {"callIconFgActive"}else{"callIconFg"});
    let bg=match style{
        Style::Answer=>color(if pressed{"callAnswerRipple"}else{"callAnswerBg"}),
        Style::End=>color(if pressed{"callHangupRipple"}else{"callHangupBg"}),
        Style::Plain=>color("callIconBg"),
        Style::Active=>color("callIconBgActive"),
        Style::Group=>color("groupCallMuted1").gamma_multiply(0.27),
        Style::GroupEnd=>color(if pressed{"groupCallLeaveBgRipple"}else{"groupCallLeaveBg"}),
        Style::Mic(_,_,_)=>color("callIconBg"),
    };
    let radius=if matches!(style,Style::Mic(..)){24.}else{22.};
    if let Style::Mic(muted,locked,connected)=style && (connected || matches!(button,Button::Answer)){
        let locked = locked || matches!(button,Button::Answer);
        if connected {blobs::paint(ui,at,color(if locked{"groupCallForceMuted2"}else if muted{"groupCallMuted1"}else{"groupCallLive1"}));}
        blobs::disc(ui,at,radius,muted,locked);
    }else{
        ui.painter().circle_filled(at,radius,bg);
    }
    if enabled && response.hovered(){ui.painter().circle_filled(at,radius,Color32::from_white_alpha(if pressed{45}else{16}));}
    let full=Vec2::splat(36.);
    let small=Vec2::splat(24.);
    match button{
        Button::Camera(true)|Button::StartVideo=>icon!(ui,at,full,"calls/call_camera_active",fg),
        Button::Camera(false)=>icon!(ui,at,full,"calls/call_camera_muted",fg),
        Button::Answer=>icon!(ui,at,full,"calls/call_answer",fg),
        Button::Cancel=>icon!(ui,at,full,"calls/call_cancel",fg),
        Button::End=>icon!(ui,at,full,"calls/call_discard",fg),
        Button::Mic(true)=>icon!(ui,at,full,"calls/call_record_muted",fg),
        Button::Mic(false)=>icon!(ui,at,full,"calls/call_record_active",fg),
        Button::Present=>icon!(ui,at,small,"calls/calls_present",fg),
        Button::Settings=>icon!(ui,at,small,"calls/calls_settings",fg),
        Button::Share=>icon!(ui,at,small,"calls/group_calls_share",fg),
        Button::Message=>icon!(ui,at,full,"calls/call_message",fg),
        Button::Hand=>icon!(ui,at,small,"calls/group_calls_raised_hand",fg),
    }
    ui.painter().text(at+vec2(0.,38.),Align2::CENTER_CENTER,label,FontId::proportional(11.),color("callNameFg"));
    response
}

/// calls_top_bar.cpp uses the same call state as the detached panel.
pub(super) fn bar(ui:&mut egui::Ui,app:&mut RAyugramApp){
    let Some(v)=&app.calls.view else{return};
    if v.stage.finished() || v.stage==Stage::Preview || v.room.scheduled.is_some(){return;}
    // MainWidget places the next bar directly under the 38px call bar.
    let spacing = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y=0.;
    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),38.),Sense::hover());
    ui.spacing_mut().item_spacing.y=spacing;
    let fg=color("callBarFg");
    let mute=Rect::from_min_size(r.min,vec2(41.,38.));
    let hang=Rect::from_min_size(r.right_top()-vec2(41.,0.),mute.size());
    let mid=Rect::from_min_max(mute.right_top(),hang.left_bottom());
    if v.direct() || v.stage!=Stage::Connected{
        ui.painter().rect_filled(r,0.,color(if !v.direct() || v.muted{"callBarBgMuted"}else{"callBarBg"}));
    }else{
        let mut mesh=egui::Mesh::default();
        let mut edge=|x:f32,ink:Color32|{
            let left=mesh.vertices.len() as u32;
            mesh.colored_vertex(pos2(x,r.top()),ink);
            mesh.colored_vertex(pos2(x,r.bottom()),ink);
            if left>0 {
                mesh.add_triangle(left-2,left-1,left);
                mesh.add_triangle(left,left-1,left+1);
            }
        };
        if v.room.locked{
            edge(r.left(),color("groupCallForceMutedBar1"));
            edge(r.left()+0.35*r.width(),color("groupCallForceMutedBar2"));
            edge(r.right(),color("groupCallForceMutedBar3"));
        }else{
            edge(r.left(),color(if v.muted{"groupCallMuted1"}else{"groupCallLive1"}));
            edge(r.right(),color(if v.muted{"groupCallMuted2"}else{"groupCallLive2"}));
        }
        ui.painter().add(egui::Shape::mesh(mesh));
    }
    if v.muted{icon!(ui,mute.center(),Vec2::splat(36.),"calls/call_record_muted",fg);}
    else{icon!(ui,mute.center(),Vec2::splat(36.),"calls/call_record_active",fg);}
    icon!(ui,hang.center(),Vec2::splat(36.),"calls/call_discard",fg);
    if v.direct(){
        ui.painter().text(mid.left_center(),Align2::LEFT_CENTER,status(v),FontId::proportional(13.),fg);
    }else if !app.ayu.streamer_mode{
        for (i,member) in v.room.members.iter().take(3).enumerate().rev(){
            let at=mid.left_center()+vec2(14.+i as f32*20.,0.);
            widgets::avatar(ui,Rect::from_center_size(at,Vec2::splat(28.)),app.avatar_for(member.id),&member.name,member.id);
        }
    }
    if !app.ayu.streamer_mode {
        label(ui,r.center(),Align2::CENTER_CENTER,&v.title,semibold(13.),fg,(r.width()-226.).max(0.));
    }
    let hit=|r:Rect,id,enabled|{
        let response=ui.interact(r,ui.scope_id().with(id),if enabled{Sense::click()}else{Sense::hover()});
        if response.is_pointer_button_down_on(){ui.painter().circle_filled(r.center(),16.,color("callBarMuteRipple"));}
        enabled && response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    };
    if hit(mute,"bar-mic",!v.room.locked && (v.direct()||v.stage==Stage::Connected)){control(app,Control::Muted(!v.muted));}
    if hit(mid,"bar-panel",true){app.calls.focus=true;}
    if hit(hang,"bar-end",true){
        if !v.direct() && v.room.manager{
            app.calls.focus=true;
            app.calls.panel.dialog=Some(Dialog::Exit(false));
        }else{control(app,Control::Leave{end_for_all:false});}
    }
}

fn send(app:&RAyugramApp,view:&View,control:Control){
    app.send(Command::Call(view.change(control)));
}

fn label(ui:&egui::Ui,at:Pos2,align:Align2,text:&str,font:FontId,fg:Color32,width:f32){
    let (value,_)=elided_text(ui,text,font.clone(),fg,width);
    ui.painter().text(at,align,value,font,fg);
}

fn status(view:&View)->String{
    if view.attempt.cancelled() && !view.stage.finished(){
        return tr("lng_call_status_hanging","Завершение...").to_owned();
    }
    match view.stage{
        Stage::Preview=>tr("lng_call_status_sure","Если Вы хотите начать видеозвонок, нажмите на значок камеры."),
        Stage::Requesting=>tr("lng_call_status_requesting","Запрос..."),
        Stage::Waiting=>tr("lng_call_status_waiting","Ожидание..."),
        Stage::Ringing=>tr("lng_call_status_ringing","Вызов..."),
        Stage::Incoming=>tr("lng_call_status_incoming","Входящий звонок"),
        Stage::Exchanging=>tr("lng_call_status_exchanging","Обмен ключами..."),
        Stage::Connecting=>tr("lng_call_status_connecting","Соединение..."),
        Stage::Connected=>{
            let n=view.started.map_or(0,|start|start.elapsed().as_secs());
            return if n>=3600{format!("{}:{:02}:{:02}",n/3600,n/60%60,n%60)}else{format!("{:02}:{:02}",n/60,n%60)};
        }
        Stage::Busy=>tr("lng_call_status_busy","Занято"),
        Stage::Ended=>tr("lng_call_status_ended","Звонок завершён"),
        Stage::Failed=>tr("lng_call_status_failed","Не удалось позвонить"),
    }.to_owned()
}

fn fingerprint(ui:&egui::Ui,view:&View,rect:Rect){
    if view.fingerprint.is_empty(){return}
    let mut glyphs=&view.fingerprint[..];
    let mut x=rect.center().x-45.;
    let p=pos2(rect.center().x,rect.top()+26.);
    ui.painter().rect_filled(Rect::from_center_size(p,vec2(134.,36.)),18.,color("callBgButton"));
    while !glyphs.is_empty(){
        glyphs=glyphs.trim_start();
        if glyphs.is_empty(){break}
        let Some(found)=emoji::find(glyphs) else{break};
        let (i,n)=(found.index,usize::from(found.byte_len));
        if n==0{return}
        emoji::paint_large_emoji(ui.painter(),i,Rect::from_center_size(pos2(x,p.y),Vec2::splat(26.)));
        x+=30.;
        glyphs=&glyphs[n..];
    }
}

impl Panel {
    pub fn show(&mut self,root:&egui::Ui,app:&mut RAyugramApp,view:&mut View)->bool{
        if app.calls.closed_at.is_some_and(|at|at.elapsed()>=Duration::from_millis(950)) && view.stage!=Stage::Busy{
            return false;
        }
        let focus=std::mem::take(&mut app.calls.focus);
        let min=vec2(380.,520.);
        let initial=*self.initial.get_or_insert_with(||{
            let size=if view.direct(){vec2(720.,540.)}else{min};
            let center=root.input(|i|i.viewport().outer_rect.map(|r|r.center()).unwrap_or(root.max_rect().center()));
            let saved=if view.direct(){app.settings.audio.call_window}else{app.settings.audio.group_call_window};
            let default=Rect::from_center_size(center,size);
            saved.and_then(|[x,y,w,h]|{
                let rect=Rect::from_min_size(pos2(x,y),vec2(w,h));
                let screen=root.input(|i|i.viewport().monitor_size).unwrap_or(vec2(3840.,2160.));
                (rect.is_finite() && w>=min.x && h>=min.y && w<=screen.x && h<=screen.y
                    && rect.intersects(Rect::from_center_size(center,screen))).then_some(rect)
            }).unwrap_or(default)
        });
        let title=match view.kind{Kind::Direct{..} if !app.ayu.streamer_mode && !view.title.is_empty()=>view.title.as_str(),Kind::Direct{..}=>"Звонок",Kind::Group{broadcast:true}=>"Трансляция",Kind::Group{..}=>"Видеочат",Kind::Conference=>"Групповой звонок"};
        let builder=egui::ViewportBuilder::default().with_title(title).with_decorations(false)
            .with_min_inner_size(min).with_inner_size(initial.size()).with_position(initial.min)
            .with_resizable(true).with_active(true);
        let mut keep=true;
        root.ctx().show_viewport_immediate(egui::ViewportId::from_hash_of("call-window"),builder,|ui,_|{
            let ctx=ui.ctx().clone();
            if focus {
                ctx.send_viewport_cmd(Window::Minimized(false));
                ctx.send_viewport_cmd(Window::Focus);
            }
            let rect=ctx.content_rect();
            let mut close=ui.input(|i|i.viewport().close_requested());
            if close {ctx.send_viewport_cmd(Window::CancelClose);}
            let max=ui.input(|i|i.viewport().maximized.unwrap_or(false));
            if !max && let Some(normal)=ui.input(|i|{
                let vp=i.viewport();
                if vp.minimized==Some(true){return None;}
                let pos=vp.outer_rect?.min;
                let size=vp.inner_rect?.size();
                (pos.is_finite() && size.x>=min.x && size.y>=min.y).then_some([pos.x,pos.y,size.x,size.y])
            }){
                let key=if view.direct(){&mut app.settings.audio.call_window}else{&mut app.settings.audio.group_call_window};
                if *key!=Some(normal){
                    *key=Some(normal);
                    app.settings_save_after=Some(Instant::now()+Duration::from_millis(400));
                }
            }
            let drag=ui.interact(rect,ui.scope_id().with("move-call"),Sense::click_and_drag());
            if drag.drag_started_by(egui::PointerButton::Primary){ctx.send_viewport_cmd(Window::StartDrag);}
            if drag.double_clicked() {ctx.send_viewport_cmd(Window::Maximized(!max));}
            ui.painter().rect_filled(rect,0.,color(if view.direct(){"callBgOpaque"}else{"groupCallBg"}));
            if view.direct(){
                keep=self.direct(ui,app,rect,view);
            }else{
                self.group(ui,app,rect,view);
            }
            close|=self.chrome(ui,rect,max);
            if !max{crate::ui::media_view::window::resize_edges(ui,rect);}
            if close{
                if self.dialog.is_some(){self.dialog=None;self.changes.apply(app,view);}
                else if view.stage.finished() || (view.stage==Stage::Preview && !app.calls.pending){keep=false;}
                else if view.direct(){ctx.send_viewport_cmd(Window::Minimized(true));}
                else{self.dialog=Some(Dialog::Exit(false));}
            }
            self.dialogs(ui,app,view);
            if let Some((text,at))=&app.calls.notice && at.elapsed()<Duration::from_secs(4){
                let galley=ui.painter().layout(text.clone(),FontId::proportional(13.),Color32::WHITE,rect.width()-70.);
                let area=Rect::from_center_size(rect.center(),galley.size()+vec2(32.,20.));
                let paint=ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip,ui.scope_id().with("call-notice")));
                paint.rect_filled(area,7.,Color32::from_black_alpha(210));
                paint.galley(area.min+vec2(16.,10.),galley,Color32::WHITE);
            }
            ctx.request_repaint_after(Duration::from_millis(if view.stage.finished(){120}else{500}));
        });
        keep
    }

    fn chrome(&mut self,ui:&egui::Ui,rect:Rect,max:bool)->bool{
        macro_rules! mask{
            ($name:literal)=>{load_mask_for_dpr(ui.ctx(),$name,
                include_bytes!(concat!("../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/",$name,".png")),
                include_bytes!(concat!("../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/",$name,"@2x.png")))};
        }
        let size=vec2(CAPTION_WIDTH,24.);
        for i in 0..4{
            let at=rect.right_top()+vec2(-CAPTION_WIDTH*(0.5+i as f32),12.);
            let bounds=Rect::from_center_size(at,size);
            let response=ui.interact(bounds,ui.scope_id().with(("caption",i)),Sense::click());
            if response.hovered(){
                ui.painter().rect_filled(bounds,0.,if i==0{Color32::from_rgb(232,17,35)}else{color("callIconBg")});
            }
            let tint=color(if response.hovered() || (i==3 && self.top){"callNameFg"}else{"callStatusFg"});
            if i==3{
                if self.top{icon!(ui,at,size,"calls/navbar_pin_filled",tint);}
                else{icon!(ui,at,size,"calls/navbar_pin",tint);}
            }else{
                let mask=match i{
                    0=>mask!("title_button_close"),
                    1 if max=>mask!("title_button_restore"),
                    1=>mask!("title_button_maximize"),
                    _=>mask!("title_button_minimize"),
                };
                paint_icon(ui.painter(),&mask,bounds,tint);
            }
            if response.clicked(){
                match i{
                    0=>return true,
                    1=>ui.ctx().send_viewport_cmd(Window::Maximized(!max)),
                    2=>ui.ctx().send_viewport_cmd(Window::Minimized(true)),
                    _=>{
                        self.top=!self.top;
                        ui.ctx().send_viewport_cmd(Window::WindowLevel(if self.top{egui::WindowLevel::AlwaysOnTop}else{egui::WindowLevel::Normal}));
                    }
                }
            }
        }
        false
    }

    fn direct(&mut self,ui:&mut egui::Ui,app:&mut RAyugramApp,rect:Rect,view:&mut View)->bool{
        let middle=rect.center().x;
        let preview=view.stage==Stage::Preview;
        let busy=view.stage==Stage::Busy;
        let incoming=view.stage==Stage::Incoming;
        let at=pos2(middle,rect.bottom()-54.);
        let has_video=self.video.show(ui,view,rect);
        if !has_video{
            let available=if view.fingerprint.is_empty(){-8.}else{28.};
            let top=rect.top()+available+((rect.height()-87.-available-284.)*0.5).max(0.);
            app.request_avatar(view.peer_id);
            widgets::avatar(ui,Rect::from_center_size(pos2(middle,top+101.),Vec2::splat(160.)),app.avatar_for(view.peer_id),&view.title,view.peer_id);
            label(ui,pos2(middle,top+235.),Align2::CENTER_CENTER,&view.title,semibold(21.),color("callNameFg"),rect.width()-28.);
            let text=ui.painter().layout(status(view),FontId::proportional(14.),color("callStatusFg"),rect.width()-28.);
            ui.painter().galley(pos2(middle-text.size().x/2.,top+254.),text,color("callStatusFg"));
        }
        fingerprint(ui,view,rect);
        if view.other_muted && view.stage==Stage::Connected{
            let user=if app.ayu.streamer_mode{"…"}else{view.peer.as_ref().and_then(|p|match p{
                Peer::User(u)=>u.first_name(), _=>None,
            }).unwrap_or(&view.title)};
            let message=tr("lng_call_microphone_off","У {user} выключен микрофон").replace("{user}",user);
            let fg=color("videoPlayIconFg");
            let text=ui.painter().layout(message,FontId::proportional(12.),fg,rect.width()-80.);
            let size=text.size()+vec2(56.,15.);
            let pos=pos2(middle-size.x/2.,rect.bottom()-87.-12.-size.y);
            ui.painter().rect_filled(Rect::from_min_size(pos,size),size.y/2.,color("videoPlayIconBg"));
            icon!(ui,pos+vec2(22.,17.),Vec2::splat(24.),"calls/calls_mute_tooltip",fg);
            ui.painter().galley(pos+vec2(41.,7.),text,fg);
        }
        if (view.stage.finished() && !busy) || view.attempt.cancelled() {return true;}
        let shift=vec2(68.,0.);
        let start_video=tr("lng_call_start_video","Вкл. видео");
        let cancel=tr("lng_call_cancel","Отменить");
        if preview{
            let cancel=button(ui,at,cancel,Button::Cancel,Style::Active);
            let audio=button(ui,at+shift,tr("lng_call_start","Позвонить"),Button::Answer,Style::Answer);
            let video=button(ui,at-shift,start_video,Button::StartVideo,Style::Answer);
            if !app.calls.pending {
                if cancel.clicked(){return false;}
                if audio.clicked()||video.clicked(){
                    dial(app,view,video.clicked());
                }
            }
        }else{
            // calls_panel.cpp::updateHangupGeometry, without a conference button.
            let left=at+shift*if incoming||busy{-0.5}else{0.5};
            let right=if incoming||busy{left+shift}else{left};
            let camera_at=left-shift;
            let mic_at=right+shift;
            let camera=button(ui,camera_at,if view.camera{tr("lng_call_stop_video","Выкл. видео")}else{start_video},Button::Camera(view.camera),if view.camera{Style::Plain}else{Style::Active});
            let mic=button(ui,mic_at,if view.muted{tr("lng_call_unmute_audio","Вкл. звук")}else{tr("lng_call_mute_audio","Выкл. звук")},Button::Mic(view.muted),if view.muted{Style::Active}else{Style::Plain});
            devices::corner(ui,app,view,camera_at,true,!view.camera);
            devices::corner(ui,app,view,mic_at,false,view.muted);
            if camera.clicked(){
                if busy {view.camera=!view.camera;} else {send(app,view,Control::Camera(!view.camera));}
            }
            if mic.clicked(){
                if busy {view.muted=!view.muted;} else {send(app,view,Control::Muted(!view.muted));}
            }
            if busy {
                if button(ui,left,cancel,Button::Cancel,Style::Active).clicked(){return false;}
                if button(ui,right,tr("lng_call_redial","Перезвонить"),Button::Answer,Style::Answer).clicked(){
                    dial(app,view,view.camera);
                }
                return true;
            }
            if button(ui,left,if incoming{tr("lng_call_decline","Отклонить")}else{tr("lng_call_end_call","Завершить")},Button::End,Style::End).clicked(){
                send(app,view,Control::Leave{end_for_all:false});
            }
            if incoming{
                if button(ui,right,tr("lng_call_accept","Принять"),Button::Answer,Style::Answer).clicked(){send(app,view,Control::Accept);}
            }else if button(ui,camera_at-shift,tr("lng_call_screencast","Экран"),Button::Present,if view.sharing{Style::Active}else{Style::Plain}).clicked(){
                self.share(app,view);
            }
        }
        true
    }

    fn share(&mut self,app:&RAyugramApp,view:&View){
        if view.sharing {send(app,view,Control::Share(None));}
        else {send(app,view,Control::Screens);self.dialog=Some(Dialog::Screens);}
    }
}
