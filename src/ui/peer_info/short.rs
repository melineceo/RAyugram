//! The participants menu uses PeerShortInfoBox. A direct click goes to Profile::TopBar.
use super::*;
use crate::telegram::settings_security::labels::tr;
use crate::ui::{
    chats::{ellipsize, menu_row},
    history_menu::history_popup_frame,
};
use chrono::Datelike;
use std::{collections::VecDeque, sync::Arc};

#[derive(Default)]
pub(super) struct Card {
    pub(super) pending: Option<u64>,
    current: i32,
    total: i32,
    ready: Option<Arc<egui::ColorImage>>,
    cache: VecDeque<(i32, egui::TextureHandle)>,
    error: Option<String>,
    copied: Option<Instant>,
}

impl Card {
    pub(super) fn receive(&mut self, reply: Result<Page, String>) {
        self.pending = None;
        match reply {
            Ok(Page::ShortPhoto {
                index,
                total,
                image,
            }) if self.current == index => {
                self.total = total;
                self.ready = image;
                self.error = None;
                if total > 0 && self.ready.is_none() {
                    self.error = Some("Не удалось загрузить фотографию".into());
                }
            }
            Err(error) => self.error = Some(error),
            _ => {}
        }
    }
    fn turn(&mut self, step: i32) -> Option<i32> {
        if self.total <= 1 {
            return None;
        }
        self.current = (self.current + step).rem_euclid(self.total);
        self.pending = None;
        self.error = None;
        self.ready = None;
        if let Some(pos) = self.cache.iter().position(|(i, _)| *i == self.current) {
            let old = self.cache.remove(pos).unwrap();
            self.cache.push_front(old);
            return None;
        }
        Some(self.current)
    }

    fn upload(&mut self, ctx: &egui::Context) {
        if let Some(frame) = self.ready.take() {
            let texture = ctx.load_texture(
                "short-profile",
                Arc::unwrap_or_clone(frame),
                egui::TextureOptions::LINEAR,
            );
            self.cache.retain(|(i, _)| *i != self.current);
            self.cache.push_front((self.current, texture));
            self.cache.truncate(4);
        }
    }
}

pub(super) fn birthday(value: &profile::UserBirthday, today: chrono::NaiveDate) -> Option<String> {
    let mut text = value.text()?;
    if let Some(year) = value.year.filter(|year| *year > 0) {
        let age = today.year()
            - year
            - i32::from((today.month() as i32, today.day() as i32) < (value.month, value.day));
        if age > 0 {
            text.push_str(&format!(" ({})", count_text(age, ["год", "года", "лет"])));
        }
    }
    Some(text)
}

pub(super) fn copy_menu(response: &egui::Response, actions: &[(&str, &str)]) {
    egui::Popup::context_menu(response)
        .gap(5.)
        .frame(history_popup_frame())
        .show(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let width = actions
                .iter()
                .map(|(label, _)| {
                    ui.painter()
                        .layout_no_wrap(
                            (*label).into(),
                            FontId::proportional(13.),
                            color("windowFg"),
                        )
                        .size()
                        .x
                        .ceil()
                        + 34.
                })
                .fold(128., f32::max);
            ui.set_width(width);
            for &(label, value) in actions {
                let hit = menu_row(ui, None, label, color("windowFg"));
                if hit.clicked() || hit.secondary_clicked() {
                    ui.ctx().copy_text(value.to_owned());
                    ui.close();
                }
            }
        });
}

fn line(ui: &mut egui::Ui, text: &str, desc: &str, copy: &str, payload: &str, link: bool) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::hover());
    let bounds = r.shrink2(vec2(24., 0.));
    let text = ellipsize(ui, text, FontId::proportional(13.), bounds.width());
    let title = ui.painter().text(
        bounds.min + vec2(0., 25.),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(13.),
        color(if link {
            "windowActiveTextFg"
        } else {
            "windowFg"
        }),
    );
    let response = ui.interact(title, ui.scope_id().with(desc), Sense::click());
    if link && response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().hline(
            title.x_range(),
            title.bottom() - 1.,
            Stroke::new(1., color("windowActiveTextFg")),
        );
    }
    ui.painter().text(
        bounds.min + vec2(0., 46.),
        Align2::LEFT_CENTER,
        desc,
        FontId::proportional(13.),
        color("windowSubTextFg"),
    );
    copy_menu(&response, &[(copy, payload)]);
    response.clicked()
}

pub(super) fn footer_button(ui: &mut egui::Ui, foot: Rect, left: bool, label: &str) -> bool {
    let font = FontId::proportional(14.);
    let fg = color("windowActiveTextFg");
    let width = (ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), fg)
        .size()
        .x
        + 24.)
        .ceil();
    let x = if left {
        foot.left() + 12.
    } else {
        foot.right() - width - 12.
    };
    let rect = Rect::from_min_size(pos2(x, foot.center().y - 18.), vec2(width, 36.));
    let response = ui
        .interact(rect, ui.scope_id().with(label), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() {
        ui.painter().rect_filled(
            rect,
            5.,
            color(if response.is_pointer_button_down_on() {
                "windowBgRipple"
            } else {
                "windowBgOver"
            }),
        );
    }
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
    response.clicked()
}

// PeerShortInfoCover uses a vertical mask, separate from the radial profile background.
fn cover_shadow(ui: &egui::Ui, rect: Rect, top: u8, bottom: u8) {
    let mut mesh = egui::Mesh::default();
    for (left, right, alpha) in [
        (rect.left_top(), rect.right_top(), top),
        (rect.left_bottom(), rect.right_bottom(), bottom),
    ] {
        let ink = Color32::from_black_alpha(alpha);
        mesh.colored_vertex(left, ink);
        mesh.colored_vertex(right, ink);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    ui.painter_at(rect).add(mesh);
}

fn cover(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    card: &mut Card,
    info: Option<&Info>,
    open: &mut bool,
) -> Option<i32> {
    let side = ui.available_width();
    let (r, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    let private = app.ayu.streamer_mode;
    if !private {
        app.request_avatar(chat.id);
    }
    let texture = (!private)
        .then(|| {
            card.cache
                .iter()
                .find(|(i, _)| *i == card.current)
                .map(|(_, t)| t)
                .or_else(|| {
                    (card.current == 0)
                        .then(|| app.avatars.get(&chat.id))
                        .flatten()
                })
                .or_else(|| card.cache.front().map(|(_, t)| t))
        })
        .flatten();
    let radius = egui::CornerRadius {
        nw: 6,
        ne: 6,
        sw: 0,
        se: 0,
    };
    if let Some(texture) = texture {
        let size = texture.size_vec2();
        let uv = Rect::from_center_size(pos2(0.5, 0.5), Vec2::splat(size.min_elem()) / size);
        ui.painter().add(
            egui::epaint::RectShape::filled(r, radius, Color32::WHITE)
                .with_texture(texture.id(), uv),
        );
    } else {
        let inner = Rect::from_center_size(r.center(), Vec2::splat(side * 0.5));
        ui.painter().rect_filled(r, radius, color("windowBgOver"));
        widgets::avatar(ui, inner, None, app.display_text(&chat.title), chat.id);
    }
    let opacity =
        (1. - (ui.clip_rect().top() - r.top()).max(0.) / (r.height() - 80.).max(1.)).clamp(0., 1.);
    let mut labels = ui.painter().clone();
    labels.set_opacity(opacity);
    cover_shadow(
        ui,
        Rect::from_min_max(r.left_bottom() - vec2(0., 80.), r.max),
        0,
        (80. * opacity) as u8,
    );
    let name = ellipsize(
        ui,
        app.display_text(&chat.title),
        crate::ui::theme::semibold(15.),
        r.width() - 48.,
    );
    if opacity > 0. {
        labels.text(
            r.left_bottom() + vec2(25., -46.),
            Align2::LEFT_CENTER,
            name,
            crate::ui::theme::semibold(15.),
            Color32::WHITE,
        );
    }
    let status = super::visible_presence(ui, app, chat, info)
        .and_then(|p| profile::presence_text(&p, Local::now()))
        .map(|p| p.0)
        .unwrap_or_else(|| crate::ui::chats::chat_status(chat).0);
    if opacity > 0. {
        labels.text(
            r.left_bottom() + vec2(25., -23.),
            Align2::LEFT_CENTER,
            app.display_text(&status),
            FontId::proportional(13.),
            Color32::from_white_alpha(192),
        );
    }
    if !app.in_chat_window() || app.selected_chat != Some(chat.id) {
        let menu = crate::ui::window::context::menu(
            &response,
            response.id.with("profile-photo"),
            241.,
            1,
            |ui| {
                let hit = crate::ui::chats::menu_row_with_padding(
                    ui,
                    app.assets.menu.get(&assets::MenuIcon::NewWindow),
                    "Открыть в отдельном окне",
                    color("windowFg"),
                    13.,
                );
                (hit.clicked() || hit.secondary_clicked()).then_some(())
            },
        );
        if menu.is_some() {
            *open = true;
        }
    }
    if private {
        return None;
    }
    if card.pending.is_some() && card.current != 0 {
        egui::Spinner::new()
            .color(Color32::WHITE)
            .paint_at(ui, Rect::from_center_size(r.center(), Vec2::splat(30.)));
    }
    if let Some(reason) = &card.error
        && app.peer_info.result.as_ref().is_some_and(Result::is_ok)
    {
        let retry = ui
            .place(
                Rect::from_center_size(r.center(), vec2(130., 32.)),
                egui::Button::new("Повторить"),
            )
            .on_hover_text(reason);
        if retry.clicked() {
            card.error = None;
            return Some(card.current);
        }
    }
    if card.total > 1 {
        let top = r.top().max(ui.clip_rect().top());
        let bar_opacity = (1. - (top - r.top()) / (side - 37.).max(1.)).clamp(0., 1.);
        if top < r.bottom() {
            cover_shadow(
                ui,
                Rect::from_min_size(pos2(r.left(), top), vec2(side, 18.)).intersect(r),
                80,
                0,
            );
        }
        let visible = card.total.min(32);
        let start = (card.current - visible / 2).clamp(0, card.total - visible);
        let width = (side - 16. + 4.) / visible as f32;
        for n in 0..visible {
            let rect = Rect::from_min_size(
                pos2(r.left() + 8. + width * n as f32, top + 8.),
                vec2((width - 4.).max(1.), 2.),
            );
            if r.contains_rect(rect) {
                ui.painter().rect_filled(
                    rect,
                    1.,
                    Color32::from_white_alpha(
                        (bar_opacity
                            * if start + n == card.current {
                                255.
                            } else {
                                127.5
                            }) as u8,
                    ),
                );
            }
        }
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
            && let Some(at) = ui.input(|i| i.pointer.interact_pos())
        {
            return card.turn(if at.x - r.left() < side / 3. { -1 } else { 1 });
        }
    }
    None
}

pub(super) fn show(root: &mut egui::Ui, app: &mut RAyugramApp, chat: &Chat) {
    let mut card = app.peer_info.short.take().unwrap();
    card.upload(root.ctx());
    let body = crate::ui::window::body_rect(root);
    let width = (body.width() - 20.).clamp(120., 304.);
    let height = (body.height() - if app.story_view.viewer_card{66.}else{20.}).max(145.);
    let id = egui::Id::unique(("short-member", chat.id));
    let mut actions = Vec::new();
    let mut open = false;
    let mut next = None;
    let mut personal = None;
    let mut toggle_phone = false;
    let info = app.peer_info.result.as_ref().and_then(|v| v.as_ref().ok());
    let modal = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .constrain_to(body)
                .default_size(vec2(width, height))
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
        )
        .frame(egui::Frame::new().fill(color(if app.story_view.viewer_card{"groupCallMembersBg"}else{"windowBg"})).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(root.ctx(), |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            egui::ScrollArea::vertical()
                .id_salt(("card", chat.id, app.peer_info.token))
                .max_height(height - 54.)
                .show(ui, |ui| {
                    next = cover(ui, app, chat, &mut card, info, &mut open);
                    if let Some(data) = info.filter(|_| !app.ayu.streamer_mode) {
                        if let Some(channel) = data.personal_channel.as_deref()
                            && let Some(name) = channel.username().filter(|s| !s.is_empty())
                            && line(
                                ui,
                                &title(channel),
                                "Личный канал",
                                "Копировать ссылку",
                                &format!("https://t.me/{name}"),
                                true,
                            )
                        {
                            personal = Some(channel.clone());
                        }
                        if let Some(phone) = data.phone.as_deref().filter(|p| !p.is_empty()) {
                            let number = profile::format_phone(phone);
                            if app.account.id==chat.id {
                                let hit=super::field(ui,"","Телефон",false);
                                toggle_phone=crate::ui::settings_profile::phone::show(ui,&hit,app,&number,false).0;
                            }else{
                                line(ui,&number,"Телефон","Копировать номер телефона",&number,false);
                            }
                        }
                        if !data.bio.is_empty() {
                            bio_padded(ui, chat, data, &mut actions, true);
                        }
                        if let Some(name) = data.username() {
                            let text = format!("@{name}");
                            if line(
                                ui,
                                &text,
                                "Имя пользователя",
                                "Копировать имя пользователя",
                                &text,
                                true,
                            ) {
                                ui.ctx().copy_text(format!("https://t.me/{name}"));
                                card.copied = Some(Instant::now());
                            }
                        }
                        if let Some(date) = data
                            .birthday
                            .as_ref()
                            .and_then(|b| birthday(b, Local::now().date_naive()))
                        {
                            line(ui, &date, "День рождения", "Копировать", &date, false);
                        }
                    }
                    if let Some(Err(why)) = &app.peer_info.result {
                        error_row(ui, why, Action::Reload, &mut actions);
                    }
                });
            let (foot, _) = ui.allocate_exact_size(vec2(width, 54.), Sense::hover());
            if footer_button(ui, foot, false, "Закрыть") {
                actions.push(Action::Back);
            }
            if chat.id != app.account.id
                && footer_button(
                    ui,
                    foot,
                    true,
                    match chat.kind {
                        ChatKind::Channel=>tr("lng_profile_view_channel","Перейти к каналу"),
                        ChatKind::Group=>tr("lng_view_button_group","Перейти в группу"),
                        _=>tr("lng_profile_send_message", "Отправить сообщение"),
                    },
                )
            {
                actions.push(Action::Chat);
            }
        });
    if let Some(start) = card.copied
        && show_notice(root, start, "Ссылка скопирована в буфер обмена.")
    {
        card.copied = None;
    }
    app.peer_info.short = Some(card);
    if toggle_phone{crate::ui::settings_profile::phone::toggle(app);}
    if modal.should_close() {
        return apply(app, chat, Action::Back);
    }
    if open {
        app.remember_discovered_chat(chat.clone());
        app.open_peer_window(chat.id);
        return;
    }
    if let Some(channel) = personal {
        if app.story_view.viewer_card {crate::ui::stories::close(app);}
        app.peer_info = State::default();
        app.open_discovered_peer(&channel);
        return;
    }
    if let Some(index) = next {
        request(app, chat.id, Request::ShortPhoto(index));
    }
    for action in actions {
        if matches!(action, Action::Reload) {
            let parent = app.peer_info.parent_profile.take();
            let card = app.peer_info.short.take();
            load(app, chat.id, Some(chat.clone()));
            app.peer_info.parent_profile = parent;
            app.peer_info.short = card;
            if !app.ayu.streamer_mode && let Some(card) = &mut app.peer_info.short
                && card.error.take().is_some() {
                let index = card.current;
                request(app, chat.id, Request::ShortPhoto(index));
            }
        } else {
            if app.story_view.viewer_card && matches!(action,Action::Chat){
                crate::ui::stories::close(app);
            }
            apply(app, chat, action);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn turn_wraps_and_invalidates_in_flight_photo() {
        let mut state = State {
            short: Some(Card {
                current: 0,
                total: 6,
                pending: Some(111),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(state.awaiting(111));
        assert_eq!(state.short.as_mut().unwrap().turn(-1), Some(5));
        assert!(!state.awaiting(111));
        state.short.as_mut().unwrap().pending = Some(123);
        state.receive_page(
            111,
            Ok(Page::ShortPhoto {
                index: 0,
                total: 777,
                image: None,
            }),
        );
        let card = state.short.as_mut().unwrap();
        assert_eq!((card.total, card.pending), (6, Some(123)));
        assert_eq!(card.turn(1), Some(0));
    }
    #[test]
    fn birthday_uses_local_anniversary_and_no_inferred_year() {
        let mut b = profile::UserBirthday {
            day: 1,
            month: 2,
            year: Some(2000),
        };
        let on = |day| chrono::NaiveDate::from_ymd_opt(2022, day, 1).unwrap();
        assert!(birthday(&b, on(1)).unwrap().ends_with("(21 год)"));
        assert!(birthday(&b, on(2)).unwrap().ends_with("(22 года)"));
        b.year = None;
        assert!(!birthday(&b, on(2)).unwrap().contains('('));
    }
}
