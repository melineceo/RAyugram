use super::super::preview::Attachment as Media;
use super::*;
use crate::{
    model::format_message_time,
    ui::{assets::MenuIcon, bubble::AyuBubbleSettings, history_menu},
};
use grammers_client::media::Media as Raw;
use grammers_tl_types::enums::MessageMedia;

pub(super) type View = super::super::preview::View;

fn source(item: &EphemeralMessage) -> Option<Raw> {
    item.media.clone().and_then(Raw::from_raw)
}
pub(super) fn has_caption(item: &EphemeralMessage) -> bool {
    match source(item) {
        Some(Raw::Photo(_)) => true,
        Some(Raw::Document(doc)) => !doc.raw.round && !doc.raw.voice,
        _ => false,
    }
}
pub(super) fn editable(item: &EphemeralMessage) -> bool {
    item.rich_message.is_none()
        && (matches!(
            item.media,
            None | Some(MessageMedia::Empty) | Some(MessageMedia::WebPage(_))
        ) || has_caption(item))
}

fn empty(ui: &mut egui::Ui, area: Rect) {
    let width = 264_f32.min(area.width());
    let title = tr("lng_welcome_messages_empty_title", "Новое приветствие");
    let about = tr(
        "lng_welcome_messages_empty_about",
        "Приветствие будет автоматически отправляться новым участникам.",
    );
    let fg = color("msgServiceFg");
    let layout = |s: &str, font: FontId, leading: f32| {
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = (width - 32.).max(1.);
        job.halign = egui::Align::Center;
        job.append(
            s,
            0.,
            egui::TextFormat {
                font_id: font,
                line_height: Some(leading),
                color: fg,
                ..Default::default()
            },
        );
        ui.painter().layout_job(job)
    };
    let name = layout(title, semibold(16.), 22.);
    let text = layout(about, FontId::proportional(13.), 18.);
    let h = 38. + 76. + 30. + name.size().y + 10. + text.size().y + 28.;
    let r = Rect::from_center_size(area.center(), vec2(width, h));
    let p = ui.painter_at(area);
    p.rect_filled(r, 12., color("msgServiceBg"));
    let icon = assets::load_svg_mask(
        ui.ctx(),
        "welcome-empty",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/large_welcome.svg"
        )),
        (80. * ui.ctx().pixels_per_point()).round().max(1.) as u32,
    );
    assets::paint_icon(
        &p,
        &icon,
        Rect::from_center_size(r.center_top() + vec2(0., 76.), vec2(80., 76.)),
        fg,
    );
    let at = r.center_top() + vec2(0., 38. + 76. + 30.);
    p.galley(at + vec2(0., name.size().y + 10.), text, fg);
    p.galley(at, name, fg);
}

enum Action {
    Edit(i32),
    Delete(i32),
    Select(i32),
}
fn options(
    hit: &egui::Response,
    app: &App,
    item: &EphemeralMessage,
    text: &TextWithEntities,
    revealed: bool,
    editing: bool,
) -> Option<Action> {
    egui::Popup::context_menu(hit)
        .style(history_menu::menu_style)
        .width(218.)
        .frame(history_menu::history_popup_frame())
        .show(|ui| {
            ui.set_width(218.);
            let mut row = |icon: MenuIcon, label: &str| {
                let r =
                    chats::menu_row(ui, Some(&app.assets.menu[&icon]), label, color("windowFg"));
                if r.clicked() || r.secondary_clicked() {
                    ui.close();
                    true
                } else {
                    false
                }
            };
            if !item.noforwards
                && !text.text.is_empty()
                && (revealed || !rich_text::hidden_spoilers(text))
                && row(MenuIcon::Copy, "Копировать текст")
            {
                chats::field::clipboard::copy(ui.ctx(), text, app.account.id);
                return None;
            }
            if editing && editable(item) && row(MenuIcon::Edit, "Изменить") {
                return Some(Action::Edit(item.id));
            }
            if row(MenuIcon::Delete, "Удалить") {
                return Some(Action::Delete(item.id));
            }
            if row(MenuIcon::Checklist, "Выделить") {
                return Some(Action::Select(item.id));
            }
            None
        })
        .and_then(|r| r.inner)
}
fn attached(a: &EphemeralMessage, b: &EphemeralMessage) -> bool {
    a.from_id == b.from_id && a.out == b.out && a.date.abs_diff(b.date) < 900
}
impl Screen {
    pub(super) fn history(&mut self, ui: &mut egui::Ui, app: &mut App) {
        let area = ui.available_rect_before_wrap();
        if !area.is_positive() {
            return;
        }
        appearance::paint_wallpaper(ui, &app.appearance, &app.assets.background, area, 0.);
        if let Some(error) = &self.error {
            let r = Rect::from_center_size(
                area.center_top() + vec2(0., 28.),
                vec2(area.width().min(430.), 36.),
            );
            let resp = ui
                .interact(r, ui.scope_id().with("retry-welcome"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let p = ui.painter_at(r);
            p.rect_filled(r, 8., color("msgServiceBg"));
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                format!("{} · Повторить", error),
                semibold(13.),
                color("msgServiceFg"),
            );
            if resp.clicked() {
                self.send(app, Request::List);
            }
            return;
        }
        if self.items.is_empty() {
            if self.limit.is_some() {
                empty(ui, area)
            } else {
                egui::Spinner::new()
                    .paint_at(ui, Rect::from_center_size(area.center(), Vec2::splat(32.)));
            }
            return;
        }
        let style = AyuBubbleSettings::new(
            app.ayu.message_bubble_radius as u8,
            app.ayu.wide_multiplier as f32,
            app.ayu.remove_message_tail,
        );
        let w = chats::service_width(
            area.width(),
            chats::is_wide_chat(&app.appearance, area.width()),
        );
        let max = (w - 56.).min(style.max_bubble_width()).max(100.) - 22.;
        let note = chats::service::Layout::new(
            ui,
            tr(
                "lng_welcome_messages_preview_about",
                "Новые участники увидят это сообщение при вступлении",
            ),
            None,
            w,
        );
        let mut h = note.height() + 20.;
        let mut rows = vec![];
        let hidden = app.ayu.streamer_mode;
        let mut action = None;
        for (i, item) in self.items.iter().enumerate() {
            let id = ui
                .scope_id()
                .with(("welcome-message", self.account, self.chat, item.id));
            let mut text = if hidden {
                TextWithEntities::plain("…")
            } else {
                rich(item)
            };
            let prev = i > 0 && attached(&self.items[i - 1], item);
            let next = self.items.get(i + 1).is_some_and(|n| attached(item, n));
            let raw = (!hidden).then(|| source(item)).flatten();
            let media = raw.as_ref().and_then(|m| Media::new(app, m, max));
            if text.text.is_empty()
                && media.is_none()
                && let Some(raw) = &raw
            {
                text = TextWithEntities::plain(crate::telegram::dialog_attachment(raw).0)
            }
            let revealed = ui.data(|d| d.get_temp::<bool>(id.with("reveal")).unwrap_or(false));
            let colors = if item.out {
                rich_text::TextColors::outgoing()
            } else {
                rich_text::TextColors::incoming()
            };
            let g = (!text.text.is_empty()).then(|| {
                rich_text::galley_with_emoji(
                    ui,
                    &text,
                    &colors,
                    max,
                    revealed,
                    13.,
                    &app.emoji_panel.media,
                )
            });
            let time = ui.painter().layout_no_wrap(
                format_message_time(i64::from(item.date)),
                FontId::proportional(13.),
                color(if item.out {
                    "msgOutDateFg"
                } else {
                    "msgInDateFg"
                }),
            );
            let mut size = g.as_ref().map_or(Vec2::ZERO, |g| g.size());
            let mut line = g
                .as_ref()
                .and_then(|t| t.rows.last())
                .map_or(0., |r| r.rect().width());
            if let Some(media) = &media {
                size.y += media.size.y + if g.is_some() { 5. } else { 0. };
                size.x = size.x.max(media.size.x);
                if item.invert_media {
                    line = max
                }
            }
            line += 12. + time.size().x;
            if g.is_none() || line > max {
                size.y += 14.;
            } else {
                size.x = size.x.max(line);
            }
            size.x = size.x.max(time.size().x);
            size += vec2(22., 16.);
            h += if prev { 2. } else { 8. };
            rows.push((
                item, id, text, raw, media, g, time, prev, next, revealed, size, h,
            ));
            h += size.y;
        }
        h += 10.;
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(("welcome-history", self.account, self.chat))
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        if self.scroll_bottom {
            scroll = scroll.vertical_scroll_offset(h);
            self.scroll_bottom = false
        }
        scroll.show(ui, |ui| {
            ui.set_min_height(h.max(area.height()));
            let start = ui.max_rect().min + vec2(0., (area.height() - h).max(0.));
            note.paint(ui.painter(), start.x + w / 2., start.y + 10.);
            for (item, id, text, raw, media, g, time, prev, next, mut revealed, size, y) in rows {
                let right = item.out && w == area.width();
                let pos = start + vec2(if right { w - size.x - 16. } else { 16. }, y);
                let r = Rect::from_min_size(pos, size);
                if !ui.is_rect_visible(r) {
                    continue;
                }
                if self.selected.contains(&item.id) {
                    ui.painter().rect_filled(
                        Rect::from_min_size(
                            pos2(area.left(), r.top() - 1.),
                            vec2(area.width(), r.height() + 2.),
                        ),
                        0.,
                        color("windowActiveTextFg").linear_multiply(0.14),
                    );
                }
                let mut hit = ui.interact(r, id, Sense::click());
                let sticker = media.as_ref().is_some_and(Media::sticker);
                if !sticker {
                    let bg = color(if item.out { "msgOutBg" } else { "msgInBg" });
                    ui.painter()
                        .rect_filled(r, chats::bubble_radii(right, prev, next, style), bg);
                    if !style.remove_tail && !next {
                        use crate::ui::bubble::{BUBBLE_TAIL_HEIGHT, BUBBLE_TAIL_WIDTH};
                        let s = vec2(BUBBLE_TAIL_WIDTH, BUBBLE_TAIL_HEIGHT);
                        let (at, uv) = if right {
                            (
                                r.right_bottom() - vec2(0., s.y),
                                Rect::from_min_max(pos2(1., 0.), pos2(0., 1.)),
                            )
                        } else {
                            (
                                r.left_bottom() - s,
                                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                            )
                        };
                        ui.painter().image(
                            app.assets.bubble_tail.id(),
                            Rect::from_min_size(at, s),
                            uv,
                            bg,
                        );
                    }
                }
                let at = pos + vec2(11., 8.);
                if let (Some(m), Some(raw)) = (&media, &raw) {
                    let dy = if item.invert_media {
                        g.as_ref().map_or(0., |g| g.size().y + 5.)
                    } else {
                        0.
                    };
                    let rect = Rect::from_min_size(at + vec2(0., dy), m.size);
                    if let Some(resp) = m.paint(
                        ui,
                        app,
                        &mut self.view,
                        id.with("attachment"),
                        rect,
                        self.chat,
                        raw,
                        &text,
                        item.date,
                        item.noforwards,
                        !self.selected.is_empty(),
                    ) {
                        hit = hit.union(resp);
                    }
                }
                if let Some(g) = g {
                    let dy = if item.invert_media {
                        0.
                    } else {
                        media.as_ref().map_or(0., |m| m.size.y + 5.)
                    };
                    let rect = Rect::from_min_size(at + vec2(0., dy), g.size());
                    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(rect));
                    let (resp, link) = rich_text::show_label(
                        &mut child,
                        id.with("text"),
                        &text,
                        g.clone(),
                        &mut revealed,
                        !item.noforwards,
                    );
                    hit = hit.union(resp);
                    if let Some(link) = link
                        && self.selected.is_empty()
                    {
                        link.open(app);
                    }
                    if revealed {
                        ui.data_mut(|d| d.insert_temp(id.with("reveal"), true));
                    }
                    for (doc, box_) in rich_text::inline_emoji_rects(&text, &g, revealed) {
                        if child.is_rect_visible(box_.translate(rect.min.to_vec2())) {
                            app.emoji_panel.media.include_dialog_emoji([doc]);
                        }
                        app.emoji_panel.media.paint_inline_preview(
                            &child,
                            doc,
                            box_.translate(rect.min.to_vec2()),
                            crate::ui::power::effective(ui.ctx()).emoji_panel,
                            color("windowFg"),
                        );
                    }
                }
                ui.painter().galley(
                    r.right_bottom() - time.size() - vec2(9., 3.),
                    time,
                    color("msgInDateFg"),
                );
                if !hidden && self.pending.is_none() {
                    if !self.selected.is_empty() && hit.clicked() {
                        action = Some(Action::Select(item.id));
                    }
                    if let Some(selected) =
                        options(&hit, app, item, &text, revealed, self.selected.is_empty())
                    {
                        action = Some(selected)
                    }
                }
            }
        });
        match action {
            Some(Action::Edit(id)) => self.begin_edit(id),
            Some(Action::Select(id)) => {
                if !self.selected.remove(&id) {
                    self.selected.insert(id);
                }
                self.focus = true;
            }
            Some(Action::Delete(id)) => self.confirm = Some(vec![id]),
            None => (),
        }
    }
}
