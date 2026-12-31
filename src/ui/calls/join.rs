//! calls_choose_join_as.cpp and ChooseDateTimeBox.
use super::*;
use crate::telegram::settings_security::labels::tr;
use crate::ui::{
    channel_settings::modal_footer_button as button, chats::plural_ru, theme::{color,semibold}, widgets,
};
use chrono::{Datelike,Days,Local,NaiveDate,NaiveDateTime,TimeZone,Timelike};
use egui::{Align2,FontId,Rect,Sense,Vec2,vec2,pos2};

mod time_input;

pub(super) enum Decision {Keep,Cancel,Start(Target)}

pub(super) struct Choice{
    target:Target,
    peers:Vec<Peer>,
    selected:i64,
    schedule:Option<Schedule>,
    schedule_only:bool,
}

pub(in crate::ui) struct Schedule {
    date:NaiveDate,
    hour:String,
    minute:String,
    focus:bool,
    calendar:Option<(NaiveDate,Option<i32>)>,
    invalid:bool,
    editor:Option<Box<time_input::Editor>>,
}

fn default_time(now:NaiveDateTime)->NaiveDateTime{
    now.date().and_hms_opt(now.hour(),0,0).unwrap()+chrono::Duration::hours(if now.minute()<30{1}else{2})
}

fn when(now:NaiveDateTime,time:NaiveDateTime)->Option<i32>{
    if time.date()>now.date().checked_add_days(Days::new(7))? || time<now+chrono::Duration::seconds(12){return None;}
    let date=Local.from_local_datetime(&time).earliest()?;
    i32::try_from(date.timestamp()).ok()
}

fn remaining(seconds:i64)->String{
    let (n,forms)=if seconds>=86400{(seconds/86400,["день","дня","дней"])}
        else if seconds>=3600{(seconds/3600,["час","часа","часов"])}
        else{((seconds/60).max(1),["минуту","минуты","минут"])};
    format!("{n} {}",plural_ru(n as i32,forms[0],forms[1],forms[2]))
}

impl Schedule {
    pub(in crate::ui) fn starting(time:NaiveDateTime)->Self{
        Self{date:time.date(),hour:time.hour().to_string(),minute:format!("{:02}",time.minute()),focus:true,calendar:None,invalid:false,editor:None}
    }
    pub(in crate::ui) fn calendar(&mut self,root:&egui::Ui,salt:&'static str,range:std::ops::RangeInclusive<NaiveDate>)->bool{
        let Some((month,year))=&mut self.calendar else{return false;};
        let (closed,picked)=crate::ui::channel_tools::discussion::calendar::pick(
            root,salt,range,self.date,month,year,false,None);
        if closed||picked.is_some(){
            if let Some(picked)=picked{self.date=picked;}
            self.calendar=None;
            self.focus=true;
        }
        true
    }
    pub(in crate::ui) fn fields(&mut self,ui:&mut egui::Ui,p:egui::Pos2,now:chrono::DateTime<Local>)->(Option<NaiveDateTime>,bool){
        self.render_fields(ui,p,now,false)
    }
    pub(in crate::ui) fn restriction_fields(&mut self,ui:&mut egui::Ui,p:egui::Pos2,now:chrono::DateTime<Local>)->(Option<NaiveDateTime>,bool){
        self.render_fields(ui,p,now,true)
    }
    fn render_fields(&mut self,ui:&mut egui::Ui,p:egui::Pos2,now:chrono::DateTime<Local>,restriction:bool)->(Option<NaiveDateTime>,bool){
        let date=Rect::from_min_size(p+vec2(50.,80.),vec2(136.,36.));
        let pick=ui.interact(date,ui.scope_id().with("date"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if pick.clicked() || (self.editor.is_some() && pick.secondary_clicked()) {
            self.calendar=Some((self.date,None));
        }
        if let Some(day)=self.date.and_hms_opt(12,0,0).and_then(|t|Local.from_local_datetime(&t).earliest()){
            ui.painter().text(date.center()-vec2(0.,if restriction{3.}else{0.}),Align2::CENTER_CENTER,crate::model::full_day(day,now.year()),FontId::proportional(14.),color("windowFg"));
        }
        ui.painter().hline(date.x_range(),date.bottom(),(1.,color(if pick.hovered(){"lightButtonFg"}else{"shadowFg"})));
        ui.painter().text(p+vec2(214.,99.),Align2::CENTER_CENTER,"в",FontId::proportional(13.),color("windowFg"));
        ui.painter().text(p+vec2(277.,97.),Align2::CENTER_CENTER,":",FontId::proportional(14.),color("windowFg"));
        let (focused,enter)=if let Some(editor)=&mut self.editor {
            editor.fields(ui,p,&mut self.hour,&mut self.minute,std::mem::take(&mut self.focus))
        }else{
            // Ui::TimeInput::setFocusFast returns to minutes when the hour is filled.
            let focus_minutes=restriction && self.hour.parse::<u8>().is_ok_and(|h|h<24);
            let mut focused=false;
            let mut advance=false;
            let mut enter=false;
            for (num,buf) in [&mut self.hour,&mut self.minute].into_iter().enumerate(){
                let area=Rect::from_center_size(p+vec2(262.+num as f32*30.,if restriction{93.}else{97.}),vec2(26.,29.));
                let id=ui.scope_id().with(("time",num));
                let prev=buf.clone();
                let resp=ui.put(area,egui::TextEdit::singleline(buf).id(id).char_limit(2).frame(egui::Frame::NONE)
                    .font(FontId::proportional(14.)).align(Align2::CENTER_CENTER).text_color(color("windowFg")));
                buf.retain(|c|c.is_ascii_digit());
                if (self.focus && num==usize::from(focus_minutes)) || (advance && num==1) {
                    resp.request_focus();
                    if let Some(mut state)=egui::TextEdit::load_state(ui.ctx(),id){
                        let end=egui::text::CCursor::new(buf.len());
                        let cursor=if focus_minutes && !advance{
                            egui::text::CCursorRange::one(end)
                        }else{
                            egui::text::CCursorRange::two(egui::text::CCursor::new(0),end)
                        };
                        state.cursor.set_char_range(Some(cursor));
                        state.store(ui.ctx(),id);
                    }
                    self.focus=false;
                }
                if resp.changed() && buf.len()==2 && &prev!=buf && num==0{advance=true;}
                if resp.lost_focus() && ui.input(|i|i.key_pressed(egui::Key::Enter)){enter=true;}
                focused|=resp.has_focus();
            }
            (focused,enter)
        };
        ui.painter().hline(p.x+241. ..=p.x+313.,p.y+115.,(if focused{2.}else{1.},color(if focused{"activeButtonBg"}else{"shadowFg"})));
        let time=self.hour.parse().ok().zip(self.minute.parse().ok()).and_then(|(h,m)|self.date.and_hms_opt(h,m,0));
        (time,enter)
    }
    fn new()->Self{
        let time=default_time(Local::now().naive_local());
        Self{editor:Some(Box::default()),..Self::starting(time)}
    }
    fn show(&mut self,root:&egui::Ui,channel:bool,target:&Target,selected:Option<i64>)->Decision{
        let now=Local::now();
        let first=now.date_naive();
        let end=first.checked_add_days(Days::new(7)).unwrap_or(first);
        if self.calendar(root,"group-call-calendar",first..=end){return Decision::Keep;}
        let mut decision=Decision::Keep;
        let modal=dialog(root,"group-call-when").show(root.ctx(),|ui|{
            let (rect,_)=ui.allocate_exact_size(vec2(364.,241.),Sense::hover());
            let p=rect.min;
            let title=if channel {tr("lng_group_call_schedule_title_channel","Выбрать время")}
                else {tr("lng_group_call_schedule_title","Выбрать время")};
            heading(ui,rect,title);
            let steps=time_input::wheel(ui,Rect::from_min_size(p+vec2(50.,80.),vec2(136.,36.)));
            if steps!=0 {
                self.date=(self.date+chrono::Duration::days(i64::from(steps))).clamp(first,end);
                self.focus=true;
            }
            let (time,enter)=self.restriction_fields(ui,p,now);
            let date=time.and_then(|t|when(now.naive_local(),t));
            if let Some(t)=date {
                self.invalid=false;
                if let Some(editor)=&mut self.editor {editor.last_valid=Some(t);}
            }
            // The duration label subscribes only to valid times. A past or
            // incomplete value keeps its last caption but cannot be submitted.
            if let Some(t)=self.editor.as_ref().and_then(|editor|editor.last_valid) {
                let duration=remaining(i64::from(t)-now.timestamp());
                let line=if channel {
                    tr("lng_group_call_schedule_notified_channel","Подписчики канала получат уведомление, что трансляция начнётся через {duration}.")
                } else {
                    tr("lng_group_call_schedule_notified_group","Участники группы получат уведомление, что видеочат начнётся через {duration}.")
                }.replace("{duration}",&duration);
                wrap(ui,p+vec2(24.,144.),&line,14.,316.,22.);
                ui.ctx().request_repaint_after(Duration::from_secs(10));
            }
            let (done,cancel)=footer(ui,rect,tr("lng_schedule_button","Запланировать"),true);
            if cancel {decision=Decision::Cancel;}
            else if done || enter {
                if let Some(t)=date {
                    let mut target=target.clone();
                    if let Target::Group{schedule,join_as,..}=&mut target {
                        *schedule=Some(t);
                        *join_as=selected;
                    }
                    decision=Decision::Start(target);
                } else {
                    self.invalid=true;
                    self.focus=true;
                }
            }
            if self.invalid {
                ui.painter().hline(p.x+241. ..=p.x+313.,p.y+115.,(2.,color("boxTextFgError")));
            }
        });
        if modal.should_close(){Decision::Cancel}else{decision}
    }
}

pub(in crate::ui) fn dialog(root:&egui::Ui,salt:&'static str)->egui::Modal{
    let body=crate::ui::window::body_rect(root);
    let id=egui::Id::unique(salt);
    egui::Modal::new(id).area(egui::Modal::default_area(id).constrain_to(body))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
}
pub(in crate::ui) fn heading(ui:&egui::Ui,r:Rect,label:&str){
    let fg = color("boxTitleFg");
    let run = crate::ui::theme::pixel_text(
        ui.painter().layout_no_wrap(label.to_owned(), semibold(16.), fg),
    );
    ui.painter().galley(r.min + vec2(24., 24. - run.size().y / 2.), run, fg);
}
pub(in crate::ui) fn footer(ui:&mut egui::Ui,r:Rect,label:&str,enabled:bool)->(bool,bool){
    let bar=Rect::from_min_max(pos2(r.left(),r.bottom()-54.),r.max);
    let (done,left)=button(ui,bar,r.right()-10.,label,enabled);
    let (cancel,_)=button(ui,bar,left-6.,"Отмена",true);
    (done,cancel)
}

pub(in crate::ui) fn wrap(ui:&egui::Ui,at:egui::Pos2,line:&str,size:f32,width:f32,height:f32) {
    let fg=color("windowFg");
    let mut job=egui::text::LayoutJob::simple(line.to_owned(),FontId::proportional(size),fg,width);
    job.sections[0].format.line_height=Some(height);
    let galley=ui.painter().layout_job(job);
    ui.painter().galley(at,galley,fg);
}

pub(super) fn alias(ui:&mut egui::Ui,app:&RAyugramApp,rect:Rect,peer:&Peer,selected:bool)->bool{
    let Some(id)=peer.id().bot_api_dialog_id()else{return false;};
    let response=ui.interact(rect,ui.scope_id().with(("alias",id)),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered(){ui.painter().rect_filled(rect,0.,color("windowBgOver"));}
    let name=super::name(peer,app.ayu.streamer_mode);
    let center=rect.left_center()+vec2(43.,0.);
    let size=if selected{30.}else{38.};
    if selected{ui.painter().circle_stroke(center,19.,(2.,color("activeButtonBg")));}
    if !app.ayu.streamer_mode {
        app.request_avatar(id);
        widgets::avatar(ui,Rect::from_center_size(center,Vec2::splat(size)),app.avatar_for(id),&name,id);
    }
    let status=match peer{
        Peer::User(_)=>tr("lng_group_call_join_as_personal","личный аккаунт").to_owned(),
        _=>{
            let count=if let Peer::Channel(channel)=peer{channel.raw.participants_count}else{None}
                .or_else(||app.chats.iter().chain(&app.archived_chats).find(|c|c.id==id).and_then(|c|c.members_count));
            if matches!(peer,Peer::Channel(_)){
                count.map_or_else(||"канал".to_owned(),|v|format!("{v} {}",plural_ru(v,"подписчик","подписчика","подписчиков")))
            }else{
                count.map_or_else(||"группа".to_owned(),|v|format!("{v} {}",plural_ru(v,"участник","участника","участников")))
            }
        }
    };
    ui.painter_at(rect.shrink2(vec2(10.,0.))).text(rect.min+vec2(73.,18.),Align2::LEFT_CENTER,name,semibold(13.),
        color(if selected{"lightButtonFg"}else{"windowFg"}));
    ui.painter().text(rect.min+vec2(73.,37.),Align2::LEFT_CENTER,status,FontId::proportional(13.),color("windowSubTextFg"));
    response.clicked()
}

impl Choice{
    pub fn new(target:Target,peers:Vec<Peer>,selected:i64)->Self{
        Self{target,selected,peers,schedule:None,schedule_only:false}
    }

    pub(super) fn schedule(target:Target)->Self {
        Self{selected:target.peer_id(),target,peers:Vec::new(),schedule:Some(Schedule::new()),schedule_only:true}
    }

    pub fn show(&mut self,root:&egui::Ui,app:&RAyugramApp)->Decision{
        let Target::Group{broadcast,create,schedule,..}=self.target else{return Decision::Cancel};
        if let Some(when)=&mut self.schedule {
            let result=when.show(root,broadcast,&self.target,(!self.schedule_only).then_some(self.selected));
            if !self.schedule_only && matches!(result,Decision::Cancel){
                self.schedule=None;return Decision::Keep;
            }
            return result;
        }
        let mut decision=Decision::Keep;
        let personal=self.peers.len()==1 && self.selected==app.account.id;
        let prompt = if !create {
            tr("lng_group_call_join_sure_personal","Вы хотите присоединиться к видеочату от своего имени?")
        } else if broadcast {
            tr("lng_group_call_create_sure_channel","Вы хотите начать трансляцию в этом канале от своего имени?")
        } else { tr("lng_group_call_create_sure","Начать видеочат в этой группе?") };
        let modal=dialog(root,"group-call-as").show(root.ctx(),|ui|{
            let fg=color("windowFg");
            let mut job=egui::text::LayoutJob::simple(prompt.to_owned(),FontId::proportional(14.),fg,272.);
            job.sections[0].format.line_height=Some(22.);
            let prompt=ui.painter().layout_job(job);
            let height=if personal{32.+prompt.size().y}else{94.+self.peers.len().min(5) as f32*56.};
            let height=height+if create && schedule.is_none(){32.}else{0.}+54.;
            let (rect,_)=ui.allocate_exact_size(vec2(if personal{320.}else{330.},height),Sense::hover());
            if personal {
                ui.painter().galley(rect.min+vec2(24.,14.),prompt,fg);
            }else {
                let title=match (broadcast,create) {
                    (true,true)=>tr("lng_group_call_start_as_header_channel","Начать трансляцию как..."),
                    (false,true)=>tr("lng_group_call_start_as_header","Начать видеочат как..."),
                    (true,false)=>tr("lng_group_call_join_as_header_channel","Смотреть трансляцию как..."),
                    (false,false)=>tr("lng_group_call_join_as_header","Войти в видеочат как..."),
                };
                heading(ui,rect,title);
                wrap(ui,rect.min+vec2(24.,48.),tr("lng_group_call_join_as_about","Выберите, хотите ли Вы участвовать от своего имени или от имени канала."),13.,282.,18.);
                let list=Rect::from_min_size(rect.min+vec2(0.,94.),vec2(rect.width(),56.*self.peers.len().min(5) as f32));
                let mut inner=ui.new_child(egui::UiBuilder::new().max_rect(list));
                inner.spacing_mut().item_spacing=Vec2::ZERO;
                crate::ui::scroll::vertical(&mut inner,"call-identities",false).max_height(list.height()).show(&mut inner,|ui|{
                    for peer in &self.peers{
                        let Some(id)=peer.id().bot_api_dialog_id()else{continue;};
                        let (row,_)=ui.allocate_exact_size(vec2(list.width(),56.),Sense::hover());
                        if alias(ui,app,row,peer,id==self.selected){self.selected=id;}
                    }
                });
            }
            if create && schedule.is_none(){
                let pattern=tr("lng_group_call_or_schedule","Можно также {link}.");
                let (prefix,suffix)=pattern.split_once("{link}").unwrap_or(("Можно также ","."));
                let link=if broadcast {tr("lng_group_call_schedule_channel","запланировать трансляцию")}
                    else {tr("lng_group_call_schedule","анонсировать видеочат")};
                let mut job=egui::text::LayoutJob::default();
                job.wrap.max_width=rect.width()-48.;
                for (text,tint) in [(prefix,fg),(link,color("windowActiveTextFg")),(suffix,fg)] {
                    job.append(text,0.,egui::TextFormat{font_id:FontId::proportional(13.),color:tint,..Default::default()});
                }
                let label=ui.painter().layout_job(job);
                let at=pos2(rect.left()+24.,rect.bottom()-60.-label.size().y);
                if crate::ui::appearance::paint_link(ui,at,label,prefix,link,None,fg) {
                    self.schedule=Some(Schedule::new());
                }
            }
            let action=if !personal {tr("lng_continue","Продолжить")}
                else if create {tr("lng_create_group_create","Создать")}
                else {tr("lng_group_call_join","Присоединиться")};
            let (done,cancel)=footer(ui,rect,action,true);
            let enter=personal && ui.input(|i|i.events.iter().any(|event|matches!(event,
                egui::Event::Key {key:egui::Key::Enter,pressed:true,repeat:false,..})));
            if cancel {decision=Decision::Cancel;}
            else if done || enter {
                if let Target::Group{join_as,..}=&mut self.target{*join_as=Some(self.selected);}
                decision=Decision::Start(self.target.clone());
            }
        });
        if modal.should_close(){Decision::Cancel}else{decision}
    }
}

#[cfg(test)]
mod flow_tests;

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn restriction_time_focuses_minutes_after_prefill_and_hours_if_empty(){
        let ctx=egui::Context::default();
        let _app=RAyugramApp::isolated(&ctx);
        let now=Local::now();
        let mut schedule=Schedule::starting(now.naive_local());
        for expected in [1usize,0]{
            if expected==0{schedule.hour.clear();}
            schedule.focus=true;
            let mut output=ctx.run_ui(Default::default(),|ui|{
                let id=ui.scope_id().with(("time",expected));
                let _=schedule.restriction_fields(ui,ui.min_rect().min,now);
                assert!(ui.memory(|m|m.has_focus(id)));
            });
            output.textures_delta.clear();
        }
    }
    #[test]
    fn scheduling_matches_desktop_next_hour_minimum_and_calendar_end(){
        let day=NaiveDate::from_ymd_opt(2026,12,15).unwrap();
        let time=|h,m|day.and_hms_opt(h,m,0).unwrap();
        assert_eq!(default_time(time(21,29)),time(22,0));
        assert_eq!(default_time(time(21,30)),time(23,0));
        assert_eq!(default_time(time(23,40)),time(1,0)+chrono::Duration::days(1));
        let now=time(12,0);
        assert!(when(now,now+chrono::Duration::seconds(11)).is_none());
        assert!(when(now,now+chrono::Duration::seconds(12)).is_some());
        assert!(when(now,time(23,59)+chrono::Duration::days(7)).is_some());
        assert!(when(now,time(0,0)+chrono::Duration::days(8)).is_none());
        assert_eq!(remaining(43*60+55),"43 минуты");
    }
}
