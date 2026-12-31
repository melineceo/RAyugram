use super::*;

pub(super) fn mask_email(email:&str)->String {
    let mut count=0;
    email.chars().filter(|&c|{count=if c=='*'{count+1}else{0};count<=4}).collect()
}

// lib_ui/text_utilities::WrapEmailPattern marks the first through the
// final '*' as one spoiler. The title ignores pointer input, so no reveal.
fn email_heading(ui:&egui::Ui,r:Rect,title:&str) {
    let (Some(begin),Some(last))=(title.find('*'),title.rfind('*')) else {
        return join::heading(ui,r,title);
    };
    let fg=color("boxTitleFg");
    let origin=r.min+vec2(24.,24.);
    let before=ui.painter().text(origin,Align2::LEFT_CENTER,&title[..begin],semibold(16.),fg);
    let width=ui.painter().layout_no_wrap(title[begin..=last].to_owned(),semibold(16.),fg).size().x;
    ui.painter().text(before.right_center()+vec2(width,0.),Align2::LEFT_CENTER,&title[last+1..],semibold(16.),fg);
    let area=Rect::from_center_size(before.right_center()+vec2(width/2.,0.),vec2(width,19.));
    crate::ui::spoiler::fill(ui.painter(), area, crate::ui::spoiler::Kind::Text, fg);
}

pub(in crate::ui) fn close_button(ui:&mut egui::Ui,r:Rect)->bool{
    let target=Rect::from_min_size(r.right_top()-vec2(48.,0.),Vec2::splat(48.));
    let x=ui.interact(target,ui.scope_id().with("dismiss"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let mask=source_texture(ui,include_bytes!("../../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/simple_close@2x.png"));
    paint_icon(ui.painter(),&mask,Rect::from_center_size(target.center(),Vec2::splat(12.)),color(if x.hovered(){"boxTitleCloseFgOver"}else{"boxTitleCloseFg"}));
    x.clicked()
}

pub(in crate::ui) fn confirm(root:&egui::Ui,id:&'static str,title:&str,text:&str,action:&str,red:bool,busy:bool,error:Option<&str>)->Decision {
    let mut decision=Decision::Stay;
    let modal=join::dialog(root,id).show(root.ctx(),|ui|{
        const WIDTH:f32=272.;
        let mut job=egui::text::LayoutJob::simple(text.to_owned(),FontId::proportional(14.),color("windowFg"),WIDTH);
        job.sections[0].format.line_height=Some(22.);
        let galley=ui.painter().layout_job(job);
        let h=124.+galley.size().y+if error.is_some(){48.}else{0.};
        let (r,_)=ui.allocate_exact_size(vec2(320.,h),Sense::hover());
        let (title,_)=elided_text(ui,title,semibold(16.),color("boxTitleFg"),WIDTH);
        if id == "security-login-email" { email_heading(ui,r,&title); }
        else { join::heading(ui,r,&title); }
        ui.painter().galley(r.min+vec2(24.,62.),galley,color("windowFg"));
        if let Some(e)=error{join::wrap(ui,r.left_bottom()+vec2(24.,-100.),e,13.,WIDTH,18.);}
        let bar=Rect::from_min_max(r.left_bottom()-vec2(0.,54.),r.max);
        let (ok,x)=footer_button_style(ui,bar,r.right()-10.,action,!busy,red);
        if ok{decision=Decision::Ok;}
        if modal_footer_button(ui,bar,x-6.,"Отмена",!busy).0{decision=Decision::Cancel;}
    });
    if !busy && modal.should_close(){Decision::Cancel}else{decision}
}

pub(super) fn illustration(ui:&mut egui::Ui,state:&mut header::State,art:Art,title:&str,description:&str){
    let local=art==Art::LocalPasscode;
    let size=if local{120.}else{100.};
    let first=if title.is_empty(){155.}else{178.+(size-100.)};
    let mut height=first-9.;
    let mut blocks=Vec::new();
    for line in description.split("\n\n"){
        let mut job=egui::text::LayoutJob::simple(line.into(),FontId::proportional(13.),color("windowSubTextFg"),ui.available_width()-22.);
        job.halign=egui::Align::Center;
        job.sections[0].format.line_height=Some(18.);
        let min_width=job.wrap.max_width * 0.5;
        let galley=crate::ui::appearance::balanced_label(ui,job,min_width);
        blocks.push((height,galley.clone()));
        height+=galley.size().y+15.;
    }
    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),height+if title.is_empty(){-1.}else{14.}),Sense::hover());
    let c=r.center_top();
    header::paint(ui,state,art,Rect::from_center_size(c+vec2(0.,18.+size/2.),Vec2::splat(size)));
    if !title.is_empty(){
        ui.painter().text(c+vec2(0.,48.+size),Align2::CENTER_CENTER,title,semibold(16.),color("windowFg"));
    }
    for (y,galley) in blocks {
        ui.painter().galley(c+vec2(0.,y),galley,color("windowSubTextFg"));
    }
}

fn erase_undo(ui:&egui::Ui,id:egui::Id){
    if let Some(mut state)=egui::TextEdit::load_state(ui.ctx(),id){
        state.clear_undoer();
        state.store(ui.ctx(),id);
    }
}

pub(super) fn centered_row(ui:&mut egui::Ui,height:f32)->Rect{
    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),height),Sense::hover());
    Rect::from_center_size(r.center(),vec2(r.width().min(256.),height))
}

// A closing modal still owns focus for its last frame. Request focus
// on the new field only after its layer is interactive.
pub(in crate::ui) fn take_focus(ui:&egui::Ui, focus:&mut bool)->bool{
    if !*focus {return false;}
    if ui.is_sizing_pass()||!ui.is_enabled()||!ui.memory(|m|m.allows_interaction(ui.layer_id())){
        ui.ctx().request_repaint();
        return false;
    }
    std::mem::take(focus)
}

pub(in crate::ui) struct Field {
    pub response:egui::Response,
    pub enter:bool,
}
pub(super) fn field(ui:&mut egui::Ui,label:&str,value:&mut String,secret:bool,focus:bool,error:bool)->Field{
    let r=centered_row(ui,55.);
    field_at(ui,r,label,value,secret,focus,error,256)
}

pub(in crate::ui) fn field_at(ui:&mut egui::Ui,r:Rect,label:&str,value:&mut String,secret:bool,focus:bool,error:bool,limit:usize)->Field{
    draw_field(ui,r,label,value,FieldKind::Credential{secret},focus,error,limit)
}

pub(in crate::ui) fn profile_field(ui:&mut egui::Ui,r:Rect,label:&str,value:&mut String,focus:bool,error:bool,limit:usize)->Field{
    draw_field(ui,r,label,value,FieldKind::Profile,focus,error,limit)
}

enum FieldKind{ Credential{secret:bool}, Profile }
fn draw_field(ui:&mut egui::Ui,r:Rect,label:&str,value:&mut String,kind:FieldKind,focus:bool,error:bool,limit:usize)->Field{
    let secret=matches!(kind,FieldKind::Credential{secret:true});
    let id=ui.scope_id().with((match kind{FieldKind::Credential{..}=>"security-field",FieldKind::Profile=>"profile-field"},label));
    if focus{ui.memory_mut(|m|m.request_focus(id));}
    let before=ui.memory(|m|m.has_focus(id));
    let edit=Rect::from_min_max(r.min+vec2(0.,15.),r.max-vec2(0.,9.));
    let mut response=ui.place(edit,egui::TextEdit::singleline(&mut *value).id(id).margin(egui::Margin::ZERO)
        .desired_width(r.width()).password(secret).char_limit(limit).align(Align2::LEFT_CENTER)
        .font(FontId::proportional(14.)).text_color(color("windowFg")).frame(egui::Frame::NONE));
    match kind {
        FieldKind::Credential{..}=>erase_undo(ui,id),
        FieldKind::Profile=>if ui.is_enabled()&&crate::ui::appearance::input_menu::show(&response,value,limit){response.mark_changed();},
    }
    let hit=ui.interact(Rect::from_min_max(r.min,edit.right_top()),id.with("label"),Sense::click()).on_hover_cursor(egui::CursorIcon::Text);
    if hit.clicked(){response.request_focus();}
    let enter=(before||response.lost_focus())&&ui.input(|i|i.key_pressed(egui::Key::Enter));
    let active=response.has_focus()||focus;
    let floating=ui.ctx().animate_bool_with_time(id.with("float"),active||!value.is_empty(),
        if crate::ui::power::effective(ui.ctx()).interface{0.15}else{0.});
    let label_color=if error{"attentionButtonFg"}else if active{"windowActiveTextFg"}else{"placeholderFg"};
    ui.painter().text(r.left_top()+vec2(0.,31.-21.*floating),Align2::LEFT_CENTER,label,
        FontId::proportional(14.-floating),color(label_color));
    ui.painter().hline(r.x_range(),r.bottom()-8.,(if active||error{2.}else{1.},color(if error{"attentionButtonFg"}else if active{"activeLineFg"}else{"inputBorderFg"})));
    Field{response,enter}
}

pub(super) fn error_text(ui:&mut egui::Ui,error:Option<&str>){
    let r=centered_row(ui,20.);
    if let Some(error)=error{
        paint_left_elided(ui,r.translate(vec2(0.,-5.)),error,FontId::proportional(13.),color("attentionButtonFg"),r.left(),r.right());
    }
}
pub(super) fn done(ui:&mut egui::Ui,label:&str,busy:bool)->bool{
    let rect=centered_row(ui,34.);
    let hit=ui.interact(rect,ui.scope_id().with(("security-submit",label)),if busy{Sense::hover()}else{Sense::click()});
    ui.painter().rect_filled(rect,4.,color(if hit.hovered()&&!busy{"activeButtonBgOver"}else{"activeButtonBg"}));
    if !busy{
        ui.painter().text(rect.center(),Align2::CENTER_CENTER,label,semibold(13.),color("activeButtonFg"));
    }else{
        ui.place(Rect::from_center_size(rect.center(),Vec2::splat(19.)),egui::Spinner::new().size(18.).color(color("activeButtonFg")));
    }
    ui.add_space(41.);
    !busy&&hit.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
pub(super) fn verification_code(ui:&mut egui::Ui,code:&mut String,digits:usize,focus:bool,error:bool)->bool{
    let count=digits.clamp(1,32);
    let width=(count as f32*50.-10.).min(ui.available_width()-28.);
    let (area,_)=ui.allocate_exact_size(vec2(ui.available_width(),50.),Sense::hover());
    let r=Rect::from_center_size(area.center(),vec2(width,50.));
    let id=ui.scope_id().with("security-email-code");
    if focus {ui.memory_mut(|m|m.request_focus(id));}
    let input=ui.place(r,egui::TextEdit::singleline(code).id(id).frame(egui::Frame::NONE).text_color(egui::Color32::TRANSPARENT)
        .margin(egui::Margin::ZERO).password(true).char_limit(count).desired_width(width));
    erase_undo(ui,id);
    code.retain(|ch|ch.is_ascii_digit());
    let step=(width+10.)/count as f32;
    let active=code.len().min(count-1);
    for i in 0..count{
        let cell=Rect::from_min_size(r.min+vec2(step*i as f32,0.),vec2((step-10.).max(step*0.76),r.height()));
        let border=color(if error&&!input.changed(){"attentionButtonFg"}else if input.has_focus() && i==active{"windowActiveTextFg"}else{"windowBgRipple"});
        ui.painter().rect(cell,6.,color("windowBgOver"),egui::Stroke::new(4.,border),egui::StrokeKind::Inside);
        if let Some(ch)=code.as_bytes().get(i){
            ui.painter().text(cell.center(),Align2::CENTER_CENTER,char::from(*ch),FontId::proportional(20.),color("windowFg"));
        }
    }
    input.changed()&&code.len()==count
}

impl State{
    pub(super) fn explain_email(&self,root:&egui::Ui,app:&RAyugramApp)->Decision{
        let title=self.pattern().filter(|s|!s.contains(' ')).map(|s|app.display_text(s)).unwrap_or(tr("lng_settings_cloud_login_email_section_title","Почта для входа"));
        confirm(root,"security-login-email",title,tr("lng_settings_cloud_login_email_box_about","Этот адрес электронной почты будет использоваться при каждом входе в аккаунт Telegram с нового устройства."),tr("lng_settings_cloud_login_email_box_ok","Изменить"),false,false,None)
    }
    pub(super) fn login(&mut self,ui:&mut egui::Ui,app:&RAyugramApp){
        let focus=take_focus(ui,&mut self.focus);
        let busy=self.action.is_some();
        if self.page==Page::VerifyEmail{
            illustration(ui,&mut self.header,Art::LoginEmail,tr("lng_settings_cloud_login_email_code_title","Проверьте новую почту"),
                &tr("lng_settings_cloud_login_email_code_about","Введите код, который мы отправили на Ваш новый адрес электронной почты {email}.").replace("{email}",app.display_text(&self.email)));
            let before=self.code.len();
            let collected=verification_code(ui,&mut self.code,self.digits,focus,self.error.is_some());
            if collected&&!busy {
                self.action=request(app,Request::CheckLoginCode(self.code.clone()));
                self.error=None;
            }else if before!=self.code.len(){self.error=None;}
            ui.add_space(6.);
            error_text(ui,self.error.as_deref());
            if busy{ui.vertical_centered(|ui|{ui.spinner();});}
            ui.add_space(100.);
        }else{
            illustration(ui,&mut self.header,Art::LoginEmail,tr("lng_settings_cloud_login_email_title","Укажите новый адрес"),
                tr("lng_settings_cloud_login_email_about","Вы будете получать коды для входа в Telegram на адрес электронной почты, а не через SMS. Пожалуйста, введите адрес, к которому у Вас есть доступ."));
            let input=ui.add_enabled_ui(!busy,|ui|field(ui,tr("lng_settings_cloud_login_email_placeholder","Введите почту для входа"),&mut self.email,false,focus,self.error.is_some())).inner;
            if input.response.changed(){self.error=None;}
            error_text(ui,self.error.as_deref());
            ui.add_space(56.);
            if (done(ui,tr("lng_settings_cloud_login_email_confirm","Подтвердить"),busy)||input.enter)&&!busy {
                if self.email.trim().is_empty(){
                    self.error=Some(String::new());
                    input.response.request_focus();
                }else{
                    self.error=None;
                    self.action=request(app,Request::SendLoginCode(self.email.trim().into()));
                }
            }
        }
    }
}

#[test]
fn login_pattern_and_code_back_navigation(){
    assert_eq!(mask_email("a********o@domain.***"),"a****o@domain.***");
    assert_eq!(mask_email("a*****@b*****"),"a****@b****");
    let mut s=State{email:Zeroizing::new("test@example.invalid".to_owned()),page:Page::VerifyEmail,code:Zeroizing::new("01354".to_owned()),..Default::default()};
    assert!(s.back()&&s.page==Page::LoginEmail&&s.code.is_empty()&&!s.email.is_empty());
    assert!(s.back()&&s.page==Page::Root&&s.email.is_empty());
    let (tx,rx)=oneshot::channel();s.action=Some(rx);s.leave();
    assert!(tx.send(Ok(Value::LoginCode(5))).is_err());
    assert!(!s.back());
}
