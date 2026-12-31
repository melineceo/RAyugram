//! settings/sections/settings_local_passcode and boxes/auto_lock_box.
use super::*;
use crate::{security::{self, Grant,Task,Failure},ui::{
    appearance::{divider_text,toggle_source_row},
    passcode_lock::{message,select_all}, settings_privacy::editor::radio,
}};

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Step {
    #[default] Create, Check, Change, Manage,
}

#[derive(Default)]
pub(super) struct Flow {
    step:Step,
    grant:Option<Grant>,
    pending:Option<security::Pending>,
    first:Zeroizing<String>,
    repeat:Zeroizing<String>,
    error_at:Option<usize>,
    select:bool,
    disable:bool,
    timer:Option<Timer>,
}

enum Submission { Missing(usize), Different, Send(Task) }

impl Flow {
    fn validate(&self)->Submission{
        if self.step==Step::Check {
            return Submission::Send(Task::Check(self.first.clone()))
        }
        if self.first.is_empty(){return Submission::Missing(0);}
        if self.repeat.is_empty(){return Submission::Missing(1);}
        if self.first!=self.repeat{return Submission::Different;}
        Submission::Send(match self.grant{
            Some(grant)=>Task::Change(grant,self.first.clone()),
            None=>Task::Create(self.first.clone()),
        })
    }
}

impl State {
    pub(super) fn local_row(&mut self,ui:&mut egui::Ui,app:&RAyugramApp){
        let enabled=app.passcode.enabled();
        if source_settings_row(ui,icon!("lock"),tr("lng_settings_passcode_title","Код-пароль"),Some(if enabled{"Вкл."}else{"Выкл."}),true).clicked(){
            self.local_step(if enabled {Step::Check}else{Step::Create},None);
        }
    }

    fn local_step(&mut self,step:Step,grant:Option<Grant>){
        self.goto(Page::Local);
        self.local=Flow{step,grant,..Default::default()};
    }
    pub(super) fn local_back(&mut self) {
        if self.local.timer.take().is_some()||std::mem::take(&mut self.local.disable){return;}
        if self.local.step==Step::Change{
            self.local_step(Step::Manage,self.local.grant);
        }else{self.goto(Page::Root);}
    }

    pub(super) fn local_page(&mut self,ui:&mut egui::Ui,app:&mut RAyugramApp) {
        if let Some(rx)=self.local.pending.as_mut() {
            match rx.try_recv(){
                Err(oneshot::error::TryRecvError::Empty)=>{},
                reply=>{
                    self.local.pending=None;
                    match reply.unwrap_or(Err(Failure::Expired)) {
                        Ok(grant) if app.passcode.enabled()=>self.local_step(Step::Manage,Some(grant)),
                        Ok(_)=>{self.goto(Page::Root);app.show_settings=false;return;}
                        Err(f)=>{
                            if matches!(f,Failure::Expired){self.local_step(if app.passcode.enabled(){Step::Check}else{Step::Create},None);}
                            self.error=Some(message(f)); self.focus=true;
                            self.local.select=true; self.local.error_at=Some(0);
                        }
                    }
                }
            }
        }
        let busy=self.local.pending.is_some();
        if self.local.step==Step::Manage {
            self.local_manage(ui,app,busy);
            return;
        }
        let check=self.local.step==Step::Check;
        let create=self.local.step==Step::Create;
        let (title,submit)=match self.local.step {
            Step::Check=>(tr("lng_passcode_check_title","Введите код-пароль"),tr("lng_passcode_check_button","Далее")),
            Step::Create=>(tr("lng_passcode_create_title","Установить код-пароль"),tr("lng_passcode_create_button","Сохранить код-пароль")),
            _=>(tr("lng_passcode_change_title","Введите код-пароль"),tr("lng_passcode_change_button","Сохранить код-пароль")),
        };
        let description=format!("{}\n\n{}",about(),tr("lng_passcode_about2","Нажмите на него для блокировки приложения."));
        illustration(ui,&mut self.header,Art::LocalPasscode,title,&description);
        if busy{ui.disable();}
        let focus=take_focus(ui,&mut self.focus);
        let second=self.local.error_at==Some(1);
        let first=field(ui,if create{tr("lng_passcode_enter_first","Введите код-пароль")}else{tr("lng_passcode_enter","Введите Ваш код-пароль")},
            &mut self.local.first,true,focus&&!second,self.local.error_at==Some(0));
        let repeat=(!check).then(||field(ui,tr("lng_passcode_confirm_new","Повторите новый код-пароль"),
            &mut self.local.repeat,true,(focus&&second)||first.enter,second));
        if focus && std::mem::take(&mut self.local.select){
            if second && let Some(r)=&repeat {select_all(ui,r.response.id,&self.local.repeat);}
            else{select_all(ui,first.response.id,&self.local.first);}
        }
        if first.response.changed()||repeat.as_ref().is_some_and(|r|r.response.changed()){
            self.error=None;
            self.local.error_at=None;
        }
        error_text(ui,self.error.as_deref());
        ui.add_space(19.);
        let enter=if check{first.enter}else{!first.enter&&repeat.as_ref().is_some_and(|s|s.enter)};
        if !(done(ui,submit,busy)||enter)||busy{return;}
        match self.local.validate(){
            Submission::Missing(idx)=>{self.local.error_at=Some(idx);self.focus=true;}
            Submission::Different=>{
                self.error=Some(tr("lng_passcode_differ","Код-пароли не совпадают").into());
                self.local.error_at=Some(1);self.local.select=true;self.focus=true;
            }
            Submission::Send(task)=>{
                self.local.pending=Some(app.passcode.submit(ui.ctx(),task));
                self.error=None;
            }
        }
        ui.ctx().request_repaint();
    }

    fn local_manage(&mut self,ui:&mut egui::Ui,app:&RAyugramApp,busy:bool){
        let Some(grant)=self.local.grant else {self.goto(Page::Root);return;};
        ui.add_space(6.);
        if source_settings_row(ui,icon!("lock"),tr("lng_passcode_change","Изменить код-пароль"),None,!busy).clicked(){
            self.local_step(Step::Change,Some(grant)); return;
        }
        let seconds=app.passcode.timeout();
        let timer_label=if cfg!(windows){tr("lng_passcode_autolock_away","Автоблокировка при отсутствии")}else{tr("lng_passcode_autolock_inactive","Автоблокировка при бездействии")};
        if source_settings_row(ui,icon!("timer"),timer_label,Some(&duration(seconds)),!busy).clicked(){
            self.local.timer=Some(Timer::new(seconds));
        }
        ui.add_space(6.);
        divider_text(ui,&format!("{}\n\n{}",about(),tr("lng_passcode_about3","Если Вы забудете код-пароль, Вам придётся выйти из Telegram Desktop и войти снова.")));
        if app.passcode.hello_available(ui.ctx()) {
            let mut on=app.passcode.hello_enabled();
            ui.add_space(6.);
            if toggle_source_row(ui,icon!("passcode_winhello"),tr("lng_settings_use_winhello","Разблокировка через Windows Hello"),&mut on,!busy){
                self.local.pending=Some(app.passcode.submit(ui.ctx(),Task::SystemUnlock(grant,on)));
            }
            ui.add_space(6.);
            divider_text(ui,tr("lng_settings_use_winhello_about","При первом запуске программы потребуется ввести код-пароль."));
        }
        if self.error.is_some(){error_text(ui,self.error.as_deref());}
        let (r,hit)=ui.allocate_exact_size(vec2(ui.available_width(),52.),Sense::click());
        if hit.hovered(){ui.painter().rect_filled(r,0.,color("windowBgOver"));}
        ui.painter().text(r.center(),Align2::CENTER_CENTER,tr("lng_settings_passcode_disable","Отключить код-пароль"),semibold(14.),color("attentionButtonFg"));
        if !busy && hit.on_hover_cursor(egui::CursorIcon::PointingHand).clicked(){self.local.disable=true;}
    }

    pub(super) fn local_overlay(&mut self,root:&egui::Ui,app:&RAyugramApp)->bool{
        let Some(g)=self.local.grant else {return false;};
        if let Some(timer)=self.local.timer.as_mut() {
            if let Some(time)=timer.show(root) {
                self.local.timer=None;
                if let Some(seconds)=time && seconds!=app.passcode.timeout() {
                    self.local.pending=Some(app.passcode.submit(root.ctx(),Task::Timeout(g,seconds)));
                }
            }
            return true;
        }
        if self.local.disable {
            if let Some(yes)=crate::ui::extras::confirm(root,"disable-passcode",tr("lng_settings_passcode_disable_sure","Вы уверены, что хотите отключить код-пароль?"),tr("lng_settings_auto_night_disable","Отключить")){
                self.local.disable=false;
                if yes {self.local.pending=Some(app.passcode.submit(root.ctx(),Task::Disable(g)));}
            }
            return true;
        }
        false
    }
}

fn about()->&'static str{
    tr("lng_passcode_about1","Когда код-пароль включён, в списке чатов появляется значок замка.")
}

fn duration(seconds:u32)->String{
    let h=seconds/3600;
    let m=seconds%3600/60;
    if h!=0 && m!=0 {
        tr("lng_passcode_autolock_hours_minutes","{hours_count} ч {minutes_count} мин")
            .replace("{hours_count}",&h.to_string()).replace("{minutes_count}",&m.to_string())
    }else if h!=0{
        format!("{h} {}",chats::plural_ru(h as i32,"час","часа","часов"))
    }else{
        format!("{m} {}",chats::plural_ru(m as i32,"минута","минуты","минут"))
    }
}

const TIMES:[u32;4]=[60,300,3600,18000];
struct Timer{custom:bool,seconds:u32,hour:String,minute:String,error:bool}
impl Timer{
    fn new(seconds:u32)->Self{
        let custom=!TIMES.contains(&seconds);
        let (h,m)=if custom{(seconds/3600,seconds%3600/60)}else{(10,0)};
        Self{custom,seconds,hour:h.to_string(),minute:format!("{m:02}"),error:false}
    }
    fn time(&self)->Option<u32>{
        let h=self.hour.parse::<u32>().ok()?;
        let m=self.minute.parse::<u32>().ok()?;
        if h>=24 || m>=60 || (h==0 && m==0){return None;}
        Some(h*3600+m*60)
    }
    fn show(&mut self,root:&egui::Ui)->Option<Option<u32>>{
        let mut close=false;
        let mut chosen=None;
        let modal=join::dialog(root,"auto-lock").show(root.ctx(),|ui|{
            ui.set_width(256.);
            ui.spacing_mut().item_spacing.y=0.;
            let (title,_)=ui.allocate_exact_size(vec2(256.,48.),Sense::hover());
            join::heading(ui,title,tr("lng_passcode_autolock","Автоблокировка"));
            ui.add_space(4.);
            for time in TIMES{
                if radio(ui,&duration(time),!self.custom && self.seconds==time,38.){
                    chosen=Some(time);
                }
            }
            let at=ui.next_widget_position();
            let id=ui.scope_id().with("custom-auto-lock");
            let tapped=ui.allocate_ui_with_layout(vec2(55.,38.),egui::Layout::top_down(egui::Align::Min),|ui|{
                ui.set_width(55.);
                radio(ui,"",self.custom,38.)
            }).inner;
            let mut enter=false;
            for (i,part) in [&mut self.hour,&mut self.minute].into_iter().enumerate(){
                let r=Rect::from_min_size(at+vec2(57.+29.*i as f32,6.),vec2(23.,26.));
                let edit=ui.place(r,egui::TextEdit::singleline(part).id(id.with(i)).char_limit(2).desired_width(23.)
                    .font(FontId::proportional(14.)).margin(egui::Margin::ZERO).align(Align2::CENTER_CENTER).frame(egui::Frame::NONE));
                if tapped&&i==0 {edit.request_focus();}
                if edit.gained_focus()||tapped{self.custom=true;}
                if edit.changed(){
                    part.retain(|c|c.is_ascii_digit());self.error=false;
                    if i==0&&part.len()==2{ui.memory_mut(|m|m.request_focus(id.with(1usize)));}
                }
                enter|=edit.lost_focus()&&ui.input(|i|i.key_pressed(egui::Key::Enter));
                ui.painter().hline(r.x_range(),r.bottom(),(1.,color(if self.error{"attentionButtonFg"}else if edit.has_focus(){"activeLineFg"}else{"inputBorderFg"})));
            }
            ui.painter().text(at+vec2(83.,19.),Align2::CENTER_CENTER,":",FontId::proportional(14.),color("windowFg"));
            ui.add_space(8.);
            let (bar,_)=ui.allocate_exact_size(vec2(256.,54.),Sense::hover());
            close=enter||modal_footer_button(ui,bar,bar.right()-10.,"ОК",true).0;
        });
        if chosen.is_some(){return Some(chosen);}
        if close || modal.should_close(){
            if self.custom {
                if let Some(t)=self.time(){return Some(Some(t));}
                if close {self.error=true;return None;}
            }
            return Some(None);
        }
        None
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn timer_presets_custom_and_invalid_values(){
        for seconds in TIMES{assert!(!Timer::new(seconds).custom);}
        let mut t=Timer::new(3720);
        assert!(t.custom);
        assert_eq!(t.time(),Some(3720));
        for (h,m) in [("0","0"),("24","01"),("1","62"),("","40")]{
            t.hour=h.into(); t.minute=m.into();
            assert_eq!(t.time(),None);
        }
    }
    #[test]
    fn empty_and_different_inputs_stay_local(){
        let mut form=Flow::default();
        assert!(matches!(form.validate(),Submission::Missing(0)));
        form.first.push('a');
        assert!(matches!(form.validate(),Submission::Missing(1)));
        form.repeat.push('b');
        assert!(matches!(form.validate(),Submission::Different));
        form.repeat= form.first.clone();
        assert!(matches!(form.validate(),Submission::Send(Task::Create(_))));
    }
}
