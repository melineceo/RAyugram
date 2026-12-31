//! EditNameBox, UsernamesBox and PersonalChannelController. Separate
//! cancellable lookups from explicit writes on a confirmed editor action.
use super::*;
use crate::{
    telegram::settings_profile::query::{Availability, Query},
    ui::{
        appearance, calls::join, channel_settings::modal_footer_button as button, chats::plural_ru,
        language, settings_privacy::security::form::profile_field, widgets,
    },
};
use egui::{Sense, vec2};
#[cfg(test)]
mod tests;
use grammers_session::types::PeerId;
use tokio::sync::oneshot;

type Reply<T> = oneshot::Receiver<Result<T, String>>;
const CHECK_DELAY: Duration = Duration::from_millis(200);

fn request<T>(
    app: &RAyugramApp,
    query: impl FnOnce(oneshot::Sender<Result<T, String>>) -> Query,
) -> Reply<T> {
    let (tx, rx) = oneshot::channel();
    app.send(Command::ProfileQuery {
        account: app.account.id,
        generation: app.auth_generation,
        query: query(tx),
    });
    rx
}

fn poll<T>(ctx: &egui::Context, rx: &mut Reply<T>) -> Option<Result<T, String>> {
    match rx.try_recv() {
        Ok(data) => Some(data),
        Err(oneshot::error::TryRecvError::Closed) => {
            Some(Err("Не удалось загрузить данные.".into()))
        }
        Err(oneshot::error::TryRecvError::Empty) => {
            ctx.request_repaint_after(Duration::from_millis(60));
            None
        }
    }
}

#[derive(Default)]
enum Check {
    #[default]
    Idle,
    Delayed(Instant),
    Pending(Reply<Availability>),
    Message(String, bool),
}

impl Check {
    fn edited(&mut self, name: &str, current: &str, now: Instant) {
        let name = name.trim().strip_prefix('@').unwrap_or(name.trim());
        // Drop any request for the previous candidate before scheduling a new one.
        *self = if name.is_empty() || name == current {
            Self::Idle
        } else if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            Self::Message("Недопустимые символы в имени пользователя.".into(), false)
        } else if name.len() < 5 {
            Self::Message("Слишком короткое имя пользователя.".into(), false)
        } else if let Err(message) = Change::Username(name.to_owned()).validate() {
            Self::Message(message, false)
        } else {
            Self::Delayed(now + CHECK_DELAY)
        };
    }
    fn update(&mut self, ctx: &egui::Context, app: &RAyugramApp, value: &str) {
        match self {
            Self::Delayed(after) => {
                let wait = after.saturating_duration_since(Instant::now());
                if wait.is_zero() {
                    *self = Self::Pending(request(app, |reply| Query::Username {
                        username: value.to_string(),
                        reply,
                    }));
                    ctx.request_repaint();
                } else {
                    ctx.request_repaint_after(wait);
                }
            }
            Self::Pending(rx) => {
                if let Some(result) = poll(ctx, rx) {
                    *self = match result {
                        Ok(Availability::Free) => {
                            Self::Message("Имя пользователя доступно.".into(), true)
                        }
                        Ok(Availability::Taken) => {
                            Self::Message("Это имя пользователя уже занято.".into(), false)
                        }
                        Ok(Availability::Invalid) => {
                            Self::Message("Недопустимое имя пользователя.".into(), false)
                        }
                        Ok(Availability::ForSale) => {
                            Self::Message("Это имя можно приобрести на Fragment.".into(), false)
                        }
                        Err(error) => Self::Message(error, false),
                    };
                }
            }
            _ => (),
        }
    }
}

enum Action {
    Keep,
    Cancel,
    Create,
    Save(Change),
}

pub(super) struct Fields {
    draft: Change,
    focus: bool,
    invalid: Option<usize>,
    check: Check,
}

fn caption(ui: &mut egui::Ui, width: f32, message: &str, good: bool) {
    let ink = color(if good {
        "boxTextFgGood"
    } else {
        "boxTextFgError"
    });
    let label = ui.painter().layout(
        message.to_owned(),
        FontId::proportional(13.),
        ink,
        (width - 48.).max(1.),
    );
    let (line, _) = ui.allocate_exact_size(vec2(width, label.size().y + 4.), Sense::hover());
    ui.painter().galley(line.min + vec2(24., 0.), label, ink);
}

fn username_explanation(ui: &mut egui::Ui, w: f32) {
    use egui::text::{LayoutJob, TextFormat};
    let mut job = LayoutJob::default();
    job.wrap.max_width = (w - 44.).max(1.);
    let ink = color("windowSubTextFg");
    for (text, emphasis) in [
        (
            "Вы можете выбрать публичное имя пользователя. Другие пользователи смогут найти Вас по такому имени и связаться, не зная Вашего телефона.\n\nМожно использовать символы ",
            false,
        ),
        ("a-z", true),
        (", ", false),
        ("0-9", true),
        (" и ", false),
        ("_", true),
        (".\nМинимальная длина ссылки — ", false),
        ("5 символов", true),
        (".", false),
    ] {
        job.append(
            text,
            0.,
            TextFormat {
                font_id: if emphasis {
                    semibold(13.)
                } else {
                    FontId::proportional(13.)
                },
                line_height: Some(18.),
                color: ink,
                extra_letter_spacing: -0.1,
                ..Default::default()
            },
        );
    }
    let body = ui.painter().layout_job(job);

    let (r, _) = ui.allocate_exact_size(vec2(w, body.size().y + 24.), Sense::hover());
    appearance::paint_divider(ui, r);
    ui.painter().galley(r.min + vec2(22., 8.), body, ink);
}

fn field_rect(ui: &mut egui::Ui, w: f32) -> Rect {
    ui.allocate_exact_size(vec2(w, 55.), Sense::hover())
        .0
        .shrink2(vec2(24., 0.))
}

impl Fields {
    pub(super) fn new(draft: Change) -> Self {
        Self {
            draft,
            invalid: None,
            focus: true,
            check: Check::Idle,
        }
    }
    fn show(&mut self, root: &egui::Ui, app: &mut RAyugramApp) -> Action {
        let ctx = root.ctx();
        let revision = app.profile_editor.dialog_revision;
        let pending = app.profile_editor.pending;
        let w = (root.max_rect().width() - 20.).clamp(1., 320.);
        let name = matches!(self.draft, Change::Name { .. });
        let before = egui::Popup::is_any_open(ctx);
        let modal=join::dialog(root,if name{"profile-edit-name"}else{"profile-edit-username"}).show(ctx,|ui|{
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            ui.set_width(w);
            let header=ui.allocate_exact_size(vec2(w,48.),Sense::hover()).0;
            let title=if name{"Редактирование имени"}else{"Имя пользователя"};
            join::heading(ui,header,&language::text(title));
            let focus=crate::ui::settings_privacy::security::form::take_focus(ui,&mut self.focus);
            let mut enter=false;
            let mut changed=false;
            let mut first_field=None;
            ui.push_id(revision,|ui|{
                if pending{ui.disable();}
                ui.add_space(if name{8.}else{9.});
                let area=field_rect(ui,w);
                match &mut self.draft{
                    Change::Name{first,last}=>{
                        let a=profile_field(ui,area,&language::text("Имя"),first,focus,self.invalid==Some(0),64);
                        ui.add_space(9.);
                        let area=field_rect(ui,w);
                        let b=profile_field(ui,area,&language::text("Фамилия"),last,false,self.invalid==Some(1),64);
                        changed=a.response.changed()||b.response.changed();
                        if changed{self.invalid=None;}
                        if !pending&&!before{
                            if a.enter{b.response.request_focus();}
                            else if b.enter{
                                if first.trim().is_empty(){self.invalid=Some(0);a.response.request_focus();}
                                else if last.trim().is_empty(){self.invalid=Some(1);b.response.request_focus();}
                                else{enter=true;}
                            }
                        }
                        first_field=Some(a.response);
                    }
                    Change::Username(value)=>{
                        let field=profile_field(ui,area,"@username",value,focus,self.invalid.is_some(),33);
                        changed=field.response.changed();
                        if changed{
                            self.invalid=None;
                            let current=app.profile.as_ref().and_then(|p|p.editable_username.as_deref()).unwrap_or_default();
                            self.check.edited(value,current,Instant::now());
                        }
                        if !pending{self.check.update(ctx,app,value);}
                        enter=!pending&&!before&&field.enter;
                        first_field=Some(field.response);
                    }
                    _=>unreachable!("only name and username use this editor"),
                }
            });
            if changed{app.profile_editor.error=None;}
            if let Some(message)=&app.profile_editor.error{
                caption(ui,w,message,false);
            }else if let Check::Message(message,good)=&self.check{
                caption(ui,w,message,*good);
            }
            ui.add_space(if name{15.}else{17.});
            if !name{username_explanation(ui,w);}
            let bar=ui.allocate_exact_size(vec2(w,54.),Sense::hover()).0;
            let (save,cancel)=join::footer(ui,bar,&language::text("Сохранить"),!pending);
            if !pending&&(save||enter){
                if matches!(&self.draft,Change::Name{first,last} if first.trim().is_empty()&&last.trim().is_empty()){
                    self.invalid=Some(0);
                    if let Some(first)=first_field{first.request_focus();}
                }else if let Err(error)=self.draft.validate(){
                    self.invalid=Some(0);
                    self.check=Check::Idle;
                    app.profile_editor.error=Some(error);
                    if let Some(first)=first_field{first.request_focus();}
                }else{return Action::Save(self.draft.clone());}
            }
            if cancel{Action::Cancel}else{Action::Keep}
        });
        if !before && modal.should_close() {
            Action::Cancel
        } else {
            modal.inner
        }
    }
}

pub(super) enum Channels {
    Loading(Reply<Vec<ChannelChoice>>),
    Ready(Result<Vec<ChannelChoice>, String>),
}
impl Channels {
    pub(super) fn new(app: &RAyugramApp) -> Self {
        Self::Loading(request(app, Query::Channels))
    }

    fn show(&mut self, root: &egui::Ui, app: &mut RAyugramApp) -> Action {
        let ctx = root.ctx();
        if let Self::Loading(rx) = self
            && let Some(result) = poll(ctx, rx)
        {
            *self = Self::Ready(result);
        }
        let w = (root.max_rect().width() - 20.).clamp(1., 364.);
        let h = (root.max_rect().height() - 32.).clamp(130., 594.);
        let enabled = !app.profile_editor.pending;
        let has_channel = app
            .profile
            .as_ref()
            .is_some_and(|p| p.personal_channel.is_some());
        let modal = join::dialog(root, "profile-choose-channel").show(ctx, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.set_width(w);
            let header = ui.allocate_exact_size(vec2(w, 48.), Sense::hover()).0;
            join::heading(ui, header, &language::text("Личный канал"));
            let mut action = Action::Keep;
            let area = ui.allocate_exact_size(vec2(w, h - 102.), Sense::hover()).0;
            let mut list = ui.new_child(egui::UiBuilder::new().max_rect(area));
            list.set_clip_rect(area.intersect(ui.clip_rect()));
            if !enabled {
                list.disable();
            }
            match self {
                Self::Ready(Ok(rows)) if !rows.is_empty() => {
                    egui::ScrollArea::vertical()
                        .id_salt("channels")
                        .show(&mut list, |ui| {
                            ui.add_space(10.);
                            for choice in rows {
                                let Some(id) = PeerId::channel(choice.channel.id)
                                    .and_then(PeerId::bot_api_dialog_id)
                                else {
                                    continue;
                                };
                                let (r, hit) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 56.),
                                    Sense::click(),
                                );
                                if !ui.is_rect_visible(r) {
                                    continue;
                                }
                                let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
                                if hit.hovered() || hit.has_focus() {
                                    ui.painter().rect_filled(r, 0., color("windowBgOver"));
                                }
                                app.request_avatar(id);
                                let avatar = Rect::from_center_size(
                                    r.left_center() + vec2(37., 0.),
                                    Vec2::splat(42.),
                                );
                                widgets::avatar(
                                    ui,
                                    avatar,
                                    app.avatar_for(id),
                                    &choice.channel.title,
                                    id,
                                );
                                let count = choice.subscribers;
                                let status = count.map_or_else(
                                    || "канал".into(),
                                    |n| {
                                        format!(
                                            "{n} {}",
                                            plural_ru(n, "подписчик", "подписчика", "подписчиков")
                                        )
                                    },
                                );
                                for (title, font, ink, y) in [
                                    (
                                        choice.channel.title.as_str(),
                                        semibold(13.),
                                        color("windowFg"),
                                        -10.,
                                    ),
                                    (
                                        status.as_str(),
                                        FontId::proportional(13.),
                                        color("windowSubTextFg"),
                                        11.,
                                    ),
                                ] {
                                    let mut job = egui::text::LayoutJob::simple_singleline(
                                        title.to_string(),
                                        font,
                                        ink,
                                    );
                                    job.wrap = egui::text::TextWrapping::truncate_at_width(
                                        (r.width() - 90.).max(1.),
                                    );
                                    let line = ui.painter().layout_job(job);
                                    ui.painter().galley(
                                        r.left_center() + vec2(74., y - line.size().y / 2.),
                                        line,
                                        ink,
                                    );
                                }
                                if hit.clicked() {
                                    action =
                                        Action::Save(Change::PersonalChannel(Some(choice.clone())));
                                }
                            }
                        });
                }
                other => {
                    let (text, link) = match &*other {
                        Self::Loading(_) => ("Загрузка…", None),
                        Self::Ready(Err(message)) => (message.as_str(), Some("Повторить")),
                        Self::Ready(Ok(_)) => ("У Вас пока нет каналов.", Some("Создать канал")),
                    };
                    let r = Rect::from_min_max(area.min + vec2(20., 16.), area.max - vec2(20., 0.));
                    let mut label = list.new_child(
                        egui::UiBuilder::new()
                            .max_rect(r)
                            .layout(egui::Layout::top_down(egui::Align::Center)),
                    );
                    label.label(
                        RichText::new(language::text(text))
                            .font(FontId::proportional(13.))
                            .color(color("windowSubTextFg")),
                    );
                    if let Some(link) = link
                        && label.link(language::text(link)).clicked()
                    {
                        if matches!(other, Self::Ready(Err(_))) {
                            *other = Self::new(app);
                        } else {
                            action = Action::Create;
                        }
                    }
                }
            }
            if let Some(error) = &app.profile_editor.error {
                let fg = color("boxTextFgError");
                let line = ui.painter().layout(
                    error.clone(),
                    FontId::proportional(13.),
                    fg,
                    (w - 48.).max(1.),
                );
                ui.painter()
                    .galley(area.left_bottom() + vec2(24., -line.size().y), line, fg);
            }
            let bar = ui.allocate_exact_size(vec2(w, 54.), Sense::hover()).0;
            if button(ui, bar, bar.right() - 10., "Готово", enabled).0 {
                return Action::Cancel;
            }
            if has_channel {
                let width = ui
                    .painter()
                    .layout_no_wrap(
                        language::text("Удалить").into_owned(),
                        semibold(14.),
                        color("lightButtonFg"),
                    )
                    .size()
                    .x;
                if button(ui, bar, bar.left() + 40. + width, "Удалить", enabled).0 {
                    return Action::Save(Change::PersonalChannel(None));
                }
            }
            action
        });
        if modal.should_close() {
            Action::Cancel
        } else {
            modal.inner
        }
    }
}

pub(super) fn show(root: &egui::Ui, app: &mut RAyugramApp) {
    let Some(mut dialog) = app.profile_editor.dialog.take() else {
        return;
    };
    let action = match &mut dialog {
        Dialog::Channels(channels) => channels.show(root, app),
        Dialog::Identity(fields) => fields.show(root, app),
        Dialog::Edit(_) => return,
    };
    app.profile_editor.dialog = Some(dialog);
    if app.profile_editor.pending && !app.profile_editor.saving_bio {
        return;
    }
    match action {
        Action::Keep => (),
        Action::Cancel => {
            app.profile_editor.back();
        }
        Action::Create => {
            app.profile_editor.back();
            app.show_settings = false;
            crate::ui::directory::open(app, crate::ui::directory::Page::Channel);
        }
        Action::Save(change) => {
            if app
                .profile
                .as_ref()
                .is_some_and(|profile| change.matches_current(profile))
            {
                app.profile_editor.back();
            } else if !app.profile_editor.pending {
                submit(app, change);
            }
        }
    }
}
