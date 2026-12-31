//! The locked window intentionally owns no account or profile data.
use super::{appearance::source_texture, paint_icon, theme::{color,semibold}};
use crate::{security::{Grant,Lock,Failure,Pending,Task},telegram::settings_security::labels::tr};
use eframe::egui::{self,Align2,FontId,Rect,Sense,vec2};
use tokio::sync::oneshot;
use zeroize::{Zeroizing,Zeroize};

pub(crate) fn message(f:Failure)->String{
    match f {
        Failure::Wrong=>tr("lng_passcode_wrong","Неверный код-пароль").into(),
        Failure::Same=>tr("lng_passcode_is_same","Новый код-пароль совпадает со старым.").into(),
        Failure::Wait=>tr("lng_flood_error","Слишком много попыток. Повторите позже.").into(),
        Failure::Expired=>"Для продолжения снова введите код-пароль.".into(),
        Failure::Storage(e)=>{tracing::warn!("Local passcode operation failed: {e}");"Не удалось обработать код-пароль. Проверьте доступ к файлам.".into()}
    }
}

#[derive(Default)]
pub(crate) struct Screen {
    code:Zeroizing<String>,
    pub(crate) pending:Option<Pending>,
    pub(crate) error:Option<String>,
    logout:bool,
    active:bool,
    select:bool,
    hello:Option<(Grant,oneshot::Receiver<bool>)>,
    suggested:bool,
}

#[cfg(windows)]
fn handle(frame:&eframe::Frame)->Option<usize>{
    use raw_window_handle::{HasWindowHandle,RawWindowHandle};
    if let RawWindowHandle::Win32(h)=frame.window_handle().ok()?.as_raw(){Some(h.hwnd.get() as usize)}else{None}
}
#[cfg(not(windows))]
fn handle(_:&eframe::Frame)->Option<usize>{None}

pub(crate) fn select_all(ui:&egui::Ui,id:egui::Id,value:&str){
    use egui::text::{CCursorRange,CCursor};
    if let Some(mut state)=egui::TextEdit::load_state(ui.ctx(),id){
        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0),CCursor::new(value.chars().count()))));
        state.store(ui.ctx(),id);
    }
}

impl Screen {
    fn poll(&mut self,lock:&Lock) {
        if let Some(rx)=self.pending.as_mut(){
            match rx.try_recv(){
                Err(oneshot::error::TryRecvError::Empty)=>{},
                response=>{
                    self.pending=None;
                    if let Err(f)=response.unwrap_or(Err(Failure::Expired)){
                        self.error=Some(message(f));
                        self.select=true;
                        self.active=false;
                    }
                }
            }
        }
        if let Some((g,rx))=&mut self.hello{
            match rx.try_recv(){
                Err(oneshot::error::TryRecvError::Empty)=>{},
                result=>{
                    if result==Ok(true){lock.system_verified(*g);}
                    self.hello=None;
                    self.active=false;
                }
            }
        }
    }

    pub(crate) fn show(&mut self,root:&mut egui::Ui,frame:&eframe::Frame,lock:&Lock,logging_out:bool)->bool {
        self.poll(lock);
        if !lock.locked(){root.ctx().request_repaint();return false;}
        let busy=self.pending.is_some()||self.hello.is_some()||logging_out;
        let hello=lock.hello_enabled()&&lock.hello_available(root.ctx());
        let challenge=hello.then(||lock.system_challenge()).flatten();
        let window=handle(frame);
        let mut suggest=false;
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(color("windowBg"))).show(root,|ui|{
            let body=ui.max_rect();
            let rect=Rect::from_min_size(body.center_top()+vec2(-112.5, (body.height()/3.).floor()),vec2(225.,61.));
            let id=ui.scope_id().with("unlock");
            if !self.active&&!self.logout&&!busy{
                ui.memory_mut(|m|m.request_focus(id));self.active=true;
            }
            let before=ui.memory(|m|m.has_focus(id));
            let edit=Rect::from_min_max(rect.min+vec2(1.,22.),rect.max-vec2(if challenge.is_some(){34.}else{1.},4.));
            let response=ui.place(edit,egui::TextEdit::singleline(&mut *self.code)
                .password(true).id(id).char_limit(256).margin(egui::Margin::ZERO)
                .align(Align2::LEFT_CENTER).font(FontId::proportional(16.)).text_color(color("windowFg"))
                .frame(egui::Frame::NONE).desired_width(edit.width()).interactive(!busy&&!self.logout));
            if let Some(mut state)=egui::TextEdit::load_state(ui.ctx(),id){
                state.clear_undoer(); state.store(ui.ctx(),id);
            }
            if std::mem::take(&mut self.select){select_all(ui,id,&self.code);}
            if response.changed(){self.error=None;}
            let focus=response.has_focus();
            let float=focus||!self.code.is_empty();
            ui.painter().text(rect.left_top()+vec2(1.,if float{13.}else{39.}),Align2::LEFT_CENTER,
                tr("lng_passcode_ph","Код-пароль"),FontId::proportional(if float{13.}else{16.}),
                color(if self.error.is_some(){"attentionButtonFg"}else if focus{"windowActiveTextFg"}else{"placeholderFg"}));
            ui.painter().hline(rect.x_range(),rect.bottom()-1.,(if focus{2.}else{1.},
                color(if self.error.is_some(){"attentionButtonFg"}else if focus{"activeLineFg"}else{"inputBorderFg"})));
            if let Some(text)=self.error.as_ref(){
                let galley=ui.painter().layout(text.clone(),FontId::proportional(14.),color("boxTextFgError"),body.width()-44.);
                ui.painter().galley(rect.center_bottom()+vec2(0.,20.)-galley.size()*0.5,galley,color("boxTextFgError"));
            }
            if challenge.is_some()&&window.is_some(){
                let r=Rect::from_min_size(rect.right_bottom()-vec2(32.,36.),vec2(32.,36.));
                let icon=source_texture(ui,include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/passcode_winhello@2x.png"));
                let hit=ui.interact(r,id.with("hello"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                if hit.hovered(){ui.painter().circle_filled(r.center(),16.,color("lightButtonBgOver"));}
                paint_icon(ui.painter(),&icon,Rect::from_center_size(r.center(),vec2(24.,24.)),color("lightButtonFg"));
                suggest=hit.clicked()||(!self.suggested&&ui.input(|i|i.focused)&&self.code.is_empty());
            }
            let submit=Rect::from_min_size(rect.left_bottom()+vec2(0.,40.),vec2(225.,42.));
            let click=ui.interact(submit,id.with("submit"),if busy{Sense::hover()}else{Sense::click()});
            ui.painter().rect_filled(submit,6.,color(if click.hovered()&&!busy{"activeButtonBgOver"}else{"activeButtonBg"}));
            if busy{
                ui.put(submit,egui::Spinner::new().size(20.).color(color("activeButtonFg")));
            }else{
                ui.painter().text(submit.center(),Align2::CENTER_CENTER,tr("lng_passcode_submit","Войти"),semibold(14.),color("activeButtonFg"));
            }
            if !self.logout&&!busy&&(click.clicked()||((before||response.lost_focus())&&ui.input(|i|i.key_pressed(egui::Key::Enter)))){
                if self.code.is_empty(){self.error=Some(String::new());response.request_focus();}
                else {
                    self.pending=Some(lock.submit(ui.ctx(),Task::Unlock(self.code.clone())));
                    self.error=None;
                }
            }
            let area=ui.painter().text(submit.center_bottom()+vec2(0.,24.),Align2::CENTER_CENTER,tr("lng_passcode_logout","Выйти"),FontId::proportional(13.),color("windowActiveTextFg"));
            let out=ui.interact(area,id.with("logout"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if out.hovered(){ui.painter().hline(area.x_range(),area.bottom(),(1.,color("windowActiveTextFg")));}
            if out.clicked()&&!busy{self.logout=true;}
            if hello&&lock.cold(){
                ui.painter().text(area.center_bottom()+vec2(0.,12.),Align2::CENTER_TOP,tr("lng_passcode_winhello","Введите код-пароль, чтобы затем\nиспользовать Windows Hello."),FontId::proportional(13.),color("windowSubTextFg"));
            }
        });
        if self.logout {
            if let Some(confirm)=super::extras::confirm(root,"lock-logout",tr("lng_sure_logout","Вы действительно хотите выйти?"),tr("lng_passcode_logout","Выйти")){
                self.logout=false;self.active=false;
                if confirm {self.code.zeroize();return true;}
            }
        }else if !busy && self.pending.is_none() && suggest && let(Some(g),Some(hwnd))=(challenge,window){
            self.suggested=true;
            self.hello=Some((g,Lock::hello_request(root.ctx(),hwnd)));
        }
        false
    }
}
