//! NotificationsCount and the five-section slider from settings_notifications.cpp.
use super::{tr,save,appearance,RAyugramApp as App};
use crate::{config::NotifyCorner as Corner,ui::{self,assets::paint_icon,notifications::overlay,theme::color}};
use eframe::egui::{self,Pos2,Rect,Vec2,vec2,pos2,FontId,Sense,Align2};
use Corner::*;

#[derive(Default)]
pub(super) struct State{
    pressed:Option<Corner>,
    pub(super) hover:Option<Corner>,
}
impl State{
    pub fn reset(&mut self){self.pressed=None;self.hover=None;}
}
fn corner(rect:Rect,p:Pos2)->Option<Corner>{
    if !rect.contains(p){return None;}
    let x=p.x-rect.left();
    let y=p.y-rect.top();
    let w=(rect.width()/3.).floor();
    let h=(rect.height()/3.).floor();
    let left=x<w;
    let right=x>=rect.width()-w;
    if y<h{
        if left{Some(TopLeft)}else if right{Some(TopRight)}else if x<2.*w{Some(TopCenter)}else{None}
    }else if y>=rect.height()-h{
        if left{Some(BottomLeft)}else if right{Some(BottomRight)}else{None}
    }else{None}
}
fn sample(ui:&egui::Ui,min:Pos2,opacity:f32,radius:f32){
    let mut painter=ui.painter().clone();
    painter.multiply_opacity(opacity);
    painter.rect_filled(Rect::from_min_size(min,vec2(64.,16.)),0.,color("notificationBg"));
    painter.rect_filled(Rect::from_min_size(min+Vec2::splat(2.),Vec2::splat(12.)),radius,color("notificationSampleUserpicFg"));
    painter.rect_filled(Rect::from_min_size(min+vec2(16.,3.),vec2(16.,2.)),1.,color("notificationSampleNameFg"));
    for y in [7.,11.]{
        painter.rect_filled(Rect::from_min_size(min+vec2(16.,y),vec2(42.,2.)),1.,color("notificationSampleTextFg"));
    }
    painter.rect_filled(Rect::from_min_size(min+vec2(60.,2.),Vec2::splat(2.)),0.,color("notificationSampleCloseFg"));
}
fn monitor(ui:&mut egui::Ui,app:&mut App,state:&mut State)->bool{
    let (r,hit)=ui.allocate_exact_size(vec2(ui.available_width(),230.),Sense::click_and_drag());
    let rect=Rect::from_center_size(r.center_top()+vec2(0.,90.),vec2(280.,160.));
    state.hover=if hit.contains_pointer(){ui.input(|i|i.pointer.hover_pos()).and_then(|p|corner(rect,p))}else{None};
    if state.hover.is_some(){ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);}
    let (pressed,released)=ui.input(|i|(i.pointer.any_pressed(),i.pointer.any_released()));
    if pressed{state.pressed=state.hover;}
    let prefs=&mut app.settings.notifications;
    let mut changed=false;
    if released&& let Some(chosen)=state.pressed.take() && Some(chosen)==state.hover && chosen!=prefs.position{
        prefs.position=chosen;
        changed=true;
    }
    if !ui.is_rect_visible(r){return changed;}
    ui.painter().rect_filled(rect,0.,color("notificationsBoxScreenBg"));
    let mask=appearance::source_texture(ui,include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/monitor@2x.png"));
    paint_icon(ui.painter(),&mask,Rect::from_center_size(r.center(),vec2(300.,230.)),color("notificationsBoxMonitorFg"));
    let max=crate::ayu::userpic::DEFAULT_AVATAR_CORNERS;
    let radius=crate::ayu::userpic::AvatarCorners::new(app.ayu.avatar_corners.clamp(0,max),max).map_or(6.,|v|v.radius(12.)) as f32;
    for pos in [TopLeft,TopCenter,TopRight,BottomLeft,BottomRight]{
        let x=match pos{
            TopLeft|BottomLeft=>rect.left()+5.,
            TopRight|BottomRight=>rect.right()-69.,
            TopCenter=>rect.center().x-32.,
        };
        let top=overlay::top(pos);
        let y=if top{rect.top()+5.}else{rect.bottom()-21.};
        if prefs.position==pos{
            for i in 0..5u8{
                let a=ui.ctx().animate_bool_with_time(hit.id.with(("count",i)),i<prefs.count.clamp(1,5),ui::power::interface_duration(ui.ctx(),0.15));
                if a>0.{sample(ui,pos2(x,y+(if top{18.}else{-18.})*f32::from(i)),a,radius);}
            }
        }else{sample(ui,pos2(x,y),0.5,radius);}
    }
    if let Some(pos)=state.hover{overlay::samples(ui.ctx(),&prefs.display,pos,prefs.count,&app.ayu.app_icon);}
    changed
}
fn count_slider(ui:&mut egui::Ui,value:&mut u8)->bool{
    let (area,_)=ui.allocate_exact_size(vec2(ui.available_width(),50.),Sense::hover());
    let line=Rect::from_min_max(area.left_top()+vec2(21.,7.),area.max-vec2(21.,4.));
    let response=ui.interact(line,ui.scope_id().with("count"),Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let step=(line.width()+3.)/5.;
    let previous=*value;
    *value=previous.clamp(1,5);
    if (response.clicked()||response.dragged_by(egui::PointerButton::Primary))&&let Some(p)=response.interact_pointer_pos(){
        *value=((p.x-line.left())/step).floor().clamp(0.,4.)as u8+1;
    }
    for i in 0..5{
        let start=line.min+vec2(i as f32*step,5.);
        let bar=Rect::from_min_size(start,vec2(step-3.,3.));
        let active=i+1==*value;
        ui.painter().rect_filled(bar,1.,color("windowBgOver"));
        let fade=ui.ctx().animate_bool_with_time(response.id.with(i),active,ui::power::interface_duration(ui.ctx(),0.15));
        if fade>0.{ui.painter().rect_filled(bar,1.,color("sliderBgActive").linear_multiply(fade));}
        ui.painter().text(pos2(bar.center().x,line.top()+17.),Align2::CENTER_TOP,(i+1).to_string(),FontId::proportional(13.),color(if active{"windowActiveTextFg"}else{"windowSubTextFg"}));
    }
    previous!=*value
}
fn divide(ui:&mut egui::Ui){ui.add_space(6.);appearance::section_divider(ui);ui.add_space(6.);}
pub(super) fn show(ui:&mut egui::Ui,app:&mut App,state:&mut State){
    let prefs=&mut app.settings.notifications;
    let mut changed=false;
    #[cfg(windows)]
    {
        appearance::subsection_title(ui,tr("lng_settings_native_title","Взаимодействие с системой"));
        if appearance::toggle_row(ui,tr("lng_settings_use_windows","Использовать уведомления Windows"),&mut prefs.native,true){
            if prefs.native && super::notifications::windows::enable(&app.shell_links).is_err(){
                prefs.native=false;
                app.status_notice=Some(("Не удалось включить уведомления Windows.".into(),std::time::Instant::now()));
            }else{changed=true;}
        }
        if prefs.native{
            ui.add_space(12.);
            state.reset();
            if changed{save(app);}
            return;
        }
        changed|=appearance::toggle_row(ui,tr("lng_settings_skip_in_focus","Соблюдать режим фокусирования"),&mut prefs.respect_focus,true);
    }
    let displays=overlay::displays(ui.ctx());
    if displays.len()>1{
        divide(ui);
        appearance::subsection_title(ui,tr("lng_settings_notifications_display","Экран для уведомлений"));
        let default=tr("lng_settings_notifications_display_default","По умолчанию");
        let found=displays.iter().any(|d|d.id==prefs.display);
        for (i,(id,label)) in std::iter::once(("",default)).chain(displays.iter().map(|d|(d.id.as_str(),d.name.as_str()))).enumerate(){
            let selected=if prefs.display.is_empty()||found{id==prefs.display}else{i==1};
            if ui::settings_privacy::editor::radio(ui,label,selected,38.) && id!=prefs.display{
                prefs.display=id.to_owned();
                changed=true;
            }
        }
    }
    divide(ui);
    appearance::subsection_title(ui,tr("lng_settings_notifications_position","Расположение на экране"));
    ui.add_space(12.);
    changed|=monitor(ui,app,state);
    ui.add_space(12.);
    appearance::subsection_title(ui,tr("lng_settings_notifications_count","Количество уведомлений"));
    changed|=count_slider(ui,&mut app.settings.notifications.count);
    ui.add_space(12.);
    if changed{save(app);}
}

#[test]
fn screen_has_five_live_regions_and_no_bottom_center(){
    let r=Rect::from_min_size(pos2(10.,10.),vec2(280.,160.));
    for (x,y,expected) in [(32.,20.,Some(TopLeft)),(150.,28.,Some(TopCenter)),(254.,22.,Some(TopRight)),
        (25.,146.,Some(BottomLeft)),(236.,141.,Some(BottomRight)),(150.,145.,None),(32.,80.,None),(7.,49.,None)]{
        assert_eq!(corner(r,pos2(x,y)),expected);
    }
}
