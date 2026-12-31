use super::{appearance,notifications,tr,save,State,RAyugramApp as App,Tone};
use crate::{config::NotifyView,ui::{self,theme::{color,semibold},emoji_panel::emoji}};
use eframe::egui::{self,vec2,pos2,Rect,Vec2,Align2,Color32,FontId,Sense,Stroke};

pub(super) fn general(ui:&mut egui::Ui,app:&mut App,state:&mut State){
    ui.add_space(12.);
    let mut changed=false;
    let prefs=&mut app.settings.notifications;
    if app.accounts.rows.len()>1 {
        appearance::subsection_title(ui,tr("lng_settings_show_from","Показывать уведомления от"));
        changed|=appearance::toggle_row(ui,tr("lng_settings_notify_all","Все аккаунты"),&mut prefs.from_all,true);
        ui.add_space(6.);
        appearance::divider_text(ui,tr("lng_settings_notify_all_about","Отключите эту настройку, чтобы получать уведомления только от текущего аккаунта."));
        ui.add_space(12.);
    }
    appearance::subsection_title(ui,tr("lng_settings_notify_global","Общие настройки"));
    changed|=appearance::toggle_source_row(ui,icon!("info_notifications"),tr("lng_settings_desktop_notify","Уведомления на рабочем столе"),&mut prefs.desktop,true);
    if appearance::toggle_source_row(ui,icon!("dock_bounce"),"Анимация иконки на панели задач",&mut prefs.flash_taskbar,true){
        if !prefs.flash_taskbar{
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Reset));
        }
        changed=true;
    }
    changed|=appearance::toggle_source_row(ui,icon!("unmute"),tr("lng_settings_sound_allowed","Звук"),&mut prefs.sound,true);
    if volume(ui,tr("lng_settings_master_volume_notifications","Громкость"),&mut prefs.volume,prefs.sound){
            let v=prefs.volume;
            notifications::play(app,Tone::Default,v,true);
            changed=true;
    }
    ui.add_space(6.);
    let enabled=app.settings.notifications.desktop;
    let slide=ui.ctx().animate_bool_with_time(ui.scope_id().with("desktop-notify"),enabled,ui::power::interface_duration(ui.ctx(),0.2));
    if slide>0.0 {
        changed|=preview(ui,app,state,slide);
    }
    if slide<1.0 {
        let (bar,_)=ui.allocate_exact_size(vec2(ui.available_width(),8.*(1.-slide)),Sense::hover());
        appearance::paint_divider(ui,bar);
    }
    if changed{save(app);}
}

// Ui::AddRingtonesVolumeSlider uses 100 discrete levels and previews only on release.
// Window::Notifications::System::volumeSupported and AddRingtonesVolumeSlider.
// On Windows even native notifications allow app-controlled sound volume.
// The desktop banner toggle controls only the preview, not this slider.
pub(super) fn volume(ui:&mut egui::Ui,title:&str,value:&mut u8,enabled:bool)->bool{
    volume_slider(ui,title,value,enabled,false)
}
pub(super) fn volume_slider(ui:&mut egui::Ui,title:&str,value:&mut u8,enabled:bool,initial:bool)->bool{
    let duration=if initial {0.} else {ui::power::interface_duration(ui.ctx(),0.2)};
    let progress=ui.ctx().animate_bool_with_time(ui.scope_id().with(("volume-wrap",title)),enabled,duration);
    if progress<=0. { return false; }
    let (slot,_)=ui.allocate_exact_size(vec2(ui.available_width(),64.*progress),Sense::hover());
    let mut child=ui.new_child(egui::UiBuilder::new().max_rect(slot));
    child.shrink_clip_rect(slot);
    if !enabled{child.disable();}
    let ui=&mut child;
    appearance::subsection_title(ui,title);
    let (area,_)=ui.allocate_exact_size(vec2(ui.available_width(),29.),Sense::hover());
    let rect=Rect::from_min_max(area.min+vec2(21.,7.),area.right_top()+vec2(-59.,22.));
    let mut slot=ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    let id=ui.scope_id().with(("ringtone-level",title));
    let mut v=ui.data(|d|d.get_temp::<u16>(id)).unwrap_or((*value as u16).clamp(1,100));
    let slider=ui::controls::settings_slider(&mut slot,id,&mut v,1..=100,true);
    ui.painter().text(pos2(area.right()-21.,rect.center().y),Align2::RIGHT_CENTER,format!("{v}%"),FontId::proportional(12.),color("windowActiveTextFg"));
    if slider.drag_stopped() || (slider.changed()&&!slider.dragged()){
        ui.data_mut(|d|d.remove::<u16>(id));
        *value=v as u8;
        true
    }else{
        if slider.dragged(){ui.data_mut(|d|d.insert_temp(id,v));}
        else{ui.data_mut(|d|d.remove::<u16>(id));}
        false
    }
}
fn change(view:NotifyView,name:bool)->NotifyView {
    use NotifyView::*;
    match (view,name){
        (Hidden,true)|(Preview,false)=>Name,
        (_,true)=>Hidden,
        (_,false)=>Preview,
    }
}
fn check(ui:&mut egui::Ui,r:Rect,label:&str,on:bool)->bool{
    let response=ui.interact(r,ui.scope_id().with(("preview-check",label)),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(||egui::WidgetInfo::selected(egui::Role::CheckBox,true,on,label));
    let bg=color("msgServiceBg");
    let fg=color("msgServiceFg");
    ui.painter().rect_filled(r,15.,bg);
    if response.hovered(){ui.painter().rect_filled(r,15.,fg.gamma_multiply(0.07));}
    let center=r.left_center()+vec2(19.,0.);
    let t=ui.ctx().animate_bool_with_time(response.id.with("mark"),on,ui::power::interface_duration(ui.ctx(),0.2));
    ui.painter().circle_stroke(center,8.,Stroke::new(2.,fg));
    if t>0.{
        ui.painter().circle_filled(center,t*8.5,fg);
        let tip=center+vec2(-2.,3.);
        let stroke=Stroke::new(2.,bg.linear_multiply(t));
        ui.painter().line_segment([tip+vec2(-3.,-3.),tip],stroke);
        ui.painter().line_segment([tip,tip+vec2(6.,-6.)],stroke);
    }
    ui.painter().text(r.left_center()+vec2(36.,0.),Align2::LEFT_CENTER,label,semibold(13.),fg);
    response.clicked()
}

fn preview(ui:&mut egui::Ui,app:&mut App,state:&mut State,progress:f32)->bool{
    let view=app.settings.notifications.view;
    let body=tr("lng_notification_preview_text","В Токио утро 😎");
    let hidden=tr("lng_notification_preview","У Вас новое сообщение");
    let width=ui.available_width();
    let margin=40_f32.min((width-190.).max(0.)/2.);
    let available=(width-2.*margin-78.).max(1.);
    let text_font=FontId::proportional(14.);
    let fg=color("historyTextInFg");
    let wrap=[body,hidden].iter().any(|s|ui.painter().layout_no_wrap((*s).into(),text_font.clone(),fg).size().x>=available);
    let h=58.+if wrap{18.}else{0.};
    let (area,_)=ui.allocate_exact_size(vec2(width,progress*(h+78.)),Sense::hover());
    if !ui.is_rect_visible(area){return false}
    let mut child=ui.new_child(egui::UiBuilder::new().max_rect(area));
    child.shrink_clip_rect(area);
    let ui=&mut child;
    appearance::paint_wallpaper(ui,&app.appearance,&app.assets.background,area,0.);
    let bubble=Rect::from_min_size(area.min+vec2(margin,20.),vec2(width-2.*margin,h));
    ui.painter().rect_filled(bubble,6.,color("msgInBg"));
    let photo=Rect::from_min_size(bubble.min+vec2(14.,11.),Vec2::splat(36.));
    let title=if view!=NotifyView::Hidden{
        let dino=state.dino.get_or_insert_with(||ui::assets::load_topic_art(ui.ctx(),"notify-preview-dino",
            include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/settings/dino.svg"),36));
        let max=crate::ayu::userpic::DEFAULT_AVATAR_CORNERS;
        let radius=crate::ayu::userpic::AvatarCorners::new(app.ayu.avatar_corners.clamp(0,max),max)
            .map_or(18.,|v|v.radius(36.));
        egui::Image::new(&*dino).corner_radius(radius as f32).paint_at(ui,photo);
        tr("lng_notification_preview_title","Дино")
    }else{
        ui::app_icons::draw(ui,&app.ayu.app_icon,photo);
        "RAyugram"
    };
    let (title,_)=appearance::elided_text(ui,title,semibold(14.),fg,available);
    ui.painter().text(bubble.min+vec2(64.,9.),Align2::LEFT_TOP,title,semibold(14.),fg);
    let line=if view==NotifyView::Preview{body}else{hidden};
    let icon=line.strip_suffix('😎').and_then(|s|emoji::index_of("😎").map(|i|(s,i)));
    let galley=ui.painter().layout(icon.map_or(line,|v|v.0).to_owned(),text_font,fg,available);
    let start=bubble.min+vec2(64.,30.);
    if let Some((_,index))=icon{
        let point=start+vec2(galley.size().x,(galley.size().y-18.).max(0.));
        emoji::paint_emoji(ui.painter(),index,Rect::from_min_size(point,Vec2::splat(18.)),Color32::WHITE);
    }
    ui.painter().galley(start,galley,fg);
    let a=tr("lng_notification_show_name","Имя");
    let b=tr("lng_notification_show_text","Текст");
    let w=|label:&str|ui.painter().layout_no_wrap(label.to_owned(),semibold(13.),fg).size().x.ceil()+46.;
    let (left,right)=(w(a),w(b));
    let origin=pos2(area.center().x-(left+right+12.)*0.5,bubble.bottom()+14.);
    let first=check(ui,Rect::from_min_size(origin,vec2(left,30.)),a,view!=NotifyView::Hidden);
    let second=check(ui,Rect::from_min_size(origin+vec2(left+12.,0.),vec2(right,30.)),b,view==NotifyView::Preview);
    if first||second{app.settings.notifications.view=change(view,first);}
    first||second
}

#[test]
fn preview_never_exposes_text_with_a_hidden_name(){
    use NotifyView::*;
    assert_eq!(change(Preview,true),Hidden);
    assert_eq!(change(Hidden,false),Preview);
    assert_eq!(change(Preview,false),Name);
    assert_eq!(change(Hidden,true),Name);
    assert_eq!(change(Name,true),Hidden);
    assert_eq!(change(Name,false),Preview);
}
