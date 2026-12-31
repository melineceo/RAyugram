//! NotificationDisplayRect, NotificationsCount::SampleWidget and window.style.
use crate::{config::NotifyCorner as Corner,ui::{self,theme::{color,semibold}}};
use eframe::egui::{self,vec2,pos2,Rect,Pos2,Vec2,FontId,Align2,Stroke,Sense};
use std::time::{Instant,Duration};
pub(in crate::ui) const WIDTH:f32=320.;
pub(in crate::ui) const HEIGHT:f32=80.;
const DX:f32=6.;
pub(super) const DY:f32=7.;

#[derive(Clone)]
pub(in crate::ui) struct Display{
    pub name:String,
    pub id:String,
    pub work:Rect,
}

#[cfg(windows)]
fn monitors()->Vec<Display>{
    use std::ptr::{null_mut,null};
    use windows_sys::Win32::{Foundation::{LPARAM,RECT},Graphics::Gdi::{EnumDisplayDevicesW,EnumDisplayMonitors,GetMonitorInfoW,HDC,HMONITOR,MONITORINFOEXW,DISPLAY_DEVICEW},UI::HiDpi::{GetDpiForMonitor,MDT_EFFECTIVE_DPI}};
    let mut list=Vec::<Display>::new();
    unsafe extern "system" fn add(h:HMONITOR,_:HDC,_:*mut RECT,data:LPARAM)->i32{
        let mut info=MONITORINFOEXW::default();
        info.monitorInfo.cbSize=std::mem::size_of_val(&info)as u32;
        if unsafe{GetMonitorInfoW(h,&mut info.monitorInfo)}==0{return 1;}
        let mut device=DISPLAY_DEVICEW::default();
        device.cb=std::mem::size_of_val(&device) as u32;
        let string=|w:&[u16]|String::from_utf16_lossy(&w[..w.iter().position(|&c|c==0).unwrap_or(w.len())]);
        let id=string(&info.szDevice);
        let label=if unsafe{EnumDisplayDevicesW(info.szDevice.as_ptr(),0,&mut device,0)}!=0{
            string(&device.DeviceString)
        }else{String::new()};
        let (mut x,mut y)=(96,96);
        let scale=if unsafe{GetDpiForMonitor(h,MDT_EFFECTIVE_DPI,&mut x,&mut y)}>=0 && x>0 { x as f32/96. }else{1.};
        let work=info.monitorInfo.rcWork;
        let rect=Rect::from_min_max(pos2(work.left as f32/scale,work.top as f32/scale),pos2(work.right as f32/scale,work.bottom as f32/scale));
        let full=info.monitorInfo.rcMonitor;
        let (w,h)=(((full.right-full.left)as f32/scale).round()as i32,((full.bottom-full.top)as f32/scale).round()as i32);
        let name=format!("{} ({w}×{h})",if label.is_empty(){"Display"}else{&label});
        // EnumDisplayMonitors runs callbacks synchronously on this thread.
        unsafe{(*(data as *mut Vec<Display>)).push(Display{name,id,work:rect});}
        1
    }
    unsafe{EnumDisplayMonitors(null_mut(),null(),Some(add),(&mut list as *mut Vec<Display>) as LPARAM);}
    list
}

pub(in crate::ui) fn displays(ctx:&egui::Context)->Vec<Display>{
    let key=egui::Id::unique("notify-displays");
    if let Some((t,list))=ctx.data(|d|d.get_temp::<(Instant,Vec<Display>)>(key)) && t.elapsed()<Duration::from_secs(3){return list;}
    #[cfg(windows)]
    let mut list=monitors();
    #[cfg(not(windows))]
    let mut list=Vec::new();
    if list.is_empty(){
        let work=Rect::from_min_size(Pos2::ZERO,ctx.input(|i|i.viewport().monitor_size).unwrap_or_else(||ctx.content_rect().size()));
        list.push(Display{name:String::new(),id:String::new(),work});
    }
    ctx.data_mut(|d|d.insert_temp(key,(Instant::now(),list.clone())));
    list
}

pub(in crate::ui) fn desktop(ctx:&egui::Context,display:&str)->Rect{
    let list=displays(ctx);
    if !display.is_empty()&&let Some(screen)=list.iter().find(|d|d.id==display){return screen.work;}
    let main=ctx.input(|i|i.viewport().outer_rect);
    if let Some(screen)=main.and_then(|rect|list.iter().find(|d|d.work.contains(rect.center()))){return screen.work;}
    list[0].work
}

pub(in crate::ui) fn top(pos:Corner)->bool{matches!(pos,Corner::TopLeft|Corner::TopCenter|Corner::TopRight)}
pub(in crate::ui) fn place(rect:Rect,pos:Corner,offset:f32,height:f32)->Pos2{
    let x=match pos{
        Corner::TopLeft|Corner::BottomLeft=>rect.left()+DX,
        Corner::TopRight|Corner::BottomRight=>rect.right()-WIDTH-DX,
        Corner::TopCenter=>rect.center().x-WIDTH*0.5,
    };
    let y=if top(pos){rect.top()+DY+offset}else{rect.bottom()-DY-height-offset};
    pos2(x,y)
}

pub(super) fn builder(origin:Pos2,height:f32,pass:bool)->egui::ViewportBuilder{
    egui::ViewportBuilder::default().with_title("RAyugram")
        .with_taskbar(false).with_decorations(false).with_resizable(false).with_active(false)
        .with_always_on_top().with_mouse_passthrough(pass)
        .with_position(origin).with_inner_size(vec2(WIDTH,height))
}

pub(super) fn card(ui:&mut egui::Ui,area:Rect,title:&str)->egui::Response{
    ui.painter().rect_filled(area,0.,color("notificationBg"));
    ui.painter().rect_stroke(area,0.,Stroke::new(1.,color("windowShadowFgFallback")),egui::StrokeKind::Inside);
    let close=Rect::from_min_size(area.right_top()+vec2(-31.,2.),Vec2::splat(30.));
    let response=ui.interact(close,ui.scope_id().with("close"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let glyph=ui::appearance::source_texture(ui,include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/simple_close@2x.png"));
    ui::assets::paint_icon(ui.painter(),&glyph,Rect::from_center_size(close.center(),Vec2::splat(10.)),color(if response.hovered(){"smallCloseIconFgOver"}else{"smallCloseIconFg"}));
    let (title,_)=ui::appearance::elided_text(ui,title,semibold(13.),color("dialogsNameFg"),206.);
    ui.painter().text(area.min+vec2(83.,7.),Align2::LEFT_TOP,title,semibold(13.),color("dialogsNameFg"));
    response
}

pub(in crate::ui) fn samples(ctx:&egui::Context,display:&str,pos:Corner,count:u8,icon:&str){
    if ctx.embed_viewports(){return;}
    let screen=desktop(ctx,display);
    for idx in 0..count.clamp(1,5){
        let origin=place(screen,pos,idx as f32*(HEIGHT+DY),HEIGHT);
        let id=egui::ViewportId::from_hash_of(("notification-sample",idx));
        ctx.show_viewport_immediate(id,builder(origin,HEIGHT,true),|ui,_|{
            let area=ui.max_rect();
            card(ui,area,"RAyugram");
            ui::app_icons::draw(ui,icon,Rect::from_min_size(area.min+vec2(9.,9.),Vec2::splat(62.)));
            let sample=crate::telegram::settings_security::labels::tr("lng_notification_sample","Это пример уведомления");
            let (text,_)=ui::appearance::elided_text(ui,sample,FontId::proportional(13.),color("dialogsTextFgService"),206.);
            ui.painter().text(area.min+vec2(83.,30.),Align2::LEFT_TOP,text,FontId::proportional(13.),color("dialogsTextFgService"));
        });
    }
}

#[test]
fn previews_are_anchored_inside_the_selected_work_area(){
    let screen=Rect::from_min_size(pos2(-1920.,20.),vec2(1920.,1048.));
    assert_eq!(place(screen,Corner::TopCenter,0.,80.),pos2(-1120.,27.));
    assert_eq!(place(screen,Corner::BottomRight,87.,80.),pos2(-326.,894.));
    assert_eq!(place(screen,Corner::BottomLeft,0.,80.),pos2(-1914.,981.));
}
