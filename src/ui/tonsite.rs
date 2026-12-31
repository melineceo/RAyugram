//! iv/iv_controller.cpp and iv/iv_delegate_impl.cpp. TON sites use a
//! separate, unprivileged view. No bot/payment bridge, profile or IPC.
use super::{theme::{color,semibold},window};
use crate::app::RAyugramApp as App;
use eframe::egui::{self,Pos2,Rect,Sense,Vec2,ViewportCommand as Cmd,vec2,pos2};
use raw_window_handle::{HandleError,HasWindowHandle,RawWindowHandle,Win32WindowHandle,WindowHandle};
use reqwest::Url;
use serde::{Deserialize,Serialize};
use std::{num::NonZeroIsize,sync::mpsc,time::{Duration,Instant}};

fn gateway(raw:&str)->Option<String>{
    let (scheme,rest)=raw.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("tonsite") || rest.starts_with('/') ||rest.contains(['\\','"'])
        ||rest.chars().any(|c|c.is_control()||c.is_whitespace()){return None}
    let authority=rest.split(['/','?','#']).next()?;
    if authority.is_empty()||authority.contains(['@',':','%']){return None}
    let mut parsed=Url::parse(&format!("https://{rest}")).ok()?;
    let host=parsed.domain()?;
    if host.split('.').any(|s|s.is_empty()||s.starts_with('-')||s.ends_with('-')
        ||!s.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-')){return None}
    let label=host.replace('-',"-h").replace('.',"-d");
    if label.len()>63{return None}
    parsed.set_host(Some(&format!("{label}.magic.org"))).ok()?;
    Some(parsed.to_string())
}
fn inside(url:&Url)->bool{
    url.scheme()=="https"&&url.username().is_empty()&&url.password().is_none()&&url.port().is_none()
        &&url.domain().is_some_and(|host|host.ends_with(".magic.org")&&host.len()>10)
}
fn display(raw:&str)->Option<String>{
    let parsed=Url::parse(raw).ok()?;
    if !inside(&parsed){return None}
    let label=parsed.domain()?.strip_suffix(".magic.org")?;
    if label.contains('.') {return Some(parsed.to_string())}
    let host=label.replace("-d",".").replace("-h","-");
    let (decoded,valid)=idna::domain_to_unicode(&host);
    valid.ok()?;
    let suffix=parsed.as_str().strip_prefix(&format!("https://{label}.magic.org"))?;
    Some(format!("tonsite://{decoded}{suffix}"))
}

const MIN:Vec2=vec2(380.,480.);
#[derive(Debug,Clone,Copy,Default,PartialEq,Serialize,Deserialize)]
#[serde(default)]
pub(crate) struct Preferences{normal:Option<[f32;4]>,maximized:bool,zoom:u16}
impl Preferences{
    fn initial(self,work:Rect,center:Pos2)->Rect{
        let saved=self.normal.map(|[x,y,w,h]|Rect::from_min_size(pos2(x,y),vec2(w,h)))
            .filter(|r|r.is_finite()&&r.width()>=384.&&r.height()>=480.&&r.intersects(work));
        let size=saved.map_or(vec2(600.,800.),|r|r.size()).min(work.size()).max(MIN);
        let at=saved.map_or(center-size/2.,|r|r.min).clamp(work.min,(work.max-size).max(work.min));
        Rect::from_min_size(at.round(),size)
    }
    fn zoom(self,ctx:&egui::Context)->u16{
        if self.zoom!=0{return self.zoom.clamp(25,400)}
        let exact=(ctx.zoom_factor()*100.).round() as u16;
        let a=(exact+5)/10*10;
        let b=(exact+12)/25*25;
        (if b.abs_diff(exact)<=a.abs_diff(exact){b}else{a}).clamp(25,400)
    }
}

struct Parent(NonZeroIsize);
impl HasWindowHandle for Parent{
    fn window_handle(&self)->Result<WindowHandle<'_>,HandleError>{
        // The immediate viewport is owned by eframe and outlives the view.
        Ok(unsafe{WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(self.0)))})
    }
}

fn bounds(rect:Rect,ctx:&egui::Context)->wry::Rect{
    let s=ctx.pixels_per_point();
    wry::Rect{position:wry::dpi::PhysicalPosition::new((rect.left()*s).round()as i32,(rect.top()*s).round()as i32).into(),
        size:wry::dpi::PhysicalSize::new((rect.width()*s).round().max(1.)as u32,(rect.height()*s).round().max(1.)as u32).into()}
}

struct Page{
    view:wry::WebView,
    external:mpsc::Receiver<String>,
    bounds:wry::Rect,
    zoom:u16,
}
impl Page{
    fn new(hwnd:isize,ctx:&egui::Context,rect:Rect,address:&str)->anyhow::Result<Self>{
        let (tx,external)=mpsc::sync_channel(1);
        let bounds=bounds(rect,ctx);
        let repaint=ctx.clone();
        let loaded=ctx.clone();
        let parent=Parent(NonZeroIsize::new(hwnd).ok_or_else(||anyhow::anyhow!("Нет окна"))?);
        let view=wry::WebViewBuilder::new().with_bounds(bounds).with_url(address)
            .with_incognito(true).with_devtools(false).with_general_autofill_enabled(false)
            .with_permission_handler(|_|wry::PermissionResponse::Deny)
            .with_download_started_handler(|_,_|false)
            .with_new_window_req_handler(|_,_|wry::NewWindowResponse::Deny)
            .with_on_page_load_handler(move|_,_|loaded.request_repaint_of(egui::ViewportId::ROOT))
            .with_navigation_handler(move|raw|{
                if raw=="about:blank"{return true}
                let Ok(url)=Url::parse(&raw)else{return false};
                if inside(&url){return true}
                if raw.len()<=8192&&matches!(url.scheme(),"http"|"https")&&url.host_str().is_some()
                    &&url.password().is_none()&&url.username().is_empty()&&tx.try_send(url.to_string()).is_ok(){
                    repaint.request_repaint_of(egui::ViewportId::ROOT);
                }
                false
            }).build_as_child(&parent)?;
        Ok(Self{view,bounds,zoom:0,external})
    }
}

#[derive(Default)]
pub(crate) struct Window{
    requested:Option<String>,page:Option<Page>,title:String,hwnd:isize,initial:Option<Rect>,
}
impl Window{
    pub(super) fn open(&mut self,raw:&str)->bool{
        let Some(url)=gateway(raw) else{return false};
        self.requested=Some(url);
        true
    }
    pub(crate) fn close(&mut self){*self=Self::default();}
    fn frame(&mut self,ui:&mut egui::Ui,parent:isize,prefs:&mut Preferences,external:&mut Option<String>)->anyhow::Result<bool>{
        let ctx=ui.ctx().clone();
        if ui.input(|i|i.viewport().close_requested()||i.key_pressed(egui::Key::Escape)
            ||i.modifiers.command&&i.key_pressed(egui::Key::W)){return Ok(false)}
        if ui.input(|i|i.modifiers.command&&i.key_pressed(egui::Key::M)){ctx.send_viewport_cmd(Cmd::Minimized(true));}
        if ui.input(|i|i.modifiers.command&&i.key_pressed(egui::Key::Q)){super::extras::tray::quit(&ctx);return Ok(false)}
        ui.input(|i|{
            if i.viewport().minimized!=Some(true){
                prefs.maximized=i.viewport().maximized.unwrap_or(false);
                if !prefs.maximized&&let Some(r)=i.viewport().outer_rect{
                    prefs.normal=Some([r.left(),r.top(),r.width(),r.height()]);
                }
            }
        });
        if self.hwnd==0{
            self.hwnd=window::thread_window(parent,0,&self.title);
            if self.hwnd==0{ctx.request_repaint_after(Duration::from_millis(60));return Ok(true)}
        }
        let rect=ctx.content_rect();
        let top=Rect::from_min_size(rect.min,vec2(rect.width(),48.));
        let body=Rect::from_min_max(top.left_bottom(),rect.max);
        ui.painter().rect_filled(rect,0.,color("windowBg"));
        if let Some(raw)=self.requested.take(){
            if let Some(page)=&self.page{page.view.load_url(&raw)?;}
            else{self.page=Some(Page::new(self.hwnd,&ctx,body,&raw)?);}
            self.title=display(&raw).unwrap_or(raw);
            ctx.send_viewport_cmd(Cmd::Title(self.title.clone()));
            ctx.send_viewport_cmd(Cmd::Focus);
        }
        let Some(page)=&mut self.page else{return Ok(false)};
        if let Ok(url)=page.external.try_recv(){
            *external=Some(url);
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT,Cmd::Focus);
        }
        if let Ok(raw)=page.view.url()&&let Some(next)=display(&raw)&&next!=self.title{
            self.title=next;
            ctx.send_viewport_cmd(Cmd::Title(self.title.clone()));
        }
        let next=bounds(body,&ctx);
        if page.bounds!=next{page.view.set_bounds(next)?;page.bounds=next;}
        let current=prefs.zoom(&ctx);
        let command=egui::Modifiers::COMMAND;
        ui.input_mut(|i|{
            if i.consume_key(command,egui::Key::Num0){prefs.zoom=0;}
            else if i.consume_key(command,egui::Key::Minus){prefs.zoom=current.saturating_sub(10).max(25);}
            else if i.consume_key(command,egui::Key::Plus)||i.consume_key(command,egui::Key::Equals){prefs.zoom=(current+10).min(400);}
        });
        let zoom=prefs.zoom(&ctx);
        if page.zoom!=zoom{page.view.zoom(f64::from(zoom)/100.)?;page.zoom=zoom;}
        let mask=super::assets::load_adaptive_mask(&ctx,"iv-history",[
            include_bytes!("../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_button_back.png"),
            include_bytes!("../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_button_back@2x.png"),
            include_bytes!("../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_button_back@3x.png")]);
        for (forward,x,width,enabled) in [(false,0.,60.,page.view.can_go_back().unwrap_or(false)),(true,60.,48.,page.view.can_go_forward().unwrap_or(false))]{
            let r=Rect::from_min_size(top.min+vec2(x,0.),vec2(width,48.));
            let hit=ui.interact(r,ui.scope_id().with(forward),if enabled{Sense::click()}else{Sense::hover()});
            if enabled&&hit.hovered(){
                ui.painter().circle_filled(r.center(),18.,color("windowBgOver"));
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if enabled&&hit.clicked(){if forward{page.view.go_forward()?;}else{page.view.go_back()?;}}
            let uv=if forward{Rect{min:pos2(1.,0.),max:pos2(0.,1.)}}else{Rect::from_min_max(Pos2::ZERO,pos2(1.,1.))};
            ui.painter().image(mask.id(),Rect::from_center_size(r.center(),Vec2::splat(16.)),uv,
                color(if enabled{"windowBoldFg"}else{"menuIconFg"}));
        }
        let label=Rect::from_min_max(top.min+vec2(108.,12.),top.right_top()+vec2(0.,38.));
        ui.put(label,egui::Label::new(egui::RichText::new(&self.title).font(semibold(16.)).color(color("boxTitleFg"))).truncate().selectable(true));
        Ok(true)
    }
}

pub(crate) fn show(root:&egui::Ui,app:&mut App){
    if app.ayu.streamer_mode||app.signing_out||app.accounts.session_ended {app.tonsite.close();return}
    let Some(parent)=app.store_settings.window.filter(|&h|h!=0)else{return};
    let window=&mut app.tonsite;
    if window.page.is_none()&&window.requested.is_none(){return}
    let prefs=&mut app.settings.iv;
    let old=*prefs;
    let initial=*window.initial.get_or_insert_with(||{
        let work=super::media_view::work_area(parent,root.ctx().pixels_per_point()).unwrap_or(root.ctx().content_rect());
        prefs.initial(work,root.input(|i|i.viewport().outer_rect).map_or(work.center(),|r|r.center()))
    });
    if window.title.is_empty(){window.title=crate::telegram::settings_security::labels::tr("lng_iv_window_title","Быстрый просмотр").to_string();}
    let builder=egui::ViewportBuilder::default().with_title(window.title.clone()).with_resizable(true)
        .with_min_inner_size(MIN).with_inner_size(initial.size()).with_position(initial.min)
        .with_taskbar(true).with_maximized(prefs.maximized);
    let mut external=None;
    let result=root.ctx().show_viewport_immediate(egui::ViewportId::from_hash_of(("tonsite",app.account.id)),builder,|ui,class|{
        if class==egui::ViewportClass::EmbeddedWindow{anyhow::bail!("Недоступен просмотр веб-страниц")}
        window.frame(ui,parent,prefs,&mut external)
    });
    if let Some(url)=external&&app.extras.confirm_url.is_none(){app.extras.confirm_url=Some(url);root.ctx().request_repaint();}
    if *prefs!=old{app.settings_save_after=Some(Instant::now()+Duration::from_millis(500));}
    if !matches!(result,Ok(true)){
        if let Err(e)=result{app.status_notice=Some((e.to_string(),Instant::now()));}
        window.close();
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn roundtrips_international_names_and_escapes_dashes_before_dots(){
        for url in ["tonsite://hello-world.ton/abc?q=1#hello","tonsite://пример.ton/p","tonsite://a-d.ton/"]{
            let route=gateway(url).unwrap();
            assert_eq!(display(&route).as_deref(),Some(url));
        }
        assert_eq!(gateway("tonsite://hello-world.ton").as_deref(),Some("https://hello-hworld-dton.magic.org/"));
    }
    #[test]
    fn external_hosts_and_credentials_cannot_become_gateway_origins(){
        for raw in ["tonsite://a@b.ton","tonsite://x.ton:80","tonsite://127.0.0.1","tonsite:///x","http://a.ton/","tonsite://%2f/path"]{
            assert!(gateway(raw).is_none(),"{raw}");
        }
        for raw in ["https://a.magic.org.evil/","https://magic.org/","http://a.magic.org/","https://x@a.magic.org/"]{
            assert!(!inside(&Url::parse(raw).unwrap()));
        }
    }
    #[test]
    fn opening_and_locking_a_site_never_persists_its_url(){
        let mut window=Window::default();
        assert!(window.open("tonsite://test.ton/"));
        assert!(window.page.is_none());
        window.close();
        assert!(window.requested.is_none());
        let area=Rect::from_min_size(Pos2::ZERO,vec2(1200.,1000.));
        assert_eq!(Preferences::default().initial(area,area.center()).size(),vec2(600.,800.));
    }
}
