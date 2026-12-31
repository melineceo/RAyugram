use super::{appearance, theme::semibold};
use crate::ui::theme::color as palette_color;
use crate::{
    app::RAyugramApp,
    telegram::{
        Command,
        directory::{Action, Outcome, ResultPage},
        profile,
    },
};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2};
use grammers_client::peer::{Peer, User};
use grammers_tl_types as tl;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Contacts,
    Add,
    Group,
    Members,
    Channel,
    Visibility,
}

#[derive(Default)]
pub struct State {
    page: Option<Page>,
    pub peers: Vec<Peer>,
    pub(super) pending: Option<u64>,
    mutation: bool,
    pub(super) error: Option<String>,
    alphabetical: bool,
    query: String,
    title: String,
    details: String,
    phone: String,
    members: HashSet<i64>,
    new_channel: Option<Peer>,
    public: bool,
}

fn submit(app: &mut RAyugramApp, action: Action) {
    if app.directory.pending.is_some() {
        return;
    }
    let token = app.next_request_id();
    app.directory.mutation = !matches!(action, Action::Contacts);
    app.directory.pending = Some(token);
    app.directory.error = None;
    app.send(Command::Directory {
        account: app.account.id,
        token,
        action,
    });
}

pub(crate) fn refresh_contacts(app: &mut RAyugramApp) {
    if app.directory.page.is_none() {
        submit(app, Action::Contacts);
    }
}

pub fn open(app: &mut RAyugramApp, page: Page) {
    if app.directory.mutation && app.directory.pending.is_some() {
        return;
    }
    app.directory = State {
        page: Some(page),
        ..Default::default()
    };
    if page == Page::Contacts || page == Page::Group {
        submit(app, Action::Contacts);
    }
}

pub fn receive(
    app: &mut RAyugramApp,
    account: i64,
    token: u64,
    result: Result<ResultPage, String>,
) {
    if app.account.id != account || app.directory.pending != Some(token) {
        return;
    }
    app.directory.pending = None;
    app.directory.mutation = false;
    let page = match result {
        Ok(page) => page,
        Err(error) => {
            app.directory.error = Some(error);
            return;
        }
    };
    match page.outcome {
        Outcome::Contacts => app.directory.peers = page.peers,
        Outcome::Added => {
            app.directory.page = Some(Page::Contacts);
            app.directory.query.clear();
            submit(app, Action::Contacts);
        }
        Outcome::Created { missed, channel } => {
            let peer = page.peers.into_iter().next();
            let id = peer.as_ref().and_then(|p| p.id().bot_api_dialog_id());
            app.directory.peers.extend(peer.iter().cloned());
            app.send(Command::RefreshDialogs);
            if missed > 0 {
                app.global_error = Some(format!(
                    "Группа создана. Не удалось добавить участников: {missed}"
                ));
            }
            if channel && peer.is_some() {
                app.directory.page = Some(Page::Visibility);
                app.directory.new_channel = peer;
                app.directory.public = true;
                app.directory.details.clear();
            } else {
                app.directory.page = None;
                if let Some(id) = id {
                    app.select_chat(id);
                }
            }
        }
        Outcome::Username => finish_channel(app),
    }
}

fn finish_channel(app: &mut RAyugramApp) {
    app.directory.page = None;
    if let Some(id) = app
        .directory
        .new_channel
        .take()
        .and_then(|p| p.id().bot_api_dialog_id())
    {
        app.select_chat(id);
        app.send(Command::RefreshDialog(id));
    }
}

fn rank(user: &User, now: i64) -> i64 {
    use tl::enums::UserStatus::*;
    match user.status() {
        Online(s) => i64::from(s.expires),
        Offline(s) => i64::from(s.was_online),
        Recently(_) => now - 3 * 86400,
        LastWeek(_) => now - 7 * 86400,
        LastMonth(_) => now - 30 * 86400,
        Empty => 0,
    }
}
fn valid_phone(phone: &str) -> bool {
    let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
    digits.len() >= 8
        || digits == "333"
        || (digits.starts_with("42") && (matches!(digits.len(), 2 | 5 | 6) || digits == "4242"))
}

pub fn dialog(root: &mut egui::Ui, app: &mut RAyugramApp) {
    let Some(page) = app.directory.page else {
        return;
    };
    let busy = app.directory.pending.is_some();
    let writing = busy && app.directory.mutation;
    let mut action = None;
    let mut navigate = None;
    let mut close = false;
    let mut finish = false;
    let mut open_chat = None;
    let mut open_story = None;
    let body = |ui: &mut egui::Ui| {
        ui.set_width(
            360.0_f32
                .min(ui.ctx().content_rect().width() - 40.)
                .max(160.),
        );
        let title = match page {
            Page::Contacts => "Контакты",
            Page::Add => "Новый контакт",
            Page::Group => "Создать группу",
            Page::Members => "Добавить участников",
            Page::Channel => "Создать канал",
            Page::Visibility => "Тип канала",
        };
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(title)
                    .font(semibold(18.))
                    .color(palette_color("windowFg")),
            );
            if page == Page::Contacts {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if app.directory.alphabetical {
                        "По имени"
                    } else {
                        "По времени входа"
                    };
                    if ui.link(label).clicked() {
                        app.directory.alphabetical = !app.directory.alphabetical;
                    }
                });
            }
        });
        ui.add_space(10.);
        match page {
            Page::Contacts | Page::Members => {
                ui.add(
                    egui::TextEdit::singleline(&mut app.directory.query)
                        .hint_text("Поиск")
                        .desired_width(f32::INFINITY),
                );
                let query = app
                    .directory
                    .query
                    .trim()
                    .trim_start_matches('@')
                    .to_lowercase();
                let now = chrono::Local::now();
                let mut users: Vec<_> = app
                    .directory
                    .peers
                    .iter()
                    .filter_map(|p| match p {
                        Peer::User(u) => Some(u),
                        _ => None,
                    })
                    .filter_map(|u| {
                        let name = u.full_name();
                        let sorted = name.to_lowercase();
                        if !query.is_empty()
                            && !sorted.contains(&query)
                            && !u
                                .username()
                                .is_some_and(|n| n.to_lowercase().starts_with(&query))
                        {
                            return None;
                        }
                        Some((
                            if app.directory.alphabetical {
                                0
                            } else {
                                -rank(u, now.timestamp())
                            },
                            sorted,
                            name,
                            u,
                        ))
                    })
                    .collect();
                users.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
                let mut toggle_member = None;
                egui::ScrollArea::vertical().id_salt("contact-list").max_height((root.ctx().content_rect().height()-220.).clamp(52.,420.)).show(ui,|ui|{
                    if busy && users.is_empty() { ui.spinner(); }
                    else if users.is_empty() && app.directory.error.is_none() {ui.label(if query.is_empty() {"Нет контактов"}else{"Ничего не найдено"});}
                    let mut section = String::new();
                    for (_,_,name,user) in users {
                        let Some(id)=user.id().bot_api_dialog_id() else{continue};
                        if app.directory.alphabetical && query.is_empty() && !app.ayu.streamer_mode {
                            let first=name.chars().next().unwrap_or('#').to_uppercase().to_string();
                            if section!=first { section=first; appearance::subsection_title(ui,&section); }
                        }
                        let (rect,row)=ui.allocate_exact_size(Vec2::new(ui.available_width(),52.),Sense::click());
                        if !ui.is_rect_visible(rect) {continue}
                        if row.hovered() || app.directory.members.contains(&id) {ui.painter().rect_filled(rect,0.,palette_color("dialogsBgOver"));}
                        let photo=Rect::from_min_size(rect.min+Vec2::new(18.,5.),Vec2::splat(42.));
                        let counts=app.dialog_story_counts(id);
                        let stories=counts.total>0 && !app.ayu.disable_stories && !app.ayu.streamer_mode && page==Page::Contacts;
                        let picture=if stories{photo.shrink(3.)}else{photo};
                        if !app.ayu.streamer_mode {app.request_avatar(id);}
                        super::widgets::avatar(ui,picture,(!app.ayu.streamer_mode).then(||app.avatars.get(&id)).flatten(),app.display_text(&name),id);
                        if stories {super::chats::paint_story_outline(ui.painter(),photo,21.,counts,false,false);}
                        let raw=profile::presence_from_raw(user.status());
                        let (status,online)=profile::presence_text(&raw,now).unwrap_or_default();
                        let text_clip=Rect::from_min_max(rect.min,egui::pos2(rect.right()-32.,rect.bottom()));
                        let painter=ui.painter_at(text_clip);
                        painter.text(rect.min+Vec2::new(70.,7.),Align2::LEFT_TOP,app.display_text(&name),semibold(13.),palette_color("windowFg"));
                        painter.text(rect.min+Vec2::new(70.,27.),Align2::LEFT_TOP,app.display_text(&status),FontId::proportional(13.),if online {palette_color("windowActiveTextFg")}else{palette_color("windowSubTextFg")});
                        if page==Page::Contacts && !app.ayu.streamer_mode && matches!(&user.raw,tl::enums::User::User(u) if u.mutual_contact) {
                            let icon=appearance::source_texture(ui,include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/ayu/contacts_mutual.png"));
                            let rect=Rect::from_center_size(egui::pos2(rect.right()-16.,rect.center().y),icon.size_vec2());
                            super::paint_icon(ui.painter(),&icon,rect,palette_color("windowSubTextFg"));
                            let mutual=ui.interact(rect,ui.scope_id().with(("mutual",id)),Sense::click());
                            mutual.on_hover_text("Взаимный контакт");
                        }
                        if row.clicked() && !writing {
                            if page==Page::Members { toggle_member=Some(id); }
                            else if stories && row.interact_pointer_pos().is_some_and(|p|photo.contains(p)){open_story=Some(id);}
                            else {open_chat=Some(id);}
                        }
                    }
                });
                if let Some(id) = toggle_member
                    && !app.directory.members.remove(&id)
                {
                    app.directory.members.insert(id);
                }
            }
            Page::Add => {
                ui.add(egui::TextEdit::singleline(&mut app.directory.title).hint_text("Имя"));
                ui.add(egui::TextEdit::singleline(&mut app.directory.details).hint_text("Фамилия"));
                ui.add(
                    egui::TextEdit::singleline(&mut app.directory.phone)
                        .hint_text("Номер телефона"),
                );
            }
            Page::Group | Page::Channel => {
                ui.add(
                    egui::TextEdit::singleline(&mut app.directory.title)
                        .hint_text(if page == Page::Group {
                            "Название группы"
                        } else {
                            "Название канала"
                        })
                        .char_limit(128),
                );
                if page == Page::Channel {
                    ui.add(
                        egui::TextEdit::multiline(&mut app.directory.details)
                            .hint_text("Описание")
                            .char_limit(255),
                    );
                }
            }
            Page::Visibility => {
                ui.radio_value(&mut app.directory.public, true, "Публичный канал");
                ui.radio_value(&mut app.directory.public, false, "Частный канал");
                if app.directory.public {
                    ui.horizontal(|ui| {
                        ui.label("t.me/");
                        ui.text_edit_singleline(&mut app.directory.details);
                    });
                }
            }
        }
        if let Some(error) = &app.directory.error {
            ui.colored_label(palette_color("dialogsDraftFg"), error);
        }
        if busy {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }
        ui.add_space(8.);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !writing,
                    egui::Button::new(if page == Page::Contacts {
                        "Закрыть"
                    } else {
                        "Отмена"
                    }),
                )
                .clicked()
            {
                close = true;
            }
            match page {
                Page::Contacts => {
                    if ui.button("Добавить контакт").clicked() {
                        navigate = Some(Page::Add);
                    }
                    if app.directory.error.is_some() && ui.button("Обновить").clicked() {
                        action = Some(Action::Contacts);
                    }
                }
                Page::Add => {
                    if ui
                        .add_enabled(
                            !busy
                                && (!app.directory.title.trim().is_empty()
                                    || !app.directory.details.trim().is_empty())
                                && valid_phone(&app.directory.phone),
                            egui::Button::new("Добавить"),
                        )
                        .clicked()
                    {
                        let (mut first, mut last) =
                            (app.directory.title.trim(), app.directory.details.trim());
                        if first.is_empty() {
                            std::mem::swap(&mut first, &mut last);
                        }
                        action = Some(Action::AddContact {
                            first: first.into(),
                            last: last.into(),
                            phone: app
                                .directory
                                .phone
                                .chars()
                                .filter(|c| c.is_ascii_digit() || *c == '+')
                                .collect(),
                        });
                    }
                }
                Page::Group => {
                    if ui
                        .add_enabled(
                            !app.directory.title.trim().is_empty(),
                            egui::Button::new("Далее"),
                        )
                        .clicked()
                    {
                        navigate = Some(Page::Members);
                    }
                }
                Page::Members => {
                    if app.directory.error.is_some()
                        && app.directory.peers.is_empty()
                        && ui.button("Обновить").clicked()
                    {
                        action = Some(Action::Contacts);
                    }
                    if ui
                        .add_enabled(
                            !busy && !app.directory.members.is_empty(),
                            egui::Button::new("Создать"),
                        )
                        .clicked()
                    {
                        let users = app
                            .directory
                            .peers
                            .iter()
                            .filter(|p| {
                                p.id()
                                    .bot_api_dialog_id()
                                    .is_some_and(|id| app.directory.members.contains(&id))
                            })
                            .cloned()
                            .collect();
                        action = Some(Action::Group {
                            title: app.directory.title.trim().into(),
                            users,
                        });
                    }
                }
                Page::Channel => {
                    if ui
                        .add_enabled(
                            !busy && !app.directory.title.trim().is_empty(),
                            egui::Button::new("Создать"),
                        )
                        .clicked()
                    {
                        action = Some(Action::Channel {
                            title: app.directory.title.trim().into(),
                            about: app.directory.details.trim().into(),
                        });
                    }
                }
                Page::Visibility => {
                    if ui
                        .add_enabled(
                            !busy
                                && (!app.directory.public
                                    || !app.directory.details.trim().is_empty()),
                            egui::Button::new("Сохранить"),
                        )
                        .clicked()
                    {
                        if app.directory.public {
                            if let Some(peer) = app.directory.new_channel.clone() {
                                action = Some(Action::SetUsername {
                                    peer,
                                    username: app
                                        .directory
                                        .details
                                        .trim()
                                        .trim_start_matches('@')
                                        .into(),
                                });
                            }
                        } else {
                            finish = true;
                        }
                    }
                }
            }
        });
    };
    let modal = egui::Modal::new(egui::Id::unique("contacts-and-creation"))
        .frame(
            egui::Frame::new()
                .fill(palette_color("windowBg"))
                .corner_radius(8.)
                .inner_margin(egui::Margin::symmetric(16, 14)),
        )
        .show(root.ctx(), body);
    if let Some(id) = open_chat {
        app.directory.page = None;
        app.select_chat(id);
    } else if let Some(id) = open_story {
        app.directory.page = None;
        super::stories::open(app, id);
    } else if finish || (page == Page::Visibility && !writing && (close || modal.should_close())) {
        finish_channel(app);
    } else if !writing && (close || modal.should_close()) {
        app.directory.page = match page {
            Page::Add => Some(Page::Contacts),
            Page::Members => Some(Page::Group),
            _ => None,
        };
        app.directory.error = None;
    } else if let Some(page) = navigate {
        app.directory.page = Some(page);
        app.directory.error = None;
        app.directory.query.clear();
        if page == Page::Add {
            app.directory.title.clear();
            app.directory.details.clear();
            app.directory.phone.clear();
        }
    } else if let Some(action) = action {
        submit(app, action);
    }
}
