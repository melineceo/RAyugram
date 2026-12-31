//! Privacy boxes and their drafts, corresponding to EditPrivacyBox.
//! A nested P2P box owns its own draft. Closing it must not reload or
//! accidentally save the caller's unsaved rules.
use crate::{
    app::RAyugramApp,
    telegram::archive_preferences::{Preferences,Change},
    ui::archive_preferences,
    telegram::{Command, settings_privacy::{Audience,Edit,Exception,Key,Snapshot,Special,Who}},
    ui::{appearance::{self,divider_bar,divider_text,no_icon_settings_row,source_settings_row,subsection_title},
         calls::join, scroll,theme::color},
};
use eframe::egui::{self,Align2,FontId,Sense,Vec2,vec2};
use std::collections::BTreeMap;
use super::exceptions::Picker;

#[derive(Default)]
pub struct State {
    rules:BTreeMap<Key, Snapshot>,
    pending:BTreeMap<Key, (u64,bool)>,
    errors:BTreeMap<Key,String>,
    stack:Vec<Editor>,
    pub(super) picker:Option<Picker>,
    messages:Option<super::messages::BoxState>,
}

struct Editor {
    key:Key,
    draft:Option<Draft>,
    discover:Option<Audience>,
    submitted:bool,
    global:Option<Preferences>,
    global_write:bool,
    photo: Option<Box<super::photo::PublicPhoto>>,
}

#[derive(Clone,Debug)]
pub(super) struct Draft {
    pub key:Key,
    pub audience:Audience,
    pub exceptions:indexmap::IndexMap<Who,Exception>,
    pub special:Special,
}

impl Draft {
    pub(super) fn new(key:Key,snapshot:&Snapshot)->Self{
        let mut special=snapshot.special();
        if snapshot.audience()==Audience::Everyone{
            if key==Key::Invites{special.premiums=true;}
            if key==Key::Gifts && special.bots.is_none(){special.bots=Some(Exception::Always);}
        }
        Self{key,audience:snapshot.audience(),exceptions:snapshot.exceptions(),special}
    }
    fn shows(&self,side:Exception)->bool{
        matches!(self.key, Key::NoPaidMessages) ||
            !matches!((side,self.audience),
                (Exception::Always,Audience::Everyone)|(Exception::Never,Audience::Nobody))
    }
    fn edit(&self,snapshot:&Snapshot)->Option<Edit>{
        let mut effective=self.exceptions.clone();
        effective.retain(|_,side|self.shows(*side));
        let mut special=self.special;
        if !self.shows(Exception::Always){special.premiums=false;}
        if special.bots.is_some_and(|side|!self.shows(side)){special.bots=None;}
        Edit::between(snapshot,self.audience,&effective,special)
    }
    pub(super) fn label(&self,side:Exception)->&'static str{
        let always=side==Exception::Always;
        match self.key{
            Key::NoPaidMessages=>"Бесплатная отправка",
            Key::Phone|Key::LastSeen|Key::Birthday|Key::Music|Key::About|Key::Photo=>
                if always{"Всегда показывать"}else{"Всегда скрывать"},
            _=>if always{"Всегда разрешать"}else{"Всегда запрещать"},
        }
    }
    pub(super) fn count_text(&self,app:&RAyugramApp,snapshot:&Snapshot,side:Exception)->String{
        let mut n=0i32;
        for (who,value) in &self.exceptions {
            if *value!=side {continue;}
            let weight=if let Who::Participants(id)=who{
                app.chats.iter().chain(&app.archived_chats)
                    .find(|c|c.kind==crate::model::ChatKind::Group && super::exceptions::ident(c.id)==Some(Who::Participants(*id)))
                    .and_then(|c|c.members_count).unwrap_or_else(||snapshot.weight(*who))
            }else{1};
            n=n.saturating_add(weight);
        }
        let special=if self.special.premiums && side==Exception::Always{Some("Premium-пользователи")}
            else if self.special.bots==Some(side){Some("Мини-приложения")}else{None};
        if n<=0{return special.unwrap_or("Добавить").to_owned();}
        let count=format!("{n} {}",crate::ui::chats::plural_ru(n,"пользователь","пользователя","пользователей"));
        if let Some(extra)=special{format!("{extra} и {count}")}else{count}
    }
}

impl State {
    pub(super) fn open_messages(&mut self){
        self.messages=Some(Default::default());
    }
    pub(crate) fn open(&mut self,key:Key){
        if self.stack.last().is_some_and(|e|e.key==key){return;}
        self.errors.remove(&key);
        self.stack.push(Editor{key,draft:self.rules.get(&key).map(|s|Draft::new(key,s)),
            discover:self.rules.get(&Key::FindByPhone).map(Snapshot::audience),submitted:false,global:None,global_write:false,photo:(key==Key::Photo).then(Box::default)});
    }
    pub fn title(&self)->Option<&'static str>{self.stack.last().map(|e|e.key.title())}
    pub fn leave(&mut self){
        self.picker=None;
        self.messages=None;
        self.stack.clear();
        self.errors.clear();
        self.rules.clear();
        self.pending.retain(|_,(_,write)|*write);
    }
    pub fn back(&mut self)->bool{
        if self.picker.take().is_some()||self.messages.take().is_some(){return true;}
        if self.stack.last_mut().is_some_and(|e|e.submitted||e.photo.as_mut().is_some_and(|photo|photo.cancel_crop())){return true;}
        self.stack.pop().is_some()
    }
    pub(super) fn summary(&self,key:Key)->Option<String>{
        self.rules.get(&key).map(|s|s.summary(key))
    }
    fn request(&mut self,app:&mut RAyugramApp,key:Key,edit:Option<Edit>){
        if self.pending.contains_key(&key){return;}
        let id=app.next_request_id();
        self.pending.insert(key,(id,edit.is_some()));
        self.errors.remove(&key);
        app.send(Command::Privacy{account:app.account.id,generation:app.auth_generation,id,key,edit});
    }
    pub(super) fn refresh(&mut self,app:&mut RAyugramApp,keys:impl IntoIterator<Item=Key>){
        for key in keys{
            if self.pending.len()>=3 {break;}
            if !self.rules.contains_key(&key)&&!self.errors.contains_key(&key)&&!self.pending.contains_key(&key){
                self.request(app,key,None);
            }
        }
    }
    pub fn apply(&mut self,id:u64,key:Key,result:Result<Snapshot,String>){
        let Some(&(expected,write))=self.pending.get(&key)else{return;};
        if id!=expected{return;}
        self.pending.remove(&key);
        match result{
            Ok(s)=>{
                self.errors.remove(&key);
                self.rules.insert(key,s);
            }
            Err(err)=>{self.errors.insert(key,err);}
        }
        if write && let Some(e)=self.stack.last_mut()
            && e.submitted && !e.global_write && e.keys().contains(&key)
            && e.keys().iter().all(|k|!self.pending.contains_key(k)){
            if e.keys().iter().any(|k|self.errors.contains_key(k)){e.submitted=false;}
            else if !e.photo_edit(){self.stack.pop();}
        }
    }
}

impl Editor {
    fn photo_edit(&self)->bool {
        self.photo.as_ref().is_some_and(|p|p.changed())&&self.draft.as_ref().is_some_and(super::photo::visible)
    }
    fn keys(&self)->Vec<Key>{
        if self.key==Key::Phone {vec![self.key,Key::FindByPhone]} else {vec![self.key]}
    }
}

#[derive(Default)]
enum Action {
    #[default]
    Stay,Back,Save,Retry(Key),RetryGlobal,Pick(Exception),Child(Key),Premium,
}

pub(in crate::ui) fn overlay(root:&egui::Ui,app:&mut RAyugramApp){
    let mut state=std::mem::take(&mut app.privacy);
    if let Some(mut picker)=state.picker.take(){
        match picker.show(root,app){
            super::exceptions::Outcome::Stay=>state.picker=Some(picker),
            super::exceptions::Outcome::Cancel=>(),
            super::exceptions::Outcome::Save(draft)=>{
                if draft.key==Key::NoPaidMessages {
                    if let Some(edit)=state.rules.get(&draft.key).and_then(|snapshot|draft.edit(snapshot)){
                        state.request(app,draft.key,Some(edit));
                    }
                }else if let Some(e)=state.stack.last_mut(){e.draft=Some(draft);}
            }
        }
    }else if let Some(mut messages)=state.messages.take(){
        use super::messages::Intent;
        let free=Key::NoPaidMessages;
        let result=messages.show(root,app,state.rules.get(&free),state.errors.get(&free),state.pending.contains_key(&free));
        if messages.charged(){state.refresh(app,[free]);}
        match result {
            Intent::Premium=>app.open_settings(crate::ui::SettingsPage::Premium),
            Intent::Close=>(),
            _=>{
                if result==Intent::Pick && let Some(snapshot)=state.rules.get(&free){
                    crate::ui::directory::refresh_contacts(app);
                    state.picker=Some(Picker::new(&Draft::new(free,snapshot),Exception::Always,snapshot,app));
                }else if result==Intent::Retry{state.request(app,free,None);}
                state.messages=Some(messages);
            }
        }
    }else if let Some(mut e)=state.stack.pop(){
        let key=e.key;
        let has_global=matches!(key,Key::Gifts|Key::LastSeen);
        if has_global {
            let cloud=&app.archive_preferences;
            if e.global.is_none(){e.global=cloud.settings.clone();}
            if e.global_write && cloud.pending.is_none() && !e.keys().iter().any(|k|state.pending.contains_key(k)){
                e.submitted=false;e.global_write=false;
                if cloud.error.is_none()&&e.keys().iter().all(|k|!state.errors.contains_key(k)){app.privacy=state;return;}
            }
            if cloud.pending.is_none()&&cloud.settings.is_none()&&cloud.error.is_none(){archive_preferences::request(app,None);}
        }
        for k in e.keys(){state.refresh(app,[k]);}
        if key==Key::Calls{state.refresh(app,[Key::P2P]);}
        if e.draft.is_none(){e.draft=state.rules.get(&key).map(|s|Draft::new(key,s));}
        if key==Key::Phone&&e.discover.is_none(){e.discover=state.rules.get(&Key::FindByPhone).map(Snapshot::audience);}
        let photo_edit=e.photo_edit();
        if let Some(photo)=&mut e.photo {
            if e.submitted && !state.pending.contains_key(&key) && photo_edit && !photo.saving{photo.save(app);}
            match photo.poll(app,e.draft.as_ref().is_some_and(super::photo::visible)){
                Some(true)=>{app.privacy=state;return;}
                Some(false)=>e.submitted=false,
                None=>(),
            }
            if photo.show_crop(root,app){state.stack.push(e);app.privacy=state;return;}
        }
        let decision=e.show(root,app,&state);
        let mut keep=true;
        match decision{
            Action::Stay=>(),
            Action::Back=>keep=false,
            Action::Child(child)=>{state.stack.push(e);state.open(child);app.privacy=state;return;}
            Action::Premium=>{keep=false;state.leave();app.open_settings(crate::ui::SettingsPage::Premium);}
            Action::RetryGlobal=>{e.global=None;archive_preferences::request(app,None);}
            Action::Retry(k)=>{state.errors.remove(&k);state.rules.remove(&k);e.draft=None;e.discover=None;state.request(app,k,None);}
            Action::Pick(side)=>{
                if let (Some(draft),Some(snapshot))=(&e.draft,state.rules.get(&key)){
                    crate::ui::directory::refresh_contacts(app);
                    state.picker=Some(Picker::new(draft,side,snapshot,app));
                }
            }
            Action::Save=>{
                let mut edits=Vec::new();
                if let (Some(draft),Some(snapshot))=(&e.draft,state.rules.get(&key))
                    && let Some(edit)=draft.edit(snapshot){edits.push((key,edit));}
                if key==Key::Phone && let (Some(choice),Some(s))=(e.discover,state.rules.get(&Key::FindByPhone))
                    && let Some(edit)=Edit::between(s,choice,&s.exceptions(),s.special()){edits.push((Key::FindByPhone,edit));}
                let change=match (key,&app.archive_preferences.settings,&e.global) {
                    (Key::Gifts,Some(old),Some(new)) if old.gifts!=new.gifts=>Some(Change::Gifts{previous:old.gifts,value:new.gifts}),
                    (Key::LastSeen,Some(old),Some(new)) if old.hide_read_marks!=new.hide_read_marks=>Some(Change::ReadMarks{previous:old.hide_read_marks,hidden:new.hide_read_marks}),
                    _=>None
                };
                e.global_write=change.is_some();
                if change.is_some(){archive_preferences::request(app,change);}
                e.submitted=!edits.is_empty() || e.global_write || e.photo_edit();keep=e.submitted;
                for (key,edit) in edits {state.request(app,key,Some(edit));}
            }
        }
        if keep{state.stack.push(e);}
    }
    app.privacy=state;
}

pub(in crate::ui) fn radio(ui:&mut egui::Ui,label:&str,selected:bool,height:f32)->bool{
    let (r,hit)=ui.allocate_exact_size(vec2(ui.available_width(),height),Sense::click());
    let center=r.left_center()+vec2(if height==36.{32.}else{33.},0.);
    crate::ui::controls::paint_radio(ui,hit.id.with(label),center,selected);
    ui.painter().text(center+vec2(24.,0.),Align2::LEFT_CENTER,label,FontId::proportional(14.),color("windowFg"));
    hit.widget_info(||egui::WidgetInfo::selected(egui::Role::RadioButton,true,selected,label));
    hit.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

pub(super) fn frame(root:&egui::Ui,id:&'static str,title:&str,action:&str,ready:bool,
                    content:impl FnOnce(&mut egui::Ui))->(bool,bool){
    let mut buttons=(false,false);
    let resp=join::dialog(root,id).show(root.ctx(),|ui|{
        let width=364f32.min((root.max_rect().width()-20.).max(1.));
        ui.set_width(width);
        ui.spacing_mut().item_spacing=Vec2::ZERO;
        let (header,_)=ui.allocate_exact_size(vec2(width,48.),Sense::hover());
        join::heading(ui,header,title);
        let view=scroll::vertical(ui,(id,title),false)
            .max_height((root.max_rect().height()-122.).max(1.))
            .auto_shrink([false,true]).show(ui,|ui| {
                ui.set_width(width);
                ui.push_id((id,title),content);
            });
        scroll::overlay(ui,&view,scroll::Kind::Dialogs);
        let (footer,_)=ui.allocate_exact_size(vec2(width,54.),Sense::hover());
        if view.state.clamped_offset().y>0. {
            ui.painter().hline(header.x_range(),header.bottom(),(1.,color("shadowFg")));
        }
        if view.inner_rect.height()+view.state.clamped_offset().y<view.content_size.y-0.5{
            ui.painter().hline(footer.x_range(),footer.top(),(1.,color("shadowFg")));
        }
        if action=="Готово"{
            buttons=(crate::ui::channel_settings::modal_footer_button(ui,footer,footer.right()-10.,action,ready).0,false);
        }else{buttons=join::footer(ui,footer,action,ready);}
    });
    if resp.should_close(){(false,true)}else{buttons}
}

fn question(ui:&mut egui::Ui,label:&str){
    let mut job=egui::text::LayoutJob::simple(label.into(),crate::ui::theme::semibold(14.),color("windowActiveTextFg"),(ui.available_width()-32.).max(1.));
    job.sections[0].format.line_height=Some(19.);
    let galley=ui.painter().layout_job(job);
    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),galley.size().y+16.),Sense::hover());
    ui.painter().galley(r.min+vec2(22.,7.),galley,color("windowActiveTextFg"));
}

fn title(key:Key)->&'static str{
    match key {
        Key::Phone=>"Конфиденциальность номера",
        Key::Invites=>"Группы и каналы",
        Key::About=>"Раздел «О себе»",
        _=>key.title()
    }
}

fn labels(key:Key,audience:Audience)->(&'static str,&'static str){
    let shared="Вы можете добавить пользователей или целые группы в список исключений из настроек выше.";
    match key {
        Key::Calls=>("Кто может звонить мне","Этим пользователям будет разрешено или запрещено звонить Вам независимо от настроек выше."),
        Key::P2P=>("Использовать peer-to-peer для звонков","Звонки через Peer-to-Peer будут использоваться или не использоваться для этих пользователей независимо от настроек выше."),
        Key::Phone=>("Кто видит мой номер телефона","Эти исключения будут работать всегда, независимо от настроек выше."),
        Key::LastSeen=>("Кто видит время последнего захода",shared),
        Key::Birthday=>("Кто видит мой день рождения","Эти пользователи смогут или не смогут видеть день рождения в Вашем профиле независимо от настроек выше."),
        Key::Voice=>("Кто может отправлять мне голосовые и видеосообщения","Этим пользователям будет разрешено или запрещено отправлять Вам голосовые и видеосообщения независимо от настроек выше."),
        Key::Invites=>("Кто может приглашать меня в группы и каналы","Этим пользователям будет разрешено или запрещено добавлять Вас в группы и каналы независимо от настроек выше."),
        Key::Gifts=>("Подарки от кого будут по умолчанию отображаться в профиле",shared),
        Key::Photo=>("Кто видит фото в моём профиле",match audience{
            Audience::Everyone=>"Вы можете добавить пользователей или целые группы, которые не будут видеть фотографию в Вашем профиле.",
            Audience::Nobody=>"Вы можете добавить пользователей или целые группы, которые будут видеть фотографию в Вашем профиле.",
            _=>"Эти исключения будут работать всегда, независимо от настроек выше.",
        }),
        Key::Music=>("Кто видит мою сохранённую музыку","Эти пользователи смогут или не смогут просматривать музыку в Вашем профиле независимо от настроек выше."),
        Key::About=>("Кто видит раздел «О себе» в моём профиле","Эти пользователи смогут или не смогут просматривать раздел «О себе» в Вашем профиле независимо от настроек выше."),
        Key::Forwards=>("Кто может ссылаться на мой аккаунт при пересылке сообщений","Эти исключения будут работать всегда, независимо от настроек выше."),
        Key::NoPaidMessages|Key::FindByPhone=>(key.title(),shared)
    }
}

pub(super) fn premium(app:&RAyugramApp)->bool{
    app.profile.as_ref().map_or(app.account.premium,|profile|profile.premium)
}

impl Editor{
    fn show(&mut self,root:&egui::Ui,app:&mut RAyugramApp,state:&State)->Action{
        let key=self.key;
        let problem=self.keys().into_iter().find_map(|k|state.errors.get(&k).map(|e|(k,e.clone())));
        let cloud=matches!(key,Key::Gifts|Key::LastSeen);
        let ready=!self.submitted && self.draft.is_some() && problem.is_none()
            && (key!=Key::Phone || self.discover.is_some())
            && self.photo.as_ref().is_none_or(|p|p.ready())
            && (!cloud || (self.global.is_some() && app.archive_preferences.pending.is_none() && app.archive_preferences.error.is_none()));
        let mut next=Action::Stay;
        let (save,back)=frame(root,"privacy-editor",title(key),"Сохранить",ready,|ui|{
            if let Some((k,error))=problem{
                divider_text(ui,&error);
                if no_icon_settings_row(ui,"Загрузить актуальные правила",None,true).clicked(){next=Action::Retry(k);}
                return;
            }
            if cloud && let Some(error)=&app.archive_preferences.error{
                divider_text(ui,error);
                if no_icon_settings_row(ui,"Повторить",None,true).clicked(){next=Action::RetryGlobal;}
                return;
            }
            let Some(draft)=self.draft.as_mut() else{
                ui.vertical_centered(|ui|{ui.add_space(12.);ui.spinner();ui.add_space(12.);});return;
            };
            let Some(snapshot)=state.rules.get(&key)else{return;};
            if self.submitted{ui.disable();}
            let is_premium=premium(app);
            let (header,description)=labels(key,draft.audience);
            if key==Key::Forwards{
                ui.add_space(6.);
                crate::ui::chats::privacy_forward_preview(ui,app,draft.audience);
                ui.add_space(4.);
            }
            if key==Key::Gifts && let Some(settings)=&mut self.global{
                if appearance::toggle_row(ui,"Значок подарка в чатах",&mut settings.gifts.display,true) && !is_premium{
                    settings.gifts.display=false;next=Action::Premium;
                }
                ui.add_space(6.);
                divider_text(ui,"Отображать значок подарка в поле ввода сообщения у обоих участников во всех чатах.");
            }
            ui.add_space(6.);
            question(ui,header);
            for level in [Audience::Everyone,Audience::Contacts,Audience::CloseFriends,Audience::Nobody]{
                if level==Audience::CloseFriends && snapshot.audience()!=level{continue;}
                let label=if key==Key::P2P && level==Audience::Nobody{"Не использовать"}else{level.label()};
                if radio(ui,label,draft.audience==level,36.){
                    if key==Key::Voice && !is_premium && level!=Audience::Everyone{next=Action::Premium;}
                    else{draft.audience=level;}
                }
            }
            ui.add_space(8.);
            match key{
                Key::P2P=>divider_text(ui,"Если выключить peer-to-peer, все звонки будут идти через серверы Telegram. Собеседник не сможет узнать Ваш IP-адрес, но качество звука и видео может ухудшиться."),
                Key::LastSeen=>divider_text(ui,"Без подписки Premium Вы не будете видеть появление в сети и время последнего захода пользователей, от которых скрыли свои. Вместо точного времени будет видно примерное значение (недавно, на этой неделе, в этом месяце)."),
                Key::Phone=>phone(ui,app,draft.audience,&mut self.discover),
                Key::Forwards=>divider_text(ui,"В отправленных Вами сообщениях не будет ссылки на Ваш аккаунт, если переслать их в другой чат."),
                Key::Photo=>{
                    divider_bar(ui);
                    if let Some(photo)=self.photo.as_mut()&&super::photo::visible(draft){photo.rows(ui,app);}
                }
                _=>divider_bar(ui),
            }
            ui.add_space(10.);
            subsection_title(ui,"Добавить исключения");
            let mut hidden=0.;
            for side in [Exception::Always,Exception::Never]{
                if !draft.shows(side){hidden+=38.;continue;}
                let count=draft.count_text(app,snapshot,side);
                if no_icon_settings_row(ui,draft.label(side),Some(&count),!app.ayu.streamer_mode).clicked(){next=Action::Pick(side);}
            }
            ui.add_space(6.);
            divider_text(ui,description);
            if key==Key::Calls{
                ui.add_space(10.);
                subsection_title(ui,"Peer-to-peer");
                if source_settings_row(ui,include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/network@2x.png"),
                    "Использовать peer-to-peer",state.summary(Key::P2P).as_deref(),true).clicked(){next=Action::Child(Key::P2P);}
                ui.add_space(5.);
            }
            if key==Key::LastSeen && let Some(settings)=&mut self.global
                && (draft.audience!=Audience::Everyone || draft.exceptions.values().any(|v|*v==Exception::Never)){
                ui.add_space(6.);
                appearance::toggle_row(ui,"Скрывать время прочтения",&mut settings.hide_read_marks,true);
                ui.add_space(6.);
                divider_text(ui,"Если включено, пользователи, от которых Вы скрыли время последнего захода, не смогут видеть, во сколько Вы прочли их сообщения. Вы также не будете видеть, во сколько они прочли Ваши (если у Вас нет Telegram Premium).\n\nЭта настройка не распространяется на сообщения в группах.");
            }
            if key==Key::Gifts && let Some(settings)=&mut self.global{
                ui.add_space(9.);
                subsection_title(ui,"Разрешённые подарки");
                for (flag,label) in settings.gifts.blocked.iter_mut().zip(["Редкие","Обычные","Уникальные","От каналов","Telegram Premium"]){
                    let mut allowed=!*flag || !is_premium;
                    if appearance::toggle_row(ui,label,&mut allowed,true){
                        if is_premium{*flag=!allowed;}else{next=Action::Premium;}
                    }
                }
                ui.add_space(6.);
                divider_text(ui,"Вы можете выбрать категории подарков, которые другие пользователи смогут Вам отправлять.");
            }
            // In EditPrivacyBox the hidden exception row contributes to the
            // preferred height but doesn't create a scrollable blank row.
            let free=(root.max_rect().height()-122.-(ui.cursor().top()-ui.max_rect().top())).max(0.);
            ui.add_space(free.min(hidden));
        });
        if self.submitted{Action::Stay}else if back{Action::Back}else if save && ready{Action::Save}else{next}
    }
}

fn phone(ui:&mut egui::Ui,app:&mut RAyugramApp,visible:Audience,discover:&mut Option<Audience>){
    const WARNING:&str="Пользователи, которые уже знают Ваш номер и сохранили его в телефонную книгу, будут видеть его и в Telegram.";
    if visible==Audience::Nobody && *discover==Some(Audience::Contacts){
        divider_text(ui,"Пользователи, которые сохранили Ваш номер в телефонную книгу, будут видеть его в Telegram, только если Вы добавили их в контакты.");
    }else if !app.ayu.streamer_mode && let Some(phone)=app.profile.as_ref().and_then(|p|p.phone.as_deref()).filter(|v|!v.is_empty()){
        let link=format!("https://t.me/+{}",phone.trim_start_matches('+'));
        if appearance::divider_text_with_inline_link(ui,&format!("{WARNING}\n\nПо этой ссылке открывается чат с Вами:\n"),&link,""){
            ui.ctx().copy_text(link);app.suggestion.link_copied();
        }
    }else{divider_text(ui,WARNING);}
    if visible==Audience::Nobody{
        ui.add_space(8.);
        subsection_title(ui,"Кто может найти меня по номеру");
        for option in [Audience::Everyone,Audience::Contacts]{
            if radio(ui,option.label(),*discover==Some(option),36.) && discover.is_some(){*discover=Some(option);}
        }
        ui.add_space(8.);divider_bar(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_tl_types::{types as t,enums::PrivacyRule as Rule};

    fn local_rules()->Snapshot{
        Snapshot{rules:vec![
            t::PrivacyValueAllowUsers{users:vec![3]}.into(),
            t::PrivacyValueDisallowUsers{users:vec![7]}.into(),
            Rule::PrivacyValueAllowContacts,
        ],..Default::default()}
    }

    #[test]
    fn p2p_back_keeps_parent_and_duplicate_open_does_not_add_a_layer() {
        let mut state=State::default();
        state.rules.insert(Key::Calls,local_rules());
        state.open(Key::Calls);
        state.stack[0].draft.as_mut().unwrap().audience=Audience::Everyone;
        state.open(Key::P2P);
        state.open(Key::P2P);
        assert!(state.back());
        assert_eq!(state.title(), Some("Звонки"));
        assert_eq!(state.stack[0].draft.as_ref().unwrap().audience,Audience::Everyone);
        assert_eq!(state.rules[&Key::Calls].audience(),Audience::Contacts);
        assert!(state.back());
        assert!(!state.back());
        assert!(state.pending.is_empty());
    }

    #[test]
    fn hidden_exceptions_are_retained_for_backtracking_and_omitted_only_on_save() {
        let snapshot=local_rules();
        let mut draft=Draft::new(Key::Calls,&snapshot);
        assert!(draft.edit(&snapshot).is_none());
        for (audience,hidden,peer) in [(Audience::Everyone,Exception::Always,3),(Audience::Nobody,Exception::Never,7)]{
            draft.audience=audience;
            assert!(!draft.shows(hidden));
            let edit=draft.edit(&snapshot).unwrap();
            assert_eq!(edit.changes,indexmap::IndexMap::from([(Who::User(peer),None)]));
            assert_eq!(draft.exceptions[&Who::User(peer)],hidden);
        }
        draft.audience=Audience::Contacts;
        assert!(draft.edit(&snapshot).is_none());
    }

    #[test]
    fn privacy_ignores_late_reads_and_waits_for_both_phone_writes() {
        let mut state=State::default();
        state.pending.insert(Key::Phone,(1,false));
        state.leave();
        state.pending.insert(Key::Phone,(2,false));
        state.apply(1, Key::Phone,Err("old".into()));
        assert!(!state.errors.contains_key(&Key::Phone));
        state.apply(2,Key::Phone,Ok(local_rules()));
        state.open(Key::Phone);
        state.stack[0].submitted=true;
        state.pending.insert(Key::Phone,(3,true));
        state.pending.insert(Key::FindByPhone,(4,true));
        state.apply(4,Key::FindByPhone,Ok(local_rules()));
        assert!(state.back());
        assert_eq!(state.title(),Some(Key::Phone.title()));
        state.apply(3,Key::Phone,Err("changed".into()));
        assert_eq!(state.title(),Some(Key::Phone.title()));
        assert!(!state.stack[0].submitted);
        assert!(state.back());
        state.leave();
        state.apply(2,Key::Phone,Ok(local_rules()));
        assert!(state.rules.is_empty());
    }
}
