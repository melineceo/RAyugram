use crate::{
    app::RAyugramApp,
    telegram::{
        Command,
        channel_tools::Tone,
        settings_notifications::{
            Category, Change, ExtraAction, ExtraValues, ReactionAudience, ReactionChange, Values,
        },
    },
};
use eframe::egui;
use crate::telegram::settings_security::labels::{tr,counted};
use crate::telegram::settings_notifications::tones;
use super::{calls::join,notifications,appearance};
use std::time::{Duration, Instant};

use super::{
    appearance::{
        paint_left_elided, section_divider, source_texture, subsection_title,
        toggle_row, toggle_source_row,
    },
    assets::{MenuIcon, paint_icon},
    controls::paint_toggle,
    theme::color,
};

macro_rules! icon {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),"/.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/",
            $name,
            "@2x.png"
        ))
    };
}

mod exceptions;
mod controls;
mod dialogs;
mod tone;
mod position;
mod people;
#[cfg(test)]
mod tests;

pub struct Row<T = Values> {
    pub values: Option<T>,
    pub pending: bool,
    pub error: Option<String>,
}

impl<T> Default for Row<T> {
    fn default() -> Self {
        Self {
            values: None,
            pending: false,
            error: None,
        }
    }
}

impl<T> Row<T> {
    fn receive(&mut self, result: Result<T, String>) {
        self.pending = false;
        match result {
            Ok(value) => self.values = Some(value),
            Err(error) => self.error = Some(error),
        }
    }

    fn load(&mut self) {
        self.pending = true;
        self.error = None;
    }

    fn needs_load(&self) -> bool {
        self.values.is_none() && self.error.is_none() && !self.pending
    }

    fn retry(&self, ui: &mut egui::Ui) -> bool {
        if let Some(error) = &self.error {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(22.);
                ui.colored_label(ui.visuals().error_fg_color, error);
                ui.button("Повторить загрузку").clicked()
            })
            .inner
        } else {
            false
        }
    }
}

#[derive(Clone, Copy)]
enum Page {
    Category(Category),
    Reactions,
}

#[derive(Default)]
pub struct State {
    page: Option<Page>,
    via_search:bool,
    joined: Row<bool>,
    reactions: Row<grammers_tl_types::types::ReactionsNotifySettings>,
    tones: Row<Vec<(i64, String)>>,
    exceptions:exceptions::Lists,
    adding:Option<i64>,
    picker:Option<people::Picker>,
    in_picker:bool,
    prompt:Option<dialogs::Prompt>,
    mute:Option<dialogs::Mute>,
    tone:Option<tone::Editor>,
    tone_writing:bool,
    tone_reload:bool,
    external: Option<(i64,bool)>, // chat id and whether the editor came from a profile
    position:position::State,
    dino:Option<egui::TextureHandle>,
}

impl State {
    #[cfg(test)]
    pub(super) fn reaction_pending(&self) -> bool {
        self.reactions.pending
    }

    pub fn title(&self) -> Option<&'static str> {
        self.page.map(|page| match page {
            Page::Category(category) => category.title(),
            Page::Reactions => "Уведомления о реакциях",
        })
    }

    pub(super) fn open_search(&mut self, key:&str) {
        self.back();
        self.page = match key.strip_prefix("notifications/").and_then(|path|path.split('/').next()) {
            Some("type"|"private-chats") => Some(Page::Category(Category::Private)),
            Some("groups") => Some(Page::Category(Category::Groups)),
            Some("channels") => Some(Page::Category(Category::Channels)),
            Some("reactions") => Some(Page::Reactions),
            _ => None,
        };
        self.via_search = self.page.is_some();
    }

    pub fn back(&mut self) -> bool {
        self.picker=None;
        self.tone=None;
        self.mute=None;
        self.external=None;
        self.prompt=None;
        self.position.reset();
        let direct=std::mem::take(&mut self.via_search);
        self.page.take().is_some() && !direct
    }

    pub fn stop_resets(&mut self){self.exceptions.clearing.clear();}
    pub fn invalidate_tones(&mut self){
        if self.tones.pending{ self.tone_reload=true; }
        else{ self.tones=Default::default(); }
    }
    pub fn apply(&mut self, action: ExtraAction, result: Result<ExtraValues, String>) {
        match (action, result) {
            (ExtraAction::Joined(_), Ok(ExtraValues::Joined(value))) => {
                self.joined.receive(Ok(value))
            }
            (ExtraAction::Reactions(_), Ok(ExtraValues::Reactions(value))) => {
                self.reactions.receive(Ok(value))
            }
            (ExtraAction::Tones, Ok(ExtraValues::Tones(value))) => {
                if std::mem::take(&mut self.tone_reload){self.tones=Default::default();}
                else{self.tones.receive(Ok(value));}
            },
            (ExtraAction::Joined(_), Err(error)) => self.joined.receive(Err(error)),
            (ExtraAction::Reactions(_), Err(error)) => self.reactions.receive(Err(error)),
            (ExtraAction::Tones, Err(error)) => self.tones.receive(Err(error)),
            _ => unreachable!("notification response must match its request"),
        }
    }

    fn request(&mut self, app: &RAyugramApp, action: ExtraAction) {
        match action {
            ExtraAction::Joined(_) => self.joined.load(),
            ExtraAction::Reactions(_) => self.reactions.load(),
            ExtraAction::Tones => self.tones.load(),
        }
        app.send(Command::NotifyExtra {
            account: app.account.id,
            generation: app.auth_generation,
            action,
        });
    }
}

pub fn show(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let mut state = std::mem::take(&mut app.notification_settings);
    match state.page {
        None => overview(ui, app, &mut state),
        Some(Page::Category(category)) => category_page(ui, app, &mut state, category),
        Some(Page::Reactions) => reactions_page(ui, app, &mut state),
    }
    app.notification_settings=state;
}

pub(super) fn open_peer_editor(app:&mut RAyugramApp,chat:&crate::model::Chat,sound:bool) {
    let peer=chat.id;
    if peer==app.account.id || app.notify_pending(peer) {return;}
    let category=Category::for_chat(chat);
    let target=dialogs::Target{category,peer:Some(peer)};
    let mut state=std::mem::take(&mut app.notification_settings);
    state.external=Some((peer,app.peer_info.chat==Some(peer)));
    if sound {
        let tone=app.peer_notify(peer).and_then(|v|v.tone)
            .or_else(||state.exceptions.lookup(peer).and_then(|e|e.tone))
            .or_else(||app.notifications[category as usize].values.map(|v|v.tone))
            .unwrap_or_default();
        tone::open(app,&mut state,target,tone,true);
    } else {state.mute=Some(dialogs::Mute::new(target));}
    app.notification_settings=state;
}

pub(super) fn editing_profile(app:&RAyugramApp,chat:i64)->bool{
    app.notification_settings.external==Some((chat,true))
}

// A picker opened from history belongs to that chat, even if there is a
// search or a stack of Settings pages underneath the profile.
pub(super) fn peer_overlay(ui:&egui::Ui,app:&mut RAyugramApp){
    let Some((id,profile))=app.notification_settings.external else{return;};
    let visible=if profile{app.peer_info.chat==Some(id)}else{
        app.selected_chat==Some(id)||app.discussion(id).is_some()
    };
    let mut state=std::mem::take(&mut app.notification_settings);
    if visible{
        if state.mute.is_some(){dialogs::mute(ui,app,&mut state);}
        if state.tone.is_some(){tone::show(ui,app,&mut state);}
    }else{
        state.mute=None;
        if state.tone.take().is_some(){app.alerts.cancel_preview();}
    }
    if state.mute.is_none() && state.tone.is_none() {state.external=None;}
    app.notification_settings=state;
}

pub(super) fn overlay(ui:&egui::Ui,app:&mut RAyugramApp){
    if app.notification_settings.external.is_some(){return;}
    let mut state=std::mem::take(&mut app.notification_settings);
    // LayerStackWidget::pushLayer hides the previous dialog. Keep its search
    // and scroll position alive until the overlaid editor has been dismissed.
    if state.mute.is_none() && state.tone.is_none() && state.prompt.is_none()
        && let Some(mut picker)=state.picker.take(){
        state.in_picker=true;
        if people::picker(ui,app,&mut state,&mut picker){state.picker=Some(picker);}
        state.in_picker=false;
    }
    if state.mute.is_some(){dialogs::mute(ui,app,&mut state);}
    if state.tone.is_some(){tone::show(ui,app,&mut state);}
    if state.prompt.is_some(){dialogs::prompt(ui,app,&mut state);}
    app.notification_settings = state;
}

fn overview(ui: &mut egui::Ui, app: &mut RAyugramApp, state: &mut State) {
    controls::general(ui,app,state);
    ui.add_space(9.);
    subsection_title(ui, "Уведомления из чатов");
    for (category, icon) in [
        (Category::Private, MenuIcon::Profile),
        (Category::Groups, MenuIcon::Groups),
        (Category::Channels, MenuIcon::Channel),
    ] {
        let row = &app.notifications[category as usize];
        let values = row.values;
        let exceptions=state.exceptions.for_category(category);
        let count=exceptions.values.as_ref().map(Vec::len);
        let status=values.zip(count).map(|(values,count)|status(enabled(ui,values),count));
        let (open, toggle) = split_row(
            ui,
            &app.assets.menu[&icon],
            category.title(),
            Some(status.as_deref().unwrap_or("")),
            values.map(|values|enabled(ui, values)),
            !row.pending && count.is_some() && !exceptions.pending,
        );
        if open {
            state.page = Some(Page::Category(category));
        }
        if exceptions.needs_load()||exceptions.retry(ui){state.exceptions.load(app,category);}
        if row.needs_load() || row.retry(ui) {
            request_category(app, category, None);
        } else if let Some(enabled) = toggle {
            if let Some(count)=count.filter(|n|*n>0) {
                state.prompt=Some(dialogs::Prompt::Toggle(category,enabled,count));
            }else{
                change_default(app,category,enabled);
            }
        }
    }

    let reaction_status = state.reactions.values.as_ref().map(|settings| {
        match (
            settings.messages_notify_from.is_some(),
            settings.poll_votes_notify_from.is_some(),
        ) {
            (false, false) => "Нажмите, чтобы изменить",
            (true, false) => "Сообщения",
            (false, true) => "Голоса в опросах",
            (true, true) => "Сообщения, Голоса в опросах",
        }
    });
    let reactions_icon = source_texture(ui, icon!("group_reactions"));
    let enabled = state.reactions.values.as_ref().map(|settings| {
        settings.messages_notify_from.is_some() || settings.poll_votes_notify_from.is_some()
    });
    let (open, toggle) = split_row(
        ui,
        &reactions_icon,
        "Реакции",
        reaction_status,
        enabled,
        !state.reactions.pending,
    );
    if open {
        state.page = Some(Page::Reactions);
    }
    if let Some(on) = toggle {
        let choice = if on {
            ReactionAudience::All
        } else {
            ReactionAudience::None
        };
        state.request(
            app,
            ExtraAction::Reactions(Some(ReactionChange::Both(choice))),
        );
    } else if state.reactions.needs_load() || state.reactions.retry(ui) {
        state.request(app, ExtraAction::Reactions(None));
    }

    ui.add_space(6.);
    section_divider(ui);
    ui.add_space(6.);
    subsection_title(ui, "События");
    let mut enabled=state.joined.values.unwrap_or_default();
    if toggle_source_row(
            ui,
            icon!("invite"),
            "Контакт присоединился к Telegram",
            &mut enabled,
            state.joined.values.is_some() && !state.joined.pending,
        )
    {
        state.request(app, ExtraAction::Joined(Some(enabled)));
    }
    if state.joined.needs_load() || state.joined.retry(ui) {
        state.request(app, ExtraAction::Joined(None));
    }
    if toggle_source_row(
        ui,
        icon!("pin"),
        "Закреплённые сообщения",
        &mut app.settings.notifications.pinned_messages,
        true,
    ) {
        app.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
    }

    ui.add_space(6.);
    section_divider(ui);
    ui.add_space(6.);
    subsection_title(ui, "Звонки");
    super::settings_media::calls_setting(ui, app);

    ui.add_space(6.);
    section_divider(ui);
    ui.add_space(6.);
    subsection_title(ui, "Счётчик непрочитанных сообщений");
    let mut changed = toggle_row(
        ui,
        tr("lng_settings_include_muted","Учитывать чаты без звука"),
        &mut app.settings.notifications.include_muted_counter,
        true,
    );
    changed |= toggle_row(
        ui,
        tr("lng_settings_include_muted_folders","Учитывать чаты без звука в папках"),
        &mut app.settings.include_muted_counter_folders,
        true,
    );
    changed |= toggle_row(
        ui,
        tr("lng_settings_count_unread","Считать сообщения вместо чатов"),
        &mut app.settings.notifications.count_unread_messages,
        true,
    );
    if changed { save(app); }
    ui.add_space(6.);
    section_divider(ui);
    ui.add_space(6.);
    position::show(ui,app,&mut state.position);
}

fn save(app:&mut RAyugramApp){ app.settings_save_after=Some(Instant::now()+Duration::from_millis(500)); }

fn status(on:bool,count:usize)->String{
    if count==0{return tr("lng_notification_click_to_change","Нажмите, чтобы изменить").to_owned();}
    let exceptions=counted("lng_notification_exceptions",count,["{count} исключение","{count} исключения","{count} исключений"]);
    if on { tr("lng_notification_on","Включены, {exceptions}") }
    else { tr("lng_notification_off","Выключены, {exceptions}") }.replace("{exceptions}",&exceptions)
}

fn change_default(app:&mut RAyugramApp,category:Category,on:bool){
    request_category(app,category,Some(Change::MuteUntil(if on{0}else{i32::MAX})));
}

fn enabled(ui: &egui::Ui, values: Values) -> bool {
    let remaining = i64::from(values.until) - chrono::Utc::now().timestamp();
    if remaining > 0 && values.until < i32::MAX {
        ui.ctx()
            .request_repaint_after(Duration::from_secs(remaining as u64));
    }
    remaining <= 0
}

pub(super) fn split_row(
    ui: &mut egui::Ui,
    icon: &egui::TextureHandle,
    title: &str,
    status: Option<&str>,
    on: Option<bool>,
    editable: bool,
) -> (bool, Option<bool>) {
    use egui::{FontId, Pos2, Rect, Sense, Vec2};
    let height = if status.is_none() && on.is_some() {
        40.
    } else {
        48.
    };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    use super::style::metrics::{
        SETTINGS_ICON_TEXT_LEFT, SETTINGS_TOGGLE_SKIP, TOGGLE_HEIGHT, TOGGLE_WIDTH,
    };
    let split = rect.right() - if on.is_some() { 70. } else { 0. };
    let text_area = Rect::from_min_max(rect.min, Pos2::new(split, rect.bottom()));
    super::settings_search::highlight(ui, title, text_area);
    let response = ui
        .interact(text_area, ui.scope_id().with(title), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() || response.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(text_area, 0., color("windowBgOver"));
    }
    paint_icon(
        ui.painter(),
        icon,
        Rect::from_center_size(
            Pos2::new(rect.left() + 32., rect.center().y),
            Vec2::splat(24.),
        ),
        color("windowBoldFg"),
    );
    let left = rect.left() + SETTINGS_ICON_TEXT_LEFT;
    let right = split - 5.;
    let title_rect = text_area.translate(Vec2::new(0., if status.is_some() { -8. } else { 0. }));
    paint_left_elided(
        ui,
        title_rect,
        title,
        FontId::proportional(14.),
        color("windowBoldFg"),
        left,
        right,
    );
    if let Some(status) = status {
        paint_left_elided(
            ui,
            text_area.translate(Vec2::new(0., 11.)),
            status,
            FontId::proportional(13.),
            color("windowSubTextFg"),
            left,
            right,
        );
    }
    let toggled = on.and_then(|on| {
        let rect = Rect::from_min_max(Pos2::new(split, rect.top()), rect.max);
        let toggle = ui.interact(
            rect,
            response.id.with("toggle"),
            if editable {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let hovered = editable && (toggle.hovered() || toggle.is_pointer_button_down_on());
        if hovered {
            ui.painter().rect_filled(rect, 0., color("windowBgOver"));
        }
        let changed = editable && toggle.clicked();
        let value = if changed { !on } else { on };
        toggle.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, editable, value, title)
        });
        let switch = Rect::from_center_size(
            Pos2::new(
                rect.right() - SETTINGS_TOGGLE_SKIP - TOGGLE_WIDTH / 2.,
                rect.center().y,
            ),
            Vec2::new(TOGGLE_WIDTH, TOGGLE_HEIGHT),
        );
        paint_toggle(
            ui,
            toggle.id,
            switch,
            value,
            color("windowBgActive"),
            color(if hovered {
                "menuIconFgOver"
            } else {
                "menuIconFg"
            }),
        );
        if editable {
            toggle.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        // Settings::SetupSplitToggle uses the 40px type height minus two
        // borders. Single-line download rows use the toggle's own height.
        let half = if status.is_some() { 18. } else { TOGGLE_HEIGHT / 2. };
        ui.painter().vline(
            split - 0.5,
            rect.center().y - half..=rect.center().y + half,
            egui::Stroke::new(1., color("windowBgOver")),
        );
        changed.then_some(value)
    });
    (response.clicked(), toggled)
}

fn request_category(app: &mut RAyugramApp, category: Category, change: Option<Change>) {
    app.notifications[category as usize].load();
    app.send(Command::NotifyCategory {
        account: app.account.id,
        generation: app.auth_generation,
        category,
        change,
    });
}

fn category_page(ui: &mut egui::Ui, app: &mut RAyugramApp, state: &mut State, category: Category) {
    ui.add_space(12.);
    let (title,subtitle)=match category{
        Category::Private=>(tr("lng_notification_title_private_chats","Уведомления из личных чатов"),tr("lng_notification_volume_private_chats","Громкость уведомлений из личных чатов")),
        Category::Groups=>(tr("lng_notification_title_groups","Уведомления из групп"),tr("lng_notification_volume_groups","Громкость уведомлений из групп")),
        Category::Channels=>(tr("lng_notification_title_channels","Уведомления из каналов"),tr("lng_notification_volume_channel","Громкость уведомлений из каналов")),
    };
    subsection_title(ui, title);
    let row=&app.notifications[category as usize];
    if row.needs_load()||row.retry(ui){request_category(app,category,None);return;}
    let Some(values)=row.values else{
        if row.pending{ui.horizontal(|ui|{ui.add_space(22.);ui.spinner();});}
        return
    };
    let active=!row.pending;
    let on=enabled(ui,values);
    let target=dialogs::Target{category,peer:None};
    let mut response=None;
    let mut checked=on;
    let clicked=appearance::toggle_icon_row(ui,tr("lng_notification_enable","Включить уведомления"),&mut checked,active,|ui,r|{
        response=Some(r.clone());
        appearance::settings_icon(ui,r,&source_texture(ui,icon!("info_notifications")),active);
    });
    if clicked && !on{change_default(app,category,true);}
    if let Some(r)=response{
        dialogs::menu(&r,app,state,target,values,active && ((clicked && on)||r.secondary_clicked()),false);
    }
    let mut sound=values.tone!=Tone::None;
    if on {
        if toggle_source_row(ui,icon!("unmute"),tr("lng_notification_sound","Звук"),&mut sound,active){
            request_category(app,category,Some(Change::Tone(if sound{Tone::Default}else{Tone::None})));
        }
        if sound{
            if state.tones.needs_load()||state.tones.retry(ui){state.request(app,ExtraAction::Tones);}
            let label=match values.tone{
                Tone::Default|Tone::None=>tr("lng_ringtones_box_default","По умолчанию"),
                Tone::Ringtone(id)=>state.tones.values.iter().flatten().find(|(k,_)|*k==id).map_or("",|item|item.1.as_str())
            };
            if appearance::source_settings_row(ui,icon!("sound_enable"),tr("lng_notification_tone","Сигнал уведомлений"),Some(label),active).clicked(){
                tone::open(app,state,target,values.tone,false);
            }
            {
                let mut v=notifications::level(&app.settings.notifications,app.account.id,category,None);
                if controls::volume(ui,subtitle,&mut v,app.settings.notifications.sound){
                    target.set_volume(app,v);
                    notifications::play(app,values.tone,v,true);
                }
            }
        }
    }
    ui.add_space(6.);
    appearance::divider_bar(ui);
    ui.add_space(6.);
    people::category(ui,app,state,category,values);
}

// Settings::ShowFromBox keeps a local selection until explicit confirmation.
fn audience_box(ctx: &egui::Context, id: egui::Id) -> Option<ReactionAudience> {
    use super::theme::semibold;
    use egui::{Align2, FontId, Rect, Sense, Vec2};
    let mut draft = ctx.data(|d| d.get_temp::<ReactionAudience>(id))?;
    let mut confirm = false;
    let mut cancel = false;
    let modal = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).anchor(Align2::CENTER_CENTER, Vec2::new(0., 12.)))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(egui::Color32::from_black_alpha(128))
        .show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(320., 186.), Sense::hover());
            ui.painter().text(
                r.min + Vec2::splat(24.),
                Align2::LEFT_CENTER,
                "Оповещать о реакциях",
                semibold(16.),
                color("windowBoldFg"),
            );
            for (y, value, text) in [
                (59., ReactionAudience::All, "От всех"),
                (101., ReactionAudience::Contacts, "От моих контактов"),
            ] {
                let center = r.min + Vec2::new(35., y);
                let row = Rect::from_center_size(
                    r.left_center() + Vec2::new(160., y - 93.),
                    Vec2::new(272., 38.),
                );
                let option = ui
                    .interact(row, id.with(text), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if option.clicked() {
                    draft = value;
                }
                let selected = value == draft;
                let ink = color(if selected {
                    "windowBgActive"
                } else {
                    "windowSubTextFg"
                });
                if option.hovered() {
                    ui.painter()
                        .circle_filled(center, 17., color("windowBgOver"));
                }
                ui.painter()
                    .circle_stroke(center, 9., egui::Stroke::new(2., ink));
                if selected {
                    ui.painter().circle_filled(center, 5., ink);
                }
                ui.painter().text(
                    center + Vec2::new(23., 0.),
                    Align2::LEFT_CENTER,
                    text,
                    FontId::proportional(14.),
                    color("windowFg"),
                );
                option.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, text)
                });
            }
            let button = |label: &str, x: f32, width: f32| {
                let rect = Rect::from_center_size(
                    r.right_bottom() - Vec2::new(x, 27.),
                    Vec2::new(width, 36.),
                );
                let resp = ui
                    .interact(rect, id.with(label), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.hovered() {
                    ui.painter().rect_filled(rect, 5., color("windowBgOver"));
                }
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    label,
                    semibold(14.),
                    color("windowActiveTextFg"),
                );
                resp.clicked()
            };
            cancel = button("Отмена", 108., 78.);
            confirm = button("OK", 35., 46.);
        });
    if cancel || confirm || modal.should_close() {
        ctx.data_mut(|d| d.remove::<ReactionAudience>(id));
        return confirm.then_some(draft);
    }
    ctx.data_mut(|d| d.insert_temp(id, draft));
    None
}

fn reactions_page(ui: &mut egui::Ui, app: &RAyugramApp, state: &mut State) {
    let row = &state.reactions;
    if row.needs_load() || row.retry(ui) {
        state.request(app, ExtraAction::Reactions(None));
        return;
    }
    let Some(settings) = &row.values else {
        if row.pending{ui.horizontal(|ui|{ui.add_space(22.);ui.spinner();});}
        return;
    };
    let mut change = None;
    ui.add_space(12.);
    subsection_title(ui, "Оповещать о...");
    for (source, label, value, make_change) in [
        (
            icon!("unread").as_slice(),
            "Реакциях на сообщения",
            settings.messages_notify_from.clone(),
            ReactionChange::Messages as fn(ReactionAudience) -> ReactionChange,
        ),
        (
            icon!("create_poll").as_slice(),
            "Голосах в моих опросах",
            settings.poll_votes_notify_from.clone(),
            ReactionChange::Polls,
        ),
    ] {
        let audience = ReactionAudience::from_raw(value);
        let status = match audience {
            ReactionAudience::None => "Ни от кого",
            ReactionAudience::Contacts => "От моих контактов",
            ReactionAudience::All => "От всех",
        };
        let (button, toggle) = split_row(
            ui,
            &source_texture(ui, source),
            label,
            Some(status),
            Some(!matches!(audience, ReactionAudience::None)),
            !row.pending,
        );
        let popup_id = ui.scope_id().with(("reaction-audience", label));
        if let Some(on) = toggle {
            change = Some(make_change(if on {
                ReactionAudience::All
            } else {
                ReactionAudience::None
            }));
        }
        if button && !row.pending {
            if matches!(audience, ReactionAudience::None) {
                change = Some(make_change(ReactionAudience::All));
            } else {
                ui.ctx()
                    .data_mut(|data| data.insert_temp(popup_id, audience));
            }
        }
        if let Some(choice) = audience_box(ui.ctx(), popup_id)
            && choice != audience
            && !row.pending
        {
            change = Some(make_change(choice));
        }
    }
    ui.add_space(6.);
    section_divider(ui);
    ui.add_space(6.);
    subsection_title(ui, "Настройки");
    let mut preview = settings.show_previews;
    if toggle_row(ui, "Показывать имя отправителя", &mut preview, !row.pending)
    {
        change = Some(ReactionChange::Preview(preview));
    }
    if let Some(change) = change {
        state.request(app, ExtraAction::Reactions(Some(change)));
    }
}

pub(crate) fn tone_reply(app:&mut RAyugramApp,reply:tones::Reply) {
    let state=&mut app.notification_settings;
    let error=match reply {
        tones::Reply::Audio(id,pcm)=>app.alerts.received(id,pcm,app.settings.audio.output.clone(),app.settings.notifications.sound && !app.passcode.locked()).err(),
        tones::Reply::Changed(result)=>{
            state.tone_writing=false;
            match result{
                Ok((id,rows))=>{
                    app.alerts.invalidate_tones();
                    if let Some(panel)=&mut state.tone{panel.updated(id,&rows);}
                    state.tones.receive(Ok(rows));
                    None
                }
                Err(error)=>Some(error)
            }
        }
    };
    if let Some(error)=error{
        if let Some(panel)=&mut state.tone{panel.error=Some(error);}
        else {app.global_error=Some(error);}
    }
}
