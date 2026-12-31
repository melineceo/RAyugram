//! One notification icon per **window**, independent of the active Telegram
//! account. Shell and TrackPopupMenu may re-enter the window procedure. Only
//! pass a snapshot to them and dispatch the selected command in App::logic.
mod icon;
mod popup;

use crate::{app::RAyugramApp as App,config::DesktopPreferences,ui::app_icons::TrayImage};
use eframe::egui;
use raw_window_handle::{HasWindowHandle,RawWindowHandle};
use std::{cell::RefCell,time::{Duration,Instant}};
use windows_sys::Win32::{
    Foundation::*,
    UI::{Shell::*, WindowsAndMessaging::*,Input::KeyboardAndMouse::GetDoubleClickTime},
};

const CALLBACK: u32 = WM_APP + 0x47;
const SUBCLASS: usize = 0x415955;
const ICON: u32 = 0x4159;

#[derive(Default)]
pub(crate) struct Tray {
    window:isize,
    image:Option<TrayImage>,
    taskbar_icon:icon::TaskbarIcon,
    taskbar_hidden:bool,
    retry_at:Option<Instant>,
    dark:Option<bool>,
    side:u32,
    initial_visibility:bool,
}

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
struct Menu {
    session: Option<(i64,u64)>,
    notify:Option<bool>,
    ghost:Option<bool>,
    streamer:Option<bool>,
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
#[repr(usize)]
enum Command { Toggle=1, Notify, Ghost, Streamer, Quit }

impl Menu {
    fn new(app:&App,locked:bool)->Self{
        Self {
            session: Some((app.account.id, app.auth_generation)),
            notify:(!locked).then_some(app.settings.notifications.desktop),
            ghost: app.ayu.show_ghost_toggle_in_tray.then(||app.ayu.ghost_profile(app.account.id as u64).is_ghost_mode_active()),
            streamer:app.ayu.show_streamer_toggle_in_tray.then_some(app.ayu.streamer_enabled()),
        }
    }

    fn rows(self,active:bool) -> Vec<(Command,&'static str)>{
        use Command::*;
        use crate::telegram::settings_security::labels::tr;
        let mut entries=vec![(Toggle,if active{tr("lng_minimize_to_tray","Свернуть в трей")}else{"Открыть RAyugram"})];
        if let Some(on)=self.notify {
            entries.push((Notify,if on{tr("lng_disable_notifications_from_tray","Отключить уведомления")}else{tr("lng_enable_notifications_from_tray","Включить уведомления")}));
        }
        if let Some(on)=self.ghost {
            entries.push((Ghost,if on{"Отключить режим призрака"}else{"Включить режим призрака"}));
        }
        if let Some(on)=self.streamer {
            entries.push((Streamer,if on{"Отключить режим стримера"}else{"Включить режим стримера"}));
        }
        entries.push((Quit,"Закрыть RAyugram"));
        entries
    }
}

#[derive(Default)]
struct Dispatcher {
    ctx:Option<egui::Context>,
    menu:Menu,
    command:Option<(Command,Menu)>,
    media_key: Option<(&'static str, Menu)>,
    family:String,
    zoom:f32,
    last_click:Option<Instant>,
    last_deactivated:Option<Instant>,
    created:u32,
    button_created:u32,
    rebuild:bool,
    appearance_changed:bool,
    refresh_button:bool,
}

thread_local! {static CURRENT:RefCell<Dispatcher>=RefCell::new(Dispatcher::default());}

fn want_quit()->egui::Id {egui::Id::unique("desktop-quit-command")}
pub(crate) fn quit(ctx:&egui::Context){
    ctx.data_mut(|d|d.insert_temp(want_quit(),true));
    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT,egui::ViewportCommand::Close);
}

#[derive(Debug,PartialEq,Eq)]
enum Close { Tray, Taskbar, Quit }
fn closing(p:&DesktopPreferences,has_icon:bool,quit:bool)->Close{
    if quit {Close::Quit}
    else if has_icon && p.mode.tray(){Close::Tray}
    else if p.close_to_taskbar {Close::Taskbar}
    else {Close::Quit}
}

impl Drop for Tray {
    fn drop(&mut self) {
        if self.window==0{return;}
        let hwnd=self.window as HWND;
        popup::dismiss();
        if self.image.is_some(){icon::remove(hwnd);}
        self.taskbar_icon.clear(hwnd);
        unsafe{
            RemoveWindowSubclass(hwnd,Some(callback),SUBCLASS);
        }
        CURRENT.with(|s| *s.borrow_mut()=Dispatcher::default());
    }
}

impl Tray {
    pub(crate) fn update(&mut self,instance:&mut crate::desktop::Instance,ctx:&egui::Context,frame:&eframe::Frame,mut app:Option<&mut App>,locked:bool,cold:&DesktopPreferences){
        let Some(RawWindowHandle::Win32(handle))=frame.window_handle().ok().map(|h|h.as_raw()) else{return};
        let id=handle.hwnd.get();
        let hwnd=id as HWND;
        if self.window!=id {
            *self=Self::default();
            if unsafe{SetWindowSubclass(hwnd,Some(callback),SUBCLASS,0)}==0{return;}
            self.window=id;
            let created=unsafe{RegisterWindowMessageW(windows_sys::w!("TaskbarCreated"))};
            let button_created=unsafe{RegisterWindowMessageW(windows_sys::w!("TaskbarButtonCreated"))};
            CURRENT.with(|s|*s.borrow_mut()=Dispatcher{ctx:Some(ctx.clone()),created,button_created,appearance_changed:true,..Default::default()});
        }

        instance.attach(id);
        let media_key=CURRENT.with(|s|s.borrow_mut().media_key.take());
        if !locked && let Some(app)=app.as_deref_mut()
            && let Some((key,when))=media_key
            && when==Menu::new(app,locked) {
            crate::ui::shortcuts::native_button(app,key);
        }
        let (command,reset,recolor,button)=CURRENT.with(|s|{
            let mut d=s.borrow_mut();
            (d.command.take(),std::mem::take(&mut d.rebuild),std::mem::take(&mut d.appearance_changed),std::mem::take(&mut d.refresh_button))
        });
        if reset {
            // Explorer has discarded the previous icon. Do not hide anything
            // until its replacement is known to exist.
            self.image=None;
            self.retry_at=None;
        }
        if reset||recolor {
            self.dark=icon::dark_taskbar();
            self.side=icon::side();
        }

        let menu=app.as_deref().map(|app|Menu::new(app,locked)).unwrap_or_default();
        // The account can lock or switch between a shell event and the next UI tick.
        let command=command.filter(|(_,snapshot)|*snapshot==menu).map(|(command,_)|command);
        if command==Some(Command::Quit){quit(ctx);}
        if let Some(app)=app.as_deref_mut() {
            let menu=Menu::new(app,locked);
            match command {
                Some(Command::Ghost)=>if let Some(active)=menu.ghost {app.set_ghost_mode(!active);},
                Some(Command::Streamer)=>if let Some(active)=menu.streamer {app.set_streamer_mode(!active);},
                Some(Command::Notify) if !locked=>{
                    let prefs=&mut app.settings.notifications;
                    prefs.tray_toggle();
                    if !prefs.desktop{
                        ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Reset));
                    }
                    app.settings_save_after=Some(Instant::now());
                }
                _=>()
            }
        }
        let menu=app.as_deref().map(|app|Menu::new(app,locked)).unwrap_or_default();
        let family=app.as_deref().map_or("",|app|app.settings.font_family.as_str());
        let zoom=ctx.zoom_factor();
        let invalidate=CURRENT.with(|s|{
            let mut d=s.borrow_mut();
            let outdated=d.menu!=menu || d.family!=family || d.zoom!=zoom;
            d.menu=menu;
            d.zoom=zoom;
            if d.family!=family {family.clone_into(&mut d.family);}
            outdated
        });
        if invalidate || reset || recolor {popup::dismiss();}

        let prefs=app.as_deref().map(|app|&app.settings.desktop).unwrap_or(cold);
        let now=Instant::now();
        let (unread,muted)=app.as_deref().filter(|_|!locked).map(App::window_badge).unwrap_or_default();
        let name=app.as_deref().map(|app|app.ayu.app_icon.as_str()).unwrap_or("default");
        if !prefs.mode.tray(){
            if self.image.take().is_some(){
                if unsafe{IsWindowVisible(hwnd)}==0 {show(hwnd);}
                icon::remove(hwnd);
            }
            self.retry_at=None;
        }else if self.retry_at.is_none_or(|at|at<=now){
            let image=TrayImage::new(name,self.side,self.dark.filter(|_|prefs.monochrome),unread,muted);
            if self.image!=Some(image) {
                if icon::set(hwnd,image,self.image.is_some()) {
                    self.image=Some(image);
                    self.retry_at=None;
                }else{
                    self.image=None;
                    self.retry_at=Some(now+Duration::from_secs(2));
                    if unsafe{IsWindowVisible(hwnd)}==0 {show(hwnd);}
                }
            }
        }
        if let Some(at)=self.retry_at{ctx.request_repaint_after(at.saturating_duration_since(now));}
        let hide_taskbar=!prefs.mode.taskbar() && self.image.is_some();
        if (hide_taskbar!=self.taskbar_hidden || (hide_taskbar&&(button||reset))) && icon::taskbar(hwnd,!hide_taskbar){
            self.taskbar_hidden=hide_taskbar;
        }
        self.taskbar_icon.update(hwnd,name,unread,muted,reset || button || recolor);

        // eframe shows the window on first present. Apply the launch mode
        // once, after that present, so it cannot undo a successful hide.
        if !self.initial_visibility {
            if ctx.cumulative_frame_nr()==0{ctx.request_repaint();}
            else{
                self.initial_visibility=true;
                if start_hidden(prefs,instance.autostart,locked){
                    if self.image.is_some(){unsafe{ShowWindow(hwnd,SW_HIDE);}}
                    else{ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));}
                }
            }
        }

        if ctx.input(|i|i.viewport().close_requested()) {
            let exiting=ctx.data(|d|d.get_temp::<bool>(want_quit())).unwrap_or_default();
            match closing(prefs,self.image.is_some(),exiting) {
                Close::Quit=>return,
                Close::Tray=>{
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    unsafe {ShowWindow(hwnd,SW_HIDE);}
                }
                Close::Taskbar=>{
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
            }
        }else if hide_taskbar&&unsafe{IsWindowVisible(hwnd)!=0 && IsIconic(hwnd)!=0}{
            unsafe {ShowWindow(hwnd,SW_HIDE);}
        }
    }
}

fn start_hidden(p:&DesktopPreferences,autostart:bool,locked:bool)->bool{
    autostart && p.autostart && p.start_minimized && !locked
}

fn show(hwnd:HWND) {
    unsafe {
        if IsIconic(hwnd)!=0{ShowWindow(hwnd,SW_RESTORE);}
        else if IsWindowVisible(hwnd)==0 {ShowWindow(hwnd,SW_SHOW);}
        SetForegroundWindow(hwnd);
    }
}

fn toggle(hwnd:HWND,active:bool) {
    if active {unsafe{ShowWindow(hwnd,SW_HIDE);}}
    else {show(hwnd);}
}

fn dispatch(hwnd:HWND,active:bool,action:Command,snapshot:Menu){
    let ctx=CURRENT.with(|s|{
        let mut d=s.borrow_mut();
        if snapshot!=d.menu{return None;}
        if action!=Command::Toggle{d.command=Some((action,snapshot));}
        d.ctx.clone()
    });
    if let Some(ctx)=ctx {
        if action==Command::Toggle { toggle(hwnd,active); }
        ctx.request_repaint();
    }
}

fn fallback_popup(hwnd:HWND,active:bool,menu:Menu)->Option<Command>{
    let rows=menu.rows(active);
    unsafe{
        let m=CreatePopupMenu();
        if m.is_null(){return None;}
        for (id,label) in &rows {
            let text:Vec<_>=label.encode_utf16().chain([0]).collect();
            AppendMenuW(m,MF_STRING,*id as usize,text.as_ptr());
        }
        let mut point=POINT::default();
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        let result=TrackPopupMenu(m,TPM_RETURNCMD,point.x,point.y,0,hwnd,std::ptr::null());
        DestroyMenu(m);
        PostMessageW(hwnd,WM_NULL,0,0);
        rows.into_iter().find_map(|(id,_)|(result==id as i32).then_some(id))
    }
}

unsafe extern "system" fn callback(hwnd:HWND,msg:u32,w:WPARAM,l:LPARAM,_:usize,_:usize)->LRESULT{
    unsafe{
        if msg==crate::desktop::ACTIVATE{
            show(hwnd);
            if let Some(ctx)=CURRENT.with(|s|s.borrow().ctx.clone()){ctx.request_repaint();}
            return 0;
        }
        if msg==WM_APPCOMMAND && GetForegroundWindow()==hwnd {
            // GET_APPCOMMAND_LPARAM, APPCOMMAND_MEDIA_PLAY / MEDIA_PAUSE.
            let name = match ((l as u32)>>16)&0xfff {
                46 => Some("Media Play"), 47 => Some("Media Pause"), _ => None
            };
            if let Some(name)=name && let Some(ctx)=CURRENT.with(|cell|{
                let mut d=cell.try_borrow_mut().ok()?;
                d.menu.notify?;
                d.media_key=Some((name,d.menu));
                d.ctx.clone()
            }) {
                ctx.request_repaint();
                return 1;
            }
        }
        if msg==CALLBACK && w==ICON as usize {
            let active=IsWindowVisible(hwnd)!=0 && IsIconic(hwnd)==0 && (
                GetForegroundWindow()==hwnd || CURRENT.with(|s|s.borrow().last_deactivated.is_some_and(|at|at.elapsed()<Duration::from_millis(500)))
            );
            let menu=CURRENT.with(|s|s.borrow().menu);
            let action=match l as u32 {
                WM_LBUTTONUP=>{
                    let delay=Duration::from_millis(u64::from(GetDoubleClickTime()));
                    CURRENT.with(|s|{
                        let mut d=s.borrow_mut();
                        if d.last_click.is_some_and(|at|at.elapsed()<delay){return None;}
                        d.last_click=Some(Instant::now());
                        Some(Command::Toggle)
                    })
                }
                WM_RBUTTONUP|WM_CONTEXTMENU=>{
                    if popup::open(hwnd,active,menu){None}
                    else {fallback_popup(hwnd,active,menu)}
                },
                _=>None
            };
            if let Some(action)=action {
                popup::dismiss();
                dispatch(hwnd,active,action,menu);
            }
            return 0;
        }

        if msg==WM_ACTIVATE && (w & 65535)==WA_INACTIVE as usize {
            CURRENT.with(|s|s.borrow_mut().last_deactivated=Some(Instant::now()));
        }
        if msg>=0xc000 || matches!(msg,WM_SYSCOLORCHANGE|WM_SETTINGCHANGE|WM_THEMECHANGED|WM_DPICHANGED|WM_SHOWWINDOW) {
            let wake=CURRENT.with(|s|{
                let mut d=s.borrow_mut();
                if msg==d.created{d.rebuild=true;}
                else if msg==d.button_created||msg==WM_SHOWWINDOW {d.refresh_button=true;}
                else if msg<0xc000 {d.appearance_changed=true;}
                else{return None;}
                d.ctx.clone()
            });
            if let Some(ctx)=wake{ctx.request_repaint();}
        }
        DefSubclassProc(hwnd,msg,w,l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::WorkMode::*;
    #[test]
    fn only_explicit_unlocked_autostart_can_start_hidden(){
        let mut p=DesktopPreferences::default();
        for start in [false,true]{for minimized in [false,true]{
            p.autostart=start;
            p.start_minimized=minimized;
            for locked in [false,true]{
                assert!(!start_hidden(&p,false,locked));
                assert_eq!(start_hidden(&p,true,locked),start&&minimized&&!locked);
            }
        }}
    }
    #[test]
    fn modes_keep_a_way_to_restore_and_quit(){
        for mode in [WindowOnly,TrayOnly,WindowAndTray]{
            for on in [true,false]{
                let a=mode.with_tray(on);
                let b=mode.with_taskbar(on);
                assert_eq!(a.tray(),on);
                assert_eq!(b.taskbar(),on);
                assert!(a.tray()||a.taskbar());
                assert!(b.tray()||b.taskbar());
                let p=DesktopPreferences{mode,close_to_taskbar:on,..Default::default()};
                assert_eq!(closing(&p,true,true),Close::Quit);
                assert_eq!(closing(&p,true,false),if mode.tray(){Close::Tray}else if on{Close::Taskbar}else{Close::Quit});
                assert_ne!(closing(&p,false,false),Close::Tray);
                let parsed:DesktopPreferences=serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
                assert_eq!(parsed,p);
            }
        }
    }
    #[test]
    fn menu_order_and_lock_do_not_depend_on_optional_toggles(){
        use Command::*;
        let ctx=egui::Context::default();
        let mut app=App::isolated(&ctx);
        for locked in [false,true]{
            for ghost in [false,true]{
                for streamer in [false,true]{
                    app.ayu.show_ghost_toggle_in_tray=ghost;
                    app.ayu.show_streamer_toggle_in_tray=streamer;
                    let menu=Menu::new(&app,locked);
                    let mut expected=vec![Toggle];
                    if !locked{expected.push(Notify);}
                    if ghost{expected.push(Ghost);}
                    if streamer{expected.push(Streamer);}
                    expected.push(Quit);
                    assert_eq!(menu.rows(true).iter().map(|r|r.0).collect::<Vec<_>>(),expected);
                    assert_ne!(menu.rows(true)[0].1,menu.rows(false)[0].1);
                }
            }
        }
        let mut output=ctx.run_ui(Default::default(),|ui|quit(ui.ctx()));
        output.textures_delta.clear();
        assert_eq!(ctx.data(|d|d.get_temp::<bool>(want_quit())),Some(true));
        assert!(output.viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::Close));
    }
    #[test]
    fn monochrome_uses_a_dot_color_preserves_small_counter(){
        let image=|dark,count|TrayImage::new("default",32,dark,count,false).pixels();
        let light=image(Some(false),0);
        let dark=image(Some(true),0);
        assert!(dark.pixels().iter().any(|p|p.red()==255));
        assert!(light.pixels().iter().all(|p|p.red()==0&&p.alpha()<=228));
        assert_ne!(dark.data(),image(Some(true),1).data());
        assert_eq!(image(Some(true),1).data(),image(Some(true),11).data());
        assert_ne!(image(None,1).data(),image(None,11).data());
        assert_eq!(image(None,108).data(),image(None,9818).data());
    }
}
