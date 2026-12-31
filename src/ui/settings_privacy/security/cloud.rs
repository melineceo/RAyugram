//! settings/cloud_password. The server's flags select the entry point. Back from
//! Manage, a timeout, or closing the panel must discard the complete wizard.
use super::*;
use crate::ui::appearance::divider_text;
use Step::*;

const TIMEOUT:Duration=Duration::from_secs(10*60);

#[derive(Default,Debug,Clone,Copy,PartialEq,Eq)]
enum Step {
    #[default] Start,
    Check, Manage, New, Hint, Email, ConfirmEmail, Recover,
}

#[derive(Clone,Copy)]
pub(super) enum Confirm {Skip, Disable, Abort, Reset, CancelReset, RemoveAfterRecovery,Passport}

#[derive(Default)]
pub(super) struct Flow {
    step:Step,
    current:Zeroizing<String>,
    new:Zeroizing<String>,
    repeat:Zeroizing<String>,
    hint:Zeroizing<String>,
    recovery:Zeroizing<String>,
    code:Zeroizing<String>,
    email:Zeroizing<String>,
    pattern:String,
    email_only:bool,
    code_len:usize,
    resent:bool,
    last_active:Option<Instant>,
}
impl Flow {
    pub(super) fn title(&self)->&'static str{
        match self.step {
            Check|New=>tr("lng_settings_cloud_password_password_title","Пароль"),
            Hint=>tr("lng_settings_cloud_password_hint_title","Подсказка"),
            Email|Recover|ConfirmEmail=>tr("lng_settings_cloud_password_email_title","Почта для восстановления"),
            _=>tr("lng_settings_cloud_password_start_title","Облачный пароль"),
        }
    }
    pub(super) fn first(data:&PasswordInfo)->Self{
        let step=if data.unconfirmed.is_some(){ConfirmEmail}else if data.enabled{Check}else{Start};
        Self{step,pattern:data.unconfirmed.clone().unwrap_or_default(),..Self::default()}
    }
    fn previous(&self)->Option<Step>{
        match self.step{
            Hint=>Some(New),
            Email=>Some(if self.email_only{Manage}else{Hint}),
            New if !self.current.is_empty()=>Some(Manage),
            New if self.recovery.is_empty()=>Some(Start),
            Recover=>Some(Check),
            _=>None,
        }
    }
    fn set(&mut self,step:Step){
        self.step=step;
        self.resent=false;
        self.code.zeroize();
        if matches!(step,Start|Check){
            *self=Flow{step,..Default::default()};
        }else if step==Manage{
            self.last_active=Some(Instant::now());
            self.email_only=false;
            self.new.zeroize();
            self.repeat.zeroize();
            self.hint.zeroize();
            self.recovery.zeroize();
            self.email.zeroize();
        }
    }
    fn valid_new(&self)->Result<(),&'static str>{
        if self.new.is_empty()||self.repeat.is_empty(){return Err("");}
        if *self.new!=*self.repeat{return Err(tr("lng_cloud_password_differ","Пароли не совпадают."));}
        Ok(())
    }
    fn save(&self,skip:bool)->Action{
        if self.email_only{
            Action::ChangeEmail{password:self.current.clone(),email:self.email.trim().to_owned()}
        }else{
            Action::Save{old:self.current.clone(),new:self.new.clone(),hint:self.hint.to_string(),
                email:(!skip).then(||self.email.trim().to_owned())}
        }
    }
    fn expired(&mut self,now:Instant,active:bool)->bool{
        let Some(last)=self.last_active else{return false;};
        if now.saturating_duration_since(last)>=TIMEOUT{return true;}
        if active{self.last_active=Some(now);}
        false
    }
}
fn action_link(ui:&mut egui::Ui,label:&str)->bool{
    let r=centered_row(ui,22.);
    let line=ui.painter().text(r.left_center(),Align2::LEFT_CENTER,label,FontId::proportional(13.),color("windowActiveTextFg"));
    let hit=ui.interact(line,ui.scope_id().with(label),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.hovered(){ui.painter().hline(line.x_range(),line.bottom()-1.,(1.,color("windowActiveTextFg")));}
    hit.clicked()
}
const ABOUT:&str="Вы включили двухэтапную аутентификацию. Теперь Ваш аккаунт защищён дополнительным облачным паролем.";

impl State{
    pub(in crate::ui::settings_privacy) fn cloud_row(&mut self,ui:&mut egui::Ui,app:&RAyugramApp){
        let label=match &self.password {
            Some(p) if p.enabled&&p.unconfirmed.is_none()=>"Вкл.",
            Some(_)=>"Выкл.",
            None if self.read_error.is_some()=>"Повторить",
            None=>"Загрузка…",
        };
        if source_settings_row(ui,icon!("2sv_on"),tr("lng_settings_cloud_password_start_title","Облачный пароль"),Some(label),true).clicked(){
            if let Some(password)=&self.password{
                self.cloud=Flow::first(password);
                self.goto(Page::Cloud);
            }else if self.password_read.is_none(){self.load_password(app);}
        }
    }
    fn step(&mut self,step:Step){
        self.goto(Page::Cloud);
        self.cloud.set(step);
    }
    pub(super) fn back_cloud(&mut self){
        match self.cloud.previous(){
            Some(step)=>self.step(step),
            None=>self.goto(Page::Root),
        }
    }
    fn send_cloud(&mut self,app:&RAyugramApp,action:Action){
        if self.action.is_some(){return;}
        self.error=None;
        self.action=request(app,Request::Cloud(action));
    }
    pub(super) fn cloud_reply(&mut self,app:&RAyugramApp,result:ResultStep){
        if self.page!=Page::Cloud{return;}
        match result {
            ResultStep::Checked=>{
                self.step(Manage);
                if self.password.as_ref().and_then(|p|p.reset_at).is_some(){
                    self.send_cloud(app,Action::CancelReset);
                }
            }
            ResultStep::Recovery(pattern)=>{
                self.cloud.pattern=pattern;
                self.step(Recover);
            }
            ResultStep::RecoveryChecked=>{
                self.cloud.recovery=std::mem::take(&mut self.cloud.code);
                self.cloud.last_active=Some(Instant::now());
                self.step(New);
            }
            ResultStep::Resent=>self.cloud.resent=true,
            ResultStep::EmailCode(n)=>{
                self.cloud.code_len=n;
                self.cloud.pattern=String::new();
                self.step(ConfirmEmail);
                self.load_password(app);
            }
            ResultStep::Updated=>{
                if !self.cloud.new.is_empty(){
                    self.cloud.current=std::mem::take(&mut self.cloud.new);
                    self.step(Manage);
                }else if self.cloud.email_only{
                    self.step(Manage);
                }else{
                    self.goto(Page::Root);
                }
                self.load_password(app);
            }
            ResultStep::Reload=>{
                if self.cloud.step!=Manage{self.goto(Page::Root);}
                self.load_password(app);
            }
        }
    }
    pub(super) fn cloud_page(&mut self,ui:&mut egui::Ui,app:&RAyugramApp){
        if self.cloud.expired(Instant::now(),ui.input(|i|!i.events.is_empty())){
            self.goto(Page::Root);return;
        }
        if self.cloud.last_active.is_some(){ui.ctx().request_repaint_after(Duration::from_secs(60));}
        let focus=take_focus(ui,&mut self.focus);
        let busy=self.action.is_some();
        match self.cloud.step{
            Start=>{
                illustration(ui,&mut self.header,Art::CloudIntro,self.cloud.title(),tr("lng_settings_cloud_password_start_about","Установите дополнительный пароль, который будет запрашиваться при входе на новом устройстве."));
                ui.add_space(131.);
                if done(ui,tr("lng_settings_cloud_password_password_subtitle","Создание пароля"),false){self.step(New);}
            }
            Check|New=>self.password_form(ui,app,focus,busy),
            Manage=>{
                illustration(ui,&mut self.header,Art::CloudIntro,"",tr("lng_settings_cloud_password_manage_about1",ABOUT));
                if source_settings_row(ui,icon!("permissions"),tr("lng_settings_cloud_password_manage_password_change","Изменить пароль"),None,true).clicked(){
                    self.step(New);
                }
                let title=if self.password.as_ref().is_some_and(|p|p.recovery){
                    tr("lng_settings_cloud_password_manage_email_change","Изменить почту для восстановления")
                }else{tr("lng_settings_cloud_password_manage_email_new","Указать почту для восстановления")};
                if source_settings_row(ui,icon!("recovery_email"),title,None,true).clicked(){
                    self.cloud.email_only=true;
                    self.step(Email);
                }
                ui.add_space(6.);
                divider_text(ui,tr("lng_settings_cloud_password_manage_about2","Эта почта — единственный способ восстановить забытый пароль."));
                if self.error.is_some(){error_text(ui,self.error.as_deref());}
                let (r,resp)=ui.allocate_exact_size(vec2(ui.available_width(),52.),Sense::click());
                if resp.hovered(){ui.painter().rect_filled(r,0.,color("windowBgOver"));}
                ui.painter().text(r.center(),Align2::CENTER_CENTER,tr("lng_settings_password_disable","Отключить пароль"),semibold(14.),color("attentionButtonFg"));
                if !busy && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked(){
                    self.popup=Some(Popup::Cloud(Confirm::Disable));
                }
            }
            Hint=>{
                illustration(ui,&mut self.header,Art::CloudHint,tr("lng_settings_cloud_password_hint_subtitle","Подсказка для пароля"),
                    tr("lng_settings_cloud_password_hint_about","Добавьте подсказку на случай, если забудете пароль."));
                let edit=field(ui,tr("lng_cloud_password_hint","Подсказка"),&mut self.cloud.hint,false,focus,self.error.is_some());
                if edit.response.changed(){self.error=None;}
                error_text(ui,self.error.as_deref());
                let skip=action_link(ui,tr("lng_settings_cloud_password_skip_hint","Пропустить подсказку"));
                ui.add_space(34.);
                let ok=done(ui,tr("lng_continue","Продолжить"),busy);
                if !busy&&(edit.enter||ok||skip){
                    if skip{self.cloud.hint.zeroize();}
                    if *self.cloud.new==*self.cloud.hint{
                        self.error=Some(tr("lng_cloud_password_bad","Подсказка не должна совпадать с паролем.").into());self.focus=true;
                    }else if !skip&&self.cloud.hint.is_empty(){self.error=Some(String::new());self.focus=true;}
                    else if !self.cloud.recovery.is_empty(){
                        self.send_cloud(app,Action::Recover{code:self.cloud.recovery.clone(),new:self.cloud.new.clone(),hint:self.cloud.hint.to_string()});
                    }else{self.step(Email);}
                }
            }
            Email=>{
                let about=if self.password.as_ref().is_some_and(|p|p.recovery){
                    tr("lng_settings_cloud_password_email_about","Укажите новую почту для восстановления забытого пароля.")
                }else{tr("lng_cloud_password_about_recover","Если Вы забудете пароль, почта поможет восстановить доступ к аккаунту.")};
                illustration(ui,&mut self.header,Art::LoginEmail,tr("lng_settings_cloud_password_email_subtitle","Почта для восстановления"),about);
                let edit=field(ui,tr("lng_cloud_password_email","Адрес электронной почты"),&mut self.cloud.email,false,focus,self.error.is_some());
                if edit.response.changed(){self.error=None;}
                error_text(ui,self.error.as_deref());
                if !self.cloud.email_only {
                    if action_link(ui,tr("lng_cloud_password_skip_email","Пропустить"))&&!busy{self.popup=Some(Popup::Cloud(Confirm::Skip));}
                }else{ui.add_space(22.);}
                ui.add_space(34.);
                if (done(ui,tr("lng_settings_cloud_password_save","Сохранить и завершить"),busy)||edit.enter)&&!busy{
                    if self.cloud.email.trim().is_empty(){self.error=Some(String::new());self.focus=true;}
                    else{self.send_cloud(app,self.cloud.save(false));}
                }
            }
            ConfirmEmail|Recover=>self.confirmation_form(ui,app,focus,busy),
        }
    }
    fn password_form(&mut self,ui:&mut egui::Ui,app:&RAyugramApp,focus:bool,busy:bool){
        let check=self.cloud.step==Check;
        let title=if check{tr("lng_settings_cloud_password_check_subtitle","Создание пароля")}
            else if !self.cloud.current.is_empty(){tr("lng_settings_cloud_password_manage_password_change","Изменить пароль")}
            else{tr("lng_settings_cloud_password_password_subtitle","Создание пароля")};
        let about=if check{tr("lng_settings_cloud_password_manage_about1",ABOUT)}
            else{tr("lng_cloud_password_about","Пароль будет запрашиваться при входе на новом устройстве в дополнение к коду из SMS.")};
        illustration(ui,&mut self.header,Art::CloudPassword,title,about);
        if check{
            let edit=ui.add_enabled_ui(!busy,|ui|field(ui,tr("lng_cloud_password_enter_old","Введите текущий пароль"),&mut self.cloud.current,true,focus,self.error.is_some())).inner;
            self.header.password_present(ui.ctx(),!self.cloud.current.is_empty());
            if edit.response.changed(){self.error=None;}
            let data=self.password.as_ref();
            let reset=data.and_then(|p|p.reset_at).map(|t|i64::from(t)-chrono::Utc::now().timestamp());
            let label=match reset {
                Some(t) if t>0=>tr("lng_cloud_password_reset_cancel_title","Отменить сброс пароля"),
                Some(_)=>tr("lng_cloud_password_reset_ready","Сбросить пароль"),
                None=>tr("lng_signin_recover","Забыли пароль?"),
            };
            if self.error.is_some(){error_text(ui,self.error.as_deref());}
            else{
                let info=centered_row(ui,20.);
                let line=if let Some(t)=reset.filter(|&t|t>0){
                    ui.ctx().request_repaint_after(Duration::from_secs(1));
                    let duration=format!("{}:{:02}:{:02}",t/3600,t/60%60,t%60);
                    tr("lng_settings_cloud_password_reset_in","Сброс пароля через {duration}").replace("{duration}",&duration)
                }else if let Some(hint)=data.and_then(|p|p.hint.as_ref()).filter(|_|!app.ayu.streamer_mode){
                    tr("lng_signin_hint","Подсказка: {password_hint}").replace("{password_hint}",hint)
                }else{String::new()};
                paint_left_elided(ui,info.translate(vec2(0.,-5.)),&line,FontId::proportional(13.),color("windowFg"),info.left(),info.right());
            }
            let forgot=action_link(ui,label);
            ui.add_space(34.);
            let submit=done(ui,tr("lng_passcode_check_button","Подтвердить"),busy);
            if busy{return;}
            if forgot{
                if reset.is_some_and(|t|t>0){self.popup=Some(Popup::Cloud(Confirm::CancelReset));}
                else if reset.is_some()||!data.is_some_and(|p|p.recovery){self.popup=Some(Popup::Cloud(Confirm::Reset));}
                else if data.is_some_and(|p|p.secure_values){self.popup=Some(Popup::Cloud(Confirm::Passport));}
                else {self.send_cloud(app,Action::RequestRecovery);}
            }else if edit.enter||submit{
                if self.cloud.current.is_empty(){self.error=Some(String::new());self.focus=true;}
                else{self.send_cloud(app,Action::Check(self.cloud.current.clone()));}
            }
        }else{
            let one=field(ui,tr("lng_cloud_password_enter_new","Введите новый пароль"),&mut self.cloud.new,true,focus,false);
            let two=field(ui,tr("lng_cloud_password_confirm_new","Повторите новый пароль"),&mut self.cloud.repeat,true,false,self.error.is_some());
            self.header.password_present(ui.ctx(),!self.cloud.new.is_empty());
            if one.response.changed()||two.response.changed(){self.error=None;}
            error_text(ui,self.error.as_deref());
            if !self.cloud.recovery.is_empty(){
                if action_link(ui,tr("lng_settings_password_disable","Отключить пароль")){self.popup=Some(Popup::Cloud(Confirm::RemoveAfterRecovery));}
                ui.add_space(14.);
            }else{ui.add_space(20.);}
            let ok=done(ui,tr("lng_continue","Продолжить"),busy);
            if one.enter&&self.cloud.repeat.is_empty(){two.response.request_focus();}
            else if (one.enter||two.enter||ok)&&!busy{
                if let Err(error)=self.cloud.valid_new(){
                    self.error=Some(error.into());
                    if self.cloud.new.is_empty(){one.response.request_focus()}else{two.response.request_focus()}
                }else{self.step(Hint);}
            }
        }
    }
    fn confirmation_form(&mut self,ui:&mut egui::Ui,app:&RAyugramApp,focus:bool,busy:bool){
        let recover=self.cloud.step==Recover;
        let pattern=if self.cloud.pattern.is_empty(){self.password.as_ref().and_then(|p|p.unconfirmed.as_deref()).unwrap_or_default()}else{&self.cloud.pattern};
        let about=tr("lng_cloud_password_waiting_code","Код подтверждения отправлен на {email}.").replace("{email}",app.display_text(pattern));
        let title=if recover{tr("lng_settings_cloud_password_email_recovery_subtitle","Восстановление пароля")}
            else{tr("lng_cloud_password_confirm","Подтвердите почту для восстановления")};
        illustration(ui,&mut self.header,Art::LoginEmail,title,&about);
        let edit=field(ui,tr("lng_change_phone_code_title","Код"),&mut self.cloud.code,false,focus,self.error.is_some());
        if edit.response.changed(){self.cloud.code.retain(|c|c.is_ascii_digit());self.error=None;self.cloud.resent=false;}
        if self.cloud.resent{
            let r=centered_row(ui,20.);
            ui.painter().text(r.left_center(),Align2::LEFT_CENTER,tr("lng_cloud_password_resent","Код отправлен повторно."),FontId::proportional(13.),color("windowActiveTextFg"));
        }else{error_text(ui,self.error.as_deref());}
        if recover{
            if action_link(ui,tr("lng_signin_try_password","Попробовать ввести пароль"))&&!busy{self.popup=Some(Popup::Cloud(Confirm::Reset));}
        }else{
            if action_link(ui,tr("lng_cloud_password_resend","Отправить код повторно"))&&!busy{self.send_cloud(app,Action::Resend);}
            if action_link(ui,tr("lng_settings_password_abort","Отменить установку пароля"))&&!busy{self.popup=Some(Popup::Cloud(Confirm::Abort));}
        }
        ui.add_space(18.);
        let ok=done(ui,if recover{tr("lng_continue","Продолжить")}else{tr("lng_settings_cloud_password_email_confirm","Подтвердить и завершить")},busy);
        let full=edit.response.changed()&&self.cloud.code_len>0&&self.cloud.code.len()==self.cloud.code_len;
        if !busy&&(full||edit.enter||ok){
            if self.cloud.code.is_empty(){self.error=Some(String::new());self.focus=true;}
            else if recover {self.send_cloud(app,Action::CheckRecovery(self.cloud.code.clone()));}
            else {self.send_cloud(app,Action::ConfirmEmail(self.cloud.code.clone()));}
        }
    }
    pub(super) fn cloud_confirm(&self,root:&egui::Ui,kind:Confirm)->Decision {
        let disable=tr("lng_settings_auto_night_disable","Отключить");
        let reset=tr("lng_cloud_password_reset_ok","Сбросить пароль");
        let (title,text,action)=match kind{
            Confirm::Skip=>("Почта для восстановления",tr("lng_cloud_password_about_recover","Без почты Вы не сможете восстановить забытый пароль."),tr("lng_cloud_password_skip_email","Пропустить")),
            Confirm::Disable|Confirm::RemoveAfterRecovery=>("Облачный пароль",tr("lng_settings_cloud_password_manage_disable_sure","Вы уверены, что хотите отключить пароль?"),disable),
            Confirm::Abort=>("Облачный пароль","Отменить подтверждение почты?",tr("lng_settings_password_abort","Отменить установку пароля")),
            Confirm::CancelReset=>("Облачный пароль",tr("lng_cloud_password_reset_cancel_sure","Отменить сброс пароля?"),"Да"),
            Confirm::Reset=>("Облачный пароль",if self.cloud.step==Recover{tr("lng_cloud_password_reset_with_email","Сбросить пароль?")}else{tr("lng_cloud_password_reset_no_email","Сбросить пароль?")},reset),
            Confirm::Passport=>("Telegram Passport","При восстановлении пароля данные Telegram Passport будут удалены.",tr("lng_continue","Продолжить")),
        };
        let text=if matches!(kind,Confirm::Disable|Confirm::Reset) && self.password.as_ref().is_some_and(|v|v.secure_values){
            format!("{text}\n\nДанные Telegram Passport будут удалены.")
        }else{text.to_owned()};
        confirm(root,"security-2fa-confirm",title,&text,action,true,false,None)
    }
    pub(super) fn confirm_cloud(&mut self,app:&RAyugramApp,kind:Confirm){
        let action=match kind{
            Confirm::Skip=>self.cloud.save(true),
            Confirm::Disable=>Action::Disable{password:self.cloud.current.clone(),had_passport:self.password.as_ref().is_some_and(|p|p.secure_values)},
            Confirm::Abort=>Action::CancelEmail,
            Confirm::Reset=>Action::Reset,
            Confirm::CancelReset=>Action::CancelReset,
            Confirm::RemoveAfterRecovery=>Action::Recover{code:self.cloud.recovery.clone(),new:Zeroizing::default(),hint:String::new()},
            Confirm::Passport=>Action::RequestRecovery,
        };
        self.send_cloud(app,action);
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn cloud_entry_priority_and_sensitive_drafts_expire_on_timeout_and_on_back(){
        let mut p=PasswordInfo{enabled:false,recovery:false,secure_values:false,hint:None,reset_at:None,unconfirmed:None,login_email:None};
        assert_eq!(Flow::first(&p).step,Start);
        p.enabled=true;assert_eq!(Flow::first(&p).step,Check);
        p.unconfirmed=Some("f***@example.invalid".into());assert_eq!(Flow::first(&p).step,ConfirmEmail);
        let mut s=State::default();
        s.cloud.current.push_str("example");
        s.step(Manage);
        let now=Instant::now();
        assert!(!s.cloud.expired(now,true));
        assert!(s.cloud.expired(now+TIMEOUT,false));
        s.step(New);s.cloud.new.push_str("test");
        assert!(s.cloud.valid_new().is_err());s.cloud.repeat.push_str("test");
        assert!(s.cloud.valid_new().is_ok());
        s.step(Hint);
        assert!(s.back() && s.cloud.step==New);
        assert!(s.back() && s.cloud.step==Manage && s.cloud.new.is_empty());
        assert!(s.back() && s.page==Page::Root && s.cloud.current.is_empty());
        assert!(!s.back());
    }
}
