use super::{Domain, AppPaths, RAyugramApp, Screen, ui};
use crate::security::{Lock, Task};
use anyhow::Result;
use eframe::egui;
use std::time::{Instant,Duration};

/// Do not construct a Telegram worker, load previews, or open the local
/// history database until a cold start has successfully been unlocked.
pub(crate) struct Application {
    base: AppPaths,
    lock: Lock,
    domain: Option<Domain>,
    screen: ui::passcode_lock::Screen,
    covered: bool,
    signing_out: bool,
    #[cfg(windows)]
    tray:ui::extras::tray::Tray,
    #[cfg(windows)]
    restore:super::restore::Restore,
    #[cfg(windows)]
    instance:crate::desktop::Instance,
    #[cfg(windows)]
    cold_desktop:crate::config::DesktopPreferences,
    #[cfg(windows)]
    wheel_speed: Option<f32>,
    #[cfg(windows)]
    capture:ui::window::capture::Capture,
}

fn cover(app: &mut RAyugramApp) {
    ui::media_view::close(app);
    #[cfg(windows)] app.tonsite.close();
    app.connection_ui=None;
    ui::stories::close(app);
    #[cfg(windows)] app.autoplay.clear();
    ui::calls::lock(app);
    app.media_settings.leave();
    app.privacy_overview.leave();
    app.privacy.leave();
    app.voice.cleanup(None,false);
    app.voice.stop_notes();
    app.extras.lock();
    app.alerts=Default::default();
    ui::settings_store::close(app,app.settings_page);
    app.show_settings=false;
    app.show_menu=false;
    app.show_logout=false;
    app.accounts.request=None;
    app.context.memory_mut(|memory|{
        if let Some(focus)=memory.focused(){memory.surrender_focus(focus);}
    });
    egui::Popup::close_all(&app.context);
}

impl Application {
    pub(crate) fn new(ctx:&egui::Context,#[cfg(windows)] instance:crate::desktop::Instance)->Result<Self>{
        let base=AppPaths::discover()?;
        let lock=Lock::load(Some(base.session.clone()))?;
        let covered=lock.locked();
        #[cfg(windows)]
        let mut cold_desktop=crate::config::DesktopPreferences::default();
        let domain=if covered {
            ui::install_theme(ctx);
            if let Ok(settings)=base.load_settings(){
                #[cfg(windows)]
                {cold_desktop=settings.desktop;}
                let scale=ui::scale::effective(ctx,settings.interface_scale_percent);
                ctx.set_zoom_factor(f32::from(scale)/100.);
                settings.embedded_theme.select_with_accent(ctx,settings.theme_accents[settings.embedded_theme as usize]);
            }
            None
        }else{Some(Domain::new(ctx,base.clone(),lock.clone()))};
        Ok(Self{base,lock,domain,covered,signing_out:false,screen:Default::default(),
            #[cfg(windows)] tray:Default::default(),
            #[cfg(windows)] restore:Default::default(),
            #[cfg(windows)] instance,
            #[cfg(windows)] cold_desktop,
            #[cfg(windows)] wheel_speed: None,
            #[cfg(windows)] capture:ui::window::capture::Capture::install(ctx),
        })
    }
    fn conceal(&mut self,ctx:&egui::Context){
        self.covered=true;
        self.screen=Default::default();
        if let Some(domain)=self.domain.as_mut(){
            cover(&mut domain.current);
            for other in domain.background.values_mut(){cover(other);}
            ui::app_icons::update_window(ctx,&domain.current.ayu.app_icon,0,false);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Title("RAyugram".into()));
        ctx.data_mut(|d|d.remove::<String>(egui::Id::unique("native-main-window-title")));
        ctx.request_repaint();
    }

    fn logout(&mut self,ctx:&egui::Context){
        self.signing_out=true;
        #[cfg(windows)]
        self.instance.discard();
        if let Some(d)=&mut self.domain {
            for app in std::iter::once(d.current.as_mut()).chain(d.background.values_mut().map(Box::as_mut)){
                if app.screen==Screen::Main && !app.accounts.session_ended {
                    app.global_error=None;
                    app.sign_out();
                }
            }
        }
        ctx.request_repaint();
    }
    fn poll_logout(&mut self,ctx:&egui::Context){
        if let Some(d)=&self.domain {
            let mut waiting=false;
            for app in std::iter::once(d.current.as_ref()).chain(d.background.values().map(Box::as_ref)) {
                if app.signing_out && !app.accounts.session_ended && app.global_error.is_none() {
                    waiting=true;
                } else if app.screen==Screen::Main && !app.accounts.session_ended {
                    self.signing_out=false;
                    self.screen.error=Some("Не удалось выйти из Telegram".into());
                    return;
                }
            }
            if waiting {ctx.request_repaint_after(Duration::from_millis(80));return;}
        }
        self.domain=None;
        self.signing_out=false;
        self.screen.pending=Some(self.lock.submit(ctx,Task::Forget));
    }
}

impl eframe::App for Application {
    // eframe invokes raw_input_hook only on the app passed to run_native.
    // The per-account logic is called later, after egui processes the wheel.
    #[cfg(windows)]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        ui::scroll::restore_wheel_speed(ctx, &mut self.wheel_speed);
        if !self.lock.locked() && !self.covered && raw.viewport_id == egui::ViewportId::ROOT
            && self.domain.as_ref().is_some_and(|domain| domain.current.screen == Screen::Main || domain.current.show_settings)
        {
            self.wheel_speed = ui::scroll::system_wheel(ctx, &mut raw.events);
        }
    }

    fn clear_color(&self,_:&egui::Visuals)->[f32;4]{[0.;4]}
    fn logic(&mut self,ctx:&egui::Context,frame:&mut eframe::Frame){
        #[cfg(windows)]
        ui::scroll::restore_wheel_speed(ctx, &mut self.wheel_speed);
        let lock_requested=self.domain.as_ref().is_some_and(|d|ui::shortcuts::window_shortcuts(ctx,&d.current));
        if self.lock.enabled() && !self.lock.locked(){
            let available=self.domain.as_ref().is_some_and(|d|d.current.screen==Screen::Main || !d.index.entries.is_empty());
            if lock_requested{
                self.lock.lock_now();
            }
            let now=Instant::now();
            if let Some(delay)=self.lock.tick(now,Lock::last_input(now,ctx),available){
                ctx.request_repaint_after(delay);
            }
        }
        #[cfg(windows)]
        self.tray.update(&mut self.instance,ctx,frame,self.domain.as_mut().map(|d|d.current.as_mut()),self.lock.locked(),&self.cold_desktop);
        #[cfg(windows)]
        if let Some(d)=&mut self.domain {self.capture.sync(frame,&mut d.current.ayu,ctx);}
        if self.lock.locked() {
            if !self.covered{self.conceal(ctx);}
            // Keep the sessions in sync, but never treat a chat as visible
            // and do not run navigation, QR or account switching while covered.
            if let Some(d)=&mut self.domain {
                d.update_presence(ctx,false);
                for app in std::iter::once(d.current.as_mut()).chain(d.background.values_mut().map(Box::as_mut)){
                    let deadline=Instant::now()+Duration::from_millis(2);
                    for _ in 0..32 {
                        let Ok(event)=app.event_receiver.try_recv() else {break;};
                        app.handle_session_event(event,false);
                        if Instant::now()>=deadline {break;}
                    }
                    if !app.event_receiver.is_empty(){ctx.request_repaint();}
                }
            }
            if self.signing_out{self.poll_logout(ctx);}
            return;
        }
        if self.covered {
            self.covered=false;
            self.screen=Default::default();
            ctx.request_repaint();
        }
        let d=self.domain.get_or_insert_with(||Domain::new(ctx,self.base.clone(),self.lock.clone()));
        #[cfg(windows)]
        self.capture.sync(frame,&mut d.current.ayu,ctx);
        d.logic(ctx,frame);
        #[cfg(windows)]
        {
            let app=&mut d.current;
            self.restore.tick(&self.base,ctx,frame,d.slot,app);
            if app.accounts.session_ended||app.signing_out {self.instance.discard();}
            else if app.screen==Screen::Main && app.account.id>0 && !app.forwarding.selecting()
                && !app.attachments.active() && !app.ayu.streamer_enabled()
                && ctx.memory(|m|m.top_modal_layer().is_none()) && !egui::Popup::is_any_open(ctx) {
                while let Some(request)=self.instance.next(){
                    use crate::desktop::Activation;
                    match request{
                        Activation::Show=>continue,
                        Activation::Files(paths)=>ui::forwarding::offer_files(app,paths),
                        Activation::Url(raw)=>ui::open_protocol(app,&raw),
                        Activation::ImportAyuHistory=>app.offer_ayu_history(frame),
                    }
                    ctx.request_repaint();
                    break;
                }
            }
        }
    }
    fn ui(&mut self,root:&mut egui::Ui,frame:&mut eframe::Frame){
        if !self.covered && !self.lock.locked()
            && let Some(d)=&mut self.domain {
            d.ui(root,frame);
            #[cfg(windows)]
            self.capture.sync(frame,&mut d.current.ayu,root.ctx());
            return;
        }
        if !self.covered {self.conceal(root.ctx());}
        #[cfg(windows)] ui::window::show_caption(root,frame,self.domain.as_ref().is_some_and(|d|d.current.settings.window_title.native_frame));
        if self.screen.show(root,frame,&self.lock,self.signing_out) {
            self.logout(root.ctx());
        }
    }
}
