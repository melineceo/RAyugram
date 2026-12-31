//! Settings::AddTypeButton, MuteMenu::FillMuteMenu, PickMuteBox and MuteBox.
use super::{Category,Change,Page,State,Tone,Values,RAyugramApp as App,appearance,change_default,counted,exceptions,join,notifications,request_category,save,tone,tr};
use crate::{telegram::ChannelNotifyChange as PeerChange,ui::{
    assets::{MenuIcon,paint_icon}, chats::{menu_row,plural_ru,MenuClick},history_menu,peer_info,settings_privacy::security::{form,Decision},
    theme::{color,semibold},channel_settings::modal_footer_button,
}};
use eframe::egui::{self,vec2,Rect,Vec2,Align2,FontId,Sense};

pub(super) enum Prompt{
    Toggle(Category,bool,usize),
    Clear(Category,Vec<i64>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Target{
    pub category:Category,
    pub peer:Option<i64>,
}
impl Target{
    pub fn set_volume(self,app:&mut App,v:u8){
        let key=notifications::level_key(app.account.id,self.category,self.peer);
        app.settings.notifications.volumes.insert(key,v.clamp(1,100));
        save(app);
    }
    pub fn set(self,app:&mut App,state:&mut State,change:Change){
        match self.peer {
            Some(peer)=>{
                let update=match change{Change::Tone(t)=>PeerChange::Sound(t),Change::MuteUntil(v)=>PeerChange::MutedUntil(v)};
                if app.change_exception(peer,update) && (state.in_picker||state.picker.is_some()){state.adding=Some(peer);}
            }
            None=>if !app.notifications[self.category as usize].pending{request_category(app,self.category,Some(change))},
        }
    }
    fn period(self,app:&mut App,state:&mut State,seconds:i32){
        let until=if seconds==0{0}else{(chrono::Utc::now().timestamp()+i64::from(seconds)).min(i64::from(i32::MAX))as i32};
        self.set(app,state,Change::MuteUntil(until));
        if seconds>0{app.context.request_repaint_after(std::time::Duration::from_secs(seconds as u64));}
    }
}
pub(super) fn prompt(ui:&egui::Ui,app:&mut App,state:&mut State){
    let Some(mut prompt)=state.prompt.take()else{return};
    match &mut prompt{
        Prompt::Toggle(cat,enabled,count)=>{
            let (key,forms)=match cat{
                Category::Private=>("lng_notification_about_private_chats",["чата","чатов","чатов"]),
                Category::Groups=>("lng_notification_about_groups",["группы","групп","групп"]),
                Category::Channels=>("lng_notification_about_channels",["канала","каналов","каналов"]),
            };
            let name=plural_ru(*count as i32,forms[0],forms[1],forms[2]);
            let fallback=format!("Это изменение не затронет настройки для {{count}} {name} в списке исключений.");
            let text=counted(key,*count,[&fallback;3]).replace("**","");
            let mut switch=false;
            let mut view=false;
            let modal=join::dialog(ui,"notify-scope-confirm").show(ui.ctx(),|ui|{
                let galley=ui.painter().layout(text.clone(),FontId::proportional(14.),color("windowFg"),272.);
                let (r,_)=ui.allocate_exact_size(vec2(320.,124.+galley.size().y),Sense::hover());
                join::heading(ui,r,tr("lng_notification_exceptions_title","Исключения"));
                ui.painter().galley(r.min+vec2(24.,62.),galley,color("windowFg"));
                let bar=Rect::from_min_max(r.left_bottom()-vec2(0.,54.),r.max);
                switch=modal_footer_button(ui,bar,r.right()-10.,"ОК",true).0;
                let label=tr("lng_notification_exceptions_view","Посмотреть исключения");
                let width=ui.painter().layout_no_wrap(label.to_owned(),semibold(14.),color("windowFg")).size().x;
                view=modal_footer_button(ui,bar,r.left()+38.+width,label,true).0;
            });
            if view{state.page=Some(Page::Category(*cat));}
            else if switch && state.exceptions.for_category(*cat).values.as_ref().map(Vec::len)==Some(*count){
                change_default(app,*cat,*enabled);
            }else if !modal.should_close() && !switch { state.prompt=Some(prompt); }
        }
        Prompt::Clear(cat,snapshot)=>{
            match form::confirm(ui,"clear-notify-exceptions",tr("lng_notification_exceptions_clear","Удалить все исключения"),
                tr("lng_notification_exceptions_clear_sure","Удалить все исключения?"),tr("lng_notification_exceptions_clear_button","Удалить"),true,false,None){
                Decision::Stay=>state.prompt=Some(prompt),
                Decision::Cancel=>{},
                Decision::Ok=>{
                    let current=state.exceptions.for_category(*cat).values.iter().flatten().map(|entry|entry.chat.id).collect::<std::collections::HashSet<_>>();
                    state.exceptions.clearing=snapshot.iter().copied().filter(|id|current.contains(id)).collect();
                    exceptions::advance(app,state);
                }
            }
        }
    }
}

fn profile_item(category:Category)->(MenuIcon,&'static str) {
    match category {
        Category::Private=>(MenuIcon::Profile,tr("lng_context_view_profile","Показать профиль")),
        Category::Groups=>(MenuIcon::Info,tr("lng_context_view_group","Информация о группе")),
        Category::Channels=>(MenuIcon::Info,tr("lng_context_view_channel","Описание канала")),
    }
}

// PopupMenu starts 5 px to the right of the original click and does not follow the cursor.
pub(super) fn menu_anchor(response:&egui::Response,open:bool)->egui::Pos2{
    let key=response.id.with("mute-menu-pos");
    if open{
        let pointer=response.interact_pointer_pos().unwrap_or(response.rect.center());
        response.ctx.data_mut(|d|d.insert_temp(key,pointer+vec2(5.,0.)));
    }
    response.ctx.data(|d|d.get_temp::<egui::Pos2>(key)).unwrap_or(response.rect.center())
}

pub(super) fn menu(response:&egui::Response,app:&mut App,state:&mut State,target:Target,values:Values,open:bool,profile:bool){
    let on=values.until as i64<=chrono::Utc::now().timestamp();
    let silent=values.tone==Tone::None;
    let mut select=None;
    let mut open_tones=false;
    let mut open_picker=false;
    let mut show_profile=false;
    let mut duration=None;
    let anchor=menu_anchor(response,open);
    egui::Popup::menu(response).at_position(anchor).open_memory(open.then_some(egui::SetOpenCommand::Bool(true)))
        .frame(history_menu::history_popup_frame())
        .show(|ui|{
            let title=if on{"Выключить уведомления"}else{"Включить уведомления"};
            let sound_label=if silent{"Включить звук"}else{"Выключить звук"};
            let label="Выключить на время…";
            let (profile_icon,profile_label)=profile_item(target.category);
            ui.set_width(peer_info::menu_width(ui,if on{230.}else{220.},&[title,sound_label,label,if profile{profile_label}else{""}]));
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            let row=|ui:&mut egui::Ui,icon:MenuIcon,title:&str,ink:&'static str|{
                let r=menu_row(ui,app.assets.menu.get(&icon),title,color(ink));
                if r.menu_click(){ui.close();}
                r
            };
            if profile{
                show_profile=row(ui,profile_icon,profile_label,"windowFg").menu_click();
                history_menu::separator(ui);
            }
            open_tones=row(ui,MenuIcon::SoundSelect,"Выбрать звук","windowFg").menu_click();
            if row(ui,if silent{MenuIcon::SoundOn}else{MenuIcon::SoundOff},sound_label,"windowFg").menu_click(){
                select=Some(Change::Tone(if silent{Tone::Default}else{Tone::None}));
            }
            for &period in app.settings.notifications.mute_periods.get(&app.account.id.to_string()).into_iter().flatten().filter(|p|peer_info::MUTE_PERIODS.contains(p)){
                let r=row(ui,MenuIcon::MuteForAny,&format!("Выключить на {}",peer_info::mute_period_label(period)),"windowFg");
                ui.painter().text(r.rect.left_center()+vec2(27.,2.),Align2::CENTER_CENTER,peer_info::mute_period_short(period),semibold(8.),color("windowBoldFg"));
                if r.menu_click(){duration=Some(period);}
            }
            open_picker=row(ui,MenuIcon::MuteFor,label,"windowFg").menu_click();
            if row(ui,if on{MenuIcon::Mute}else{MenuIcon::Unmute},title,if on{"attentionButtonFg"}else{"boxTextFgGood"}).menu_click(){
                select=Some(Change::MuteUntil(if on{i32::MAX}else{0}));
            }
        });
    if show_profile && let Some(entry)=target.peer.and_then(|id|state.exceptions.lookup(id)){
        peer_info::open_link(app,entry.chat.clone());
    }
    if open_picker{state.mute=Some(Mute::new(target));}
    if open_tones{tone::open(app,state,target,values.tone,true);}
    if let Some(seconds)=duration{target.period(app,state,seconds);}
    if let Some(change)=select{target.set(app,state,change);}
}

impl Mute{
    pub(super) fn new(target:Target)->Self{ Self{target,period:900,custom:None} }
}
pub(super) struct Mute{
    target:Target,
    period:i32,
    custom:Option<[String;3]>,
}

use crate::ui::controls::time_parts::fields;
pub(super) fn mute(root:&egui::Ui,app:&mut App,state:&mut State){
    let Some(mut panel)=state.mute.take()else{return};
    let mut done=None;
    let mut close=false;
    // ConfirmBox handles Return, except while the nested menu owns the keyboard.
    let popup = egui::Popup::is_any_open(root.ctx());
    let submit = |ui: &egui::Ui| {
        !popup && ui.is_enabled() && !egui::Popup::is_any_open(ui.ctx())
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
    };
    let mut customize=false;
    if panel.custom.is_none(){
    let modal=join::dialog(root,"notify-mute-duration").show(root.ctx(),|ui|{
        ui.spacing_mut().item_spacing=Vec2::ZERO;
        let (r,_)=ui.allocate_exact_size(vec2(320.,302.),Sense::hover());
        join::heading(ui,r,"Выкл. уведомления на…");
        // infoTopBarMenu has a 48×54 hit area, a 42px ripple and an 8×20 mask.
        let dots=Rect::from_min_size(r.right_top()-vec2(48.,0.),vec2(48.,54.));
        let center=dots.center()-vec2(2.,0.);
        let more=ui.interact(dots,ui.scope_id().with("options"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let icon=appearance::source_texture(ui,include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots@2x.png"));
        if more.hovered() || egui::Popup::is_id_open(ui.ctx(),egui::Popup::default_response_id(&more)){
            ui.painter().circle_filled(center,21.,color("windowBgOver"));
        }
        paint_icon(ui.painter(),&icon,Rect::from_center_size(center,vec2(8.,20.)),color(if more.hovered(){"boxTitleCloseFgOver"}else{"boxTitleCloseFg"}));
        egui::Popup::menu(&more).at_position(menu_anchor(&more,more.clicked())).frame(history_menu::history_popup_frame()).show(|ui|{
            ui.set_width(156.);
            if menu_row(ui,Some(&appearance::source_texture(ui,icon!("customize"))),"Настроить",color("windowFg")).menu_click(){customize=true;ui.close();}
        });
        let area=Rect::from_min_max(r.min+vec2(24.,48.),r.max-vec2(24.,54.));
        let mut wheel=ui.new_child(egui::UiBuilder::new().max_rect(area));
        peer_info::duration_wheel(&mut wheel,&mut panel.period);
        let (ok,cancel)=join::footer(ui,r,"Выключить",true);
        if ok || submit(ui) {done=Some((panel.period,true));}
        close=cancel;
    });
    close |= !popup && modal.should_close();
    if customize{
        panel.custom=Some(["0".into(),"8".into(),"0".into()]);
        root.ctx().request_repaint();
    }
    }else if let Some(fields_state)=&mut panel.custom{
        let mut back=false;
        let modal=join::dialog(root,"notify-mute-custom").show(root.ctx(),|ui|{
            let confirm = submit(ui);
            let (r,_)=ui.allocate_exact_size(vec2(320.,197.),Sense::hover());
            join::heading(ui,r,"Выкл. уведомления на…");
            let seconds=fields(ui,r,fields_state);
            let (ok,cancel)=join::footer(ui,r,if seconds==0{"Включить"}else{"Выключить"},true);
            if ok || confirm {done=Some((seconds,false));}
            back=cancel;
        });
        if back || (!popup && modal.should_close()){panel.custom=None;}
    }
    if let Some((seconds,remember))=done{
        if remember{app.remember_mute_period(seconds);}
        panel.target.period(app,state,seconds);
    }else if !close{state.mute=Some(panel);}
}
