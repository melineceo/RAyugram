//! EditMessagesPrivacyBox and the non-linear price scale from edit_privacy_box.cpp.
use eframe::egui::{self,Align2,FontId,Sense,vec2};
use crate::{app::RAyugramApp,telegram::{archive_preferences::{Messages,Change,Limits},settings_privacy::{Snapshot,Key,Exception}},
    ui::{appearance::{divider_text,subsection_title,no_icon_settings_row},archive_preferences,
        chats::{plural_ru,decimal_count},controls,theme::color}};
use super::editor::{Draft,frame,premium,radio};

pub(super) fn label(value:Messages)->String{
    match value{
        Messages::Everyone=>"Все",Messages::Premium=>"Контакты и Premium",
        Messages::Stars(_)=>"Платные"
    }.into()
}

#[derive(Default)]
pub(super) struct BoxState{
    current:Option<Messages>,
    price:i64,
    values:Vec<i64>,
    pending:bool,
}
#[derive(PartialEq,Eq)]
pub(super) enum Intent{Stay,Pick,Close,Retry,Premium}

pub(in crate::ui) fn prices(max:i64,saved:i64)->Vec<i64>{
    let mut values=vec![];
    // 1..99 by ones, 100..990 by tens, then by hundreds. Keep legacy
    // prices between two steps when reopening a saved selection.
    for (begin,end,step) in [(1,99,1),(100,990,10),(1000,max,100)]{
        values.extend((begin..=max.min(end)).step_by(step).take(65_530-values.len()));
    }
    values.push(max);
    if saved>0 {values.push(saved);}
    values.sort_unstable();values.dedup();values
}

impl BoxState{
    pub(super) fn charged(&self)->bool{matches!(self.current,Some(Messages::Stars(_)))}
    fn slider(&mut self,ui:&mut egui::Ui,limits:Limits){
        ui.add_space(6.);
        subsection_title(ui,"Стоимость одного сообщения");
        let n=self.price as i32;
        let caption=format!("{} {}",decimal_count(n),plural_ru(n,"звезда","звезды","звёзд"));
        let (line,_)=ui.allocate_exact_size(vec2(ui.available_width(),20.),Sense::hover());
        let font=FontId::proportional(13.);
        ui.painter().text(line.left_center()+vec2(24.,0.),Align2::LEFT_CENTER,"1",font.clone(),color("windowSubTextFg"));
        ui.painter().text(line.right_center()-vec2(24.,0.),Align2::RIGHT_CENTER,decimal_count(limits.max as i32),font.clone(),color("windowSubTextFg"));
        ui.painter().text(line.center(),Align2::CENTER_CENTER,caption,font,color("windowActiveTextFg"));
        ui.add_space(4.);
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(24,0)).show(ui,|ui|{
            let mut at=self.values.binary_search(&self.price).unwrap_or(0) as u16;
            let last=self.values.len().saturating_sub(1) as u16;
            if controls::settings_slider(ui,ui.scope_id().with("message-price"),&mut at,0..=last,last>0).changed(){
                self.price=self.values[at as usize];self.current=Some(Messages::Stars(self.price));
            }
        });
        ui.add_space(12.);
        let amount=(self.price as f64*limits.withdraw).round()/100.;
        let percent=limits.commission as f64/10.;
        divider_text(ui,&format!("Вы получите {percent}% от выбранной суммы (~\u{24}{amount:.2}) за каждое входящее сообщение."));
    }
    pub(super) fn show(&mut self,root:&egui::Ui,app:&mut RAyugramApp,free:Option<&Snapshot>,error:Option<&String>,saving_fee:bool)->Intent{
        if self.pending && app.archive_preferences.pending.is_none(){
            self.pending=false;
            if app.archive_preferences.error.is_none(){return Intent::Close;}
        }
        let global=&app.archive_preferences;
        let limits=global.settings.as_ref().and_then(|p|p.limits).unwrap_or_default();
        let allowed=premium(app)||limits.premium_free;
        if let Some(p)=&global.settings && self.current.is_none(){
            let current=if allowed{p.messages}else{Messages::Everyone};
            self.current=Some(current);
            self.price=match current{Messages::Stars(n)=>n,_=>10.min(limits.max)};
            self.values=prices(limits.max,self.price);
        }
        let mut result=Intent::Stay;
        let mut reload=false;
        let ready=global.settings.is_some() && global.error.is_none() && global.pending.is_none() && !saving_fee;
        let (save,back)=frame(root,"messages-privacy","Сообщения",if allowed{"Сохранить"}else{"Готово"},ready,|ui|{
            if let Some(msg)=&global.error{
                divider_text(ui,msg);
                reload=no_icon_settings_row(ui,"Повторить",None,true).clicked();
                return;
            }
            if self.current.is_none(){
                ui.vertical_centered(|ui|ui.spinner());return;
            }
            if self.pending{ui.disable();}
            ui.add_space(9.);
            subsection_title(ui,"Кто может отправлять мне сообщения");
            if radio(ui,"Все",self.current==Some(Messages::Everyone),38.){self.current=Some(Messages::Everyone);}
            if radio(ui,"Контакты и Premium-подписчики",self.current==Some(Messages::Premium),38.){
                if allowed{self.current=Some(Messages::Premium);}else{result=Intent::Premium;}
            }
            ui.add_space(7.);
            divider_text(ui,"Вы можете запретить входящие сообщения от пользователей, которых нет в Вашем списке контактов и которым Вы не писали сами.");
            if limits.paid{
                ui.add_space(7.);
                if radio(ui,"Сообщения за звёзды",self.charged(),38.){
                    if allowed{self.current=Some(Messages::Stars(self.price));}else{result=Intent::Premium;}
                }
                ui.add_space(7.);
                divider_text(ui,"Вы сможете брать плату за входящие сообщения от пользователей, которых нет в Вашем списке контактов, и тех, кто пишет Вам первым.");
                if self.charged(){
                    self.slider(ui,limits);
                    ui.add_space(6.);
                    subsection_title(ui,"Добавить исключения");
                    let label=free.map(|s|Draft::new(Key::NoPaidMessages,s).count_text(app,s,Exception::Always));
                    if no_icon_settings_row(ui,"Бесплатная отправка",label.as_deref(),free.is_some()&&!saving_fee&&!app.ayu.streamer_mode).clicked(){result=Intent::Pick;}
                    if let Some(err)=error{
                        divider_text(ui,err);
                        if no_icon_settings_row(ui,"Повторить",None,true).clicked(){result=Intent::Retry;}
                    }
                    ui.add_space(6.);
                    divider_text(ui,"Вы можете добавить пользователей или целые группы, которые смогут писать Вам бесплатно.");
                }
            }
            if !allowed && no_icon_settings_row(ui,"Telegram Premium",None,true).clicked(){result=Intent::Premium;}
        });
        if reload{
            self.current=None;archive_preferences::request(app,None);
        }else if back && !self.pending{return Intent::Close;}
        else if save && ready{
            if let (Some(value),Some(previous))=(self.current,global.settings.as_ref().map(|v|v.messages))
                && value!=previous && allowed{
                self.pending=true;
                archive_preferences::request(app,Some(Change::Messages{previous,value}));
            }else{return Intent::Close;}
        }
        result
    }
}

#[test]
fn retains_intermediate_prices_and_caps_the_cloud_scale(){
    let values=prices(35_000,1037);
    assert_eq!(&values[97..102],&[98,99,100,110,120]);
    assert!(values.windows(4).any(|v|v==[990,1000,1037,1100]));
    assert_eq!(values.last(),Some(&35_000));
    assert_eq!(prices(3,2),vec![1,2,3]);
    assert!(prices(i64::MAX,9999).len()<=u16::MAX as usize);
}
