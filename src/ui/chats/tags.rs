//! Saved Messages uses tags in place of the usual reaction toggle.
//! Coupled to dialogs_search_tags.cpp and history_view_context_menu.cpp.
use super::{MainAction, MenuClick, inline_reactions::paint_reaction, peer_search};
use crate::{
    app::RAyugramApp as App,
    reactions::model::ReactionId,
    telegram::settings_security::labels::tr,
    ui::{
        assets::load_adaptive_mask, calls::join, channel_tools::resource, emoji_panel::packs,
        history_menu, paint_icon, theme::color,
    },
};
use eframe::egui::{
    self, Align2, Color32, Context, FontId, Id, Rect, Response, Sense, Ui, Vec2, pos2, vec2,
};

fn filter_id(ctx: &Context, chat: i64) -> Id {
    Id::unique(("saved-search-tags", ctx.viewport_id(), chat))
}
fn edit_id(ctx: &Context) -> Id {
    Id::unique(("saved-tag-name", ctx.viewport_id()))
}
fn mark(ctx: &Context, chat: i64, message: i32) -> Id {
    filter_id(ctx, chat).with(("tag-press", message))
}

pub(super) fn reset(ctx: &Context, chat: i64) {
    let key = filter_id(ctx, chat);
    ctx.data_mut(|d| d.remove::<Filter>(key));
}

#[derive(Clone)]
struct Filter {
    generation: u64,
    ids: Vec<ReactionId>,
}
fn set(ctx: &Context, app: &App, chat: i64, ids: Vec<ReactionId>) {
    let key = filter_id(ctx, chat);
    ctx.data_mut(|d| {
        d.insert_temp(
            key,
            Filter {
                generation: app.auth_generation,
                ids,
            },
        )
    });
}
pub(super) fn selected(ctx: &Context, app: &App, chat: i64) -> Option<Vec<ReactionId>> {
    if !app.chat_search_active || chat != app.account.id || !app.account.premium {
        return None;
    }
    let key = filter_id(ctx, chat);
    ctx.data(|d| d.get_temp::<Filter>(key))
        .filter(|v| v.generation == app.auth_generation && !v.ids.is_empty())
        .map(|v| v.ids)
}
pub(super) fn search(ctx: &Context, app: &mut App, tag: ReactionId) {
    let chat = app.account.id;
    if app.selected_chat != Some(chat) || !app.account.premium {
        return;
    }
    app.chat_search_active = true;
    app.chat_search.clear();
    app.channel_tools.search.author = None;
    peer_search::reset_scope(ctx, app, chat);
    set(ctx, app, chat, vec![tag]);
    let input = peer_search::input_id(ctx, app, chat);
    ctx.memory_mut(|m| m.request_focus(input));
    ctx.request_repaint();
}
fn toggle(ids: &mut Vec<ReactionId>, tag: ReactionId, shift: bool) {
    if let Some(i) = ids.iter().position(|t| *t == tag) {
        ids.remove(i);
    } else {
        if !shift {
            ids.clear();
        }
        ids.push(tag);
    }
}

pub(super) fn base_width(ui: &Ui, s: &str) -> f32 {
    36. + ui
        .painter()
        .layout_no_wrap(s.to_owned(), FontId::proportional(12.), color("windowFg"))
        .size()
        .x
        .round()
}
/// reactionInlineTag*, in logical pixels. The dot is present on message tags only.
pub(super) fn shape(ui: &Ui, rect: Rect, fill: Color32, dot: bool) {
    let (x, y) = (rect.left(), rect.top());
    let right = rect.right();
    let cy = rect.center().y;
    let mut points = Vec::with_capacity(23);
    let mut arc = |x: f32, y: f32, r: f32, from: f32, to: f32| {
        for i in 0..=4 {
            let a = (from + (to - from) * i as f32 / 4.).to_radians();
            points.push(pos2(x + r * a.cos(), y + r * a.sin()));
        }
    };
    let angle = (5f32 / 8.).atan().to_degrees();
    arc(x + 6., y + 6., 6., 180., 270.);
    arc(right - 8., y + 3., 3., -90., -angle);
    arc(right - 3., cy, 3., -angle, angle);
    arc(right - 8., rect.bottom() - 3., 3., angle, 90.);
    arc(x + 6., rect.bottom() - 6., 6., 90., 180.);
    ui.painter().add(egui::Shape::convex_polygon(
        points,
        fill,
        egui::Stroke::NONE,
    ));
    if dot {
        ui.painter().circle_filled(
            pos2(right - 7.5, cy),
            2.5,
            color("windowBg").gamma_multiply(0.4),
        );
    }
}

pub(super) fn bar(ui: &mut Ui, app: &App, chat: i64, actions: &mut Vec<MainAction>) {
    let mut active = selected(ui.ctx(), app, chat).unwrap_or_default();
    let mut items: Vec<_> = app
        .saved_tags
        .mine
        .iter()
        .filter(|t| t.count > 0 || active.contains(&t.reaction))
        .map(|t| {
            let mut s = t.title.clone().unwrap_or_default();
            if t.count > 0 {
                if !s.is_empty() {
                    s.push(' ');
                }
                s.push_str(&t.count.to_string());
            }
            (Some(t.reaction.clone()), s)
        })
        .collect();
    for tag in &active {
        if !items.iter().any(|(id, _)| id.as_ref() == Some(tag)) {
            items.push((Some(tag.clone()), String::new()));
        }
    }
    if !app.account.premium {
        items.insert(
            0,
            (
                None,
                if items.is_empty() {
                    tr("lng_add_tag_button", "Добавить теги")
                } else {
                    tr("lng_unlock_tags", "Разблокировать")
                }
                .to_string(),
            ),
        );
    }
    if items.is_empty() {
        return;
    }
    let area = ui.available_rect_before_wrap();
    let start = area.min + vec2(11., 6.);
    let mut pos = start;
    let width = (area.width() - 22.).max(1.);
    let mut slots = Vec::new();
    for (id, s) in items {
        let w = (base_width(ui, &s) - if id.is_some() { 0. } else { 7. }).min(width);
        if pos.x > start.x && pos.x + w > start.x + width {
            pos.x = start.x;
            pos.y += 26.;
        }
        let r = Rect::from_min_size(pos, vec2(w, 22.));
        pos.x += w + 8.;
        slots.push((id, s, r));
    }
    ui.allocate_exact_size(vec2(area.width(), pos.y - area.top() + 27.), Sense::hover());
    for (id, s, r) in slots {
        let selected = id.as_ref().is_some_and(|tag| active.contains(tag));
        let hit = ui
            .interact(
                r,
                ui.scope_id().with(("saved-search-tag", &id)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let (bg, ink) = if selected {
            ("dialogsBgActive", "dialogsTextFgActive")
        } else if id.is_none() {
            ("lightButtonBgOver", "lightButtonFgOver")
        } else {
            ("dialogsBgOver", "windowSubTextFg")
        };
        shape(ui, r, color(bg), false);
        let icon = Rect::from_min_size(r.min + vec2(5., 2.), Vec2::splat(18.));
        if let Some(ref tag) = id {
            paint_reaction(ui, app, tag, icon, color(ink), actions);
        } else {
            let lock =
                load_adaptive_mask(ui.ctx(), "tags-locked", resource!("dialogs/mini_tag_lock"));
            paint_icon(
                ui.painter(),
                &lock,
                Rect::from_center_size(icon.center() - vec2(2., 0.), Vec2::splat(16.)),
                color(ink),
            );
        }
        ui.painter_at(r).text(
            r.left_center() + vec2(if id.is_some() { 26. } else { 20. }, 0.),
            Align2::LEFT_CENTER,
            s,
            FontId::proportional(12.),
            color(ink),
        );
        if !app.account.premium {
            if hit.menu_click() {
                actions.push(MainAction::TagInfo);
            }
        } else if let Some(tag) = id {
            popup(app, chat, None, &tag, &hit, actions);
            if hit.clicked() {
                toggle(&mut active, tag, ui.input(|i| i.modifiers.shift));
                set(ui.ctx(), app, chat, active.clone());
                let input = peer_search::input_id(ui.ctx(), app, chat);
                ui.memory_mut(|m| m.request_focus(input));
            }
        }
    }
}

pub(super) fn clicked_tag(ctx: &Context, chat: i64, message: i32) -> bool {
    let key = mark(ctx, chat, message);
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(key)) == Some(pass)
}
pub(super) fn message(
    ui: &Ui,
    app: &App,
    chat: i64,
    message: i32,
    id: &ReactionId,
    hit: &Response,
    actions: &mut Vec<MainAction>,
) {
    if chat != app.account.id {
        return;
    }
    if hit.secondary_clicked() {
        let key = mark(ui.ctx(), chat, message);
        let pass = ui.ctx().cumulative_pass_nr();
        ui.data_mut(|d| d.insert_temp(key, pass));
    }
    if app.account.premium {
        popup(app, chat, Some(message), id, hit, actions);
        if hit.clicked() {
            actions.push(MainAction::SearchTag(id.clone()));
        }
    } else if hit.menu_click() {
        actions.push(MainAction::TagInfo);
    }
}

fn row(ui: &mut Ui, name: &'static str, asset: [&[u8]; 3], label: &str, red: bool) -> bool {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
    let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.hovered() {
        ui.painter().rect_filled(r, 0., color("menuBgOver"));
    }
    let icon = load_adaptive_mask(ui.ctx(), name, asset);
    let ink = if red {
        color("attentionButtonFg")
    } else {
        color("windowFg")
    };
    paint_icon(
        ui.painter(),
        &icon,
        Rect::from_center_size(r.left_center() + vec2(27., 0.), Vec2::splat(24.)),
        if red { ink } else { color("windowBoldFg") },
    );
    ui.painter().text(
        r.left_center() + vec2(54., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.),
        ink,
    );
    hit.menu_click()
}
fn title(existing: bool) -> &'static str {
    if existing {
        tr("lng_context_tag_edit_name", "Изменить название")
    } else {
        tr("lng_context_tag_add_name", "Добавить название")
    }
}
fn popup(
    app: &App,
    chat: i64,
    message: Option<i32>,
    tag: &ReactionId,
    hit: &Response,
    actions: &mut Vec<MainAction>,
) {
    let opening = hit.secondary_clicked();
    let ctx = &hit.ctx;
    if !opening && !egui::Popup::is_id_open(ctx, egui::Popup::default_response_id(hit)) {
        return;
    }
    egui::Popup::context_menu(hit)
        .frame(history_menu::history_popup_frame())
        .width(195.)
        .show(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.set_width(195.);
            if message.is_some()
                && row(
                    ui,
                    "tag-filter",
                    resource!("menu/tag_filter"),
                    tr("lng_context_filter_by_tag", "Искать по тегу"),
                    false,
                )
            {
                actions.push(MainAction::SearchTag(tag.clone()));
                ui.close();
            }
            let name = app.saved_tags.title(tag);
            if row(
                ui,
                "tag-rename",
                resource!("menu/tag_rename"),
                title(name.is_some()),
                false,
            ) {
                let edit = Edit {
                    account: chat,
                    generation: app.auth_generation,
                    tag: tag.clone(),
                    before: name.is_some(),
                    text: name.unwrap_or_default().to_owned(),
                    focus: true,
                    error: false,
                };
                let key = edit_id(ctx);
                ctx.data_mut(|d| d.insert_temp(key, edit));
                ui.close();
            }
            if let Some(message) = message
                && row(
                    ui,
                    "tag-remove",
                    resource!("menu/tag_remove"),
                    tr("lng_context_remove_tag", "Убрать тег"),
                    true,
                )
            {
                if app.message(chat, message).is_some_and(|m| {
                    m.reactions.reactions_as_tags()
                        && m.reactions.counts().iter().any(|r| r.id == *tag)
                }) {
                    actions.push(MainAction::Reaction(chat, message, tag.clone()));
                }
                ui.close();
            }
            if let ReactionId::CustomEmoji(doc) = tag {
                packs::tag_footer(ui, app, chat, *doc, opening);
            }
        });
}
#[derive(Clone)]
struct Edit {
    account: i64,
    generation: u64,
    tag: ReactionId,
    before: bool,
    text: String,
    focus: bool,
    error: bool,
}
pub(super) fn editor(root: &Ui, app: &mut App, inline: &mut Vec<i64>) {
    let key = edit_id(root.ctx());
    let Some(mut edit) = root.data_mut(|d| {
        let e = d.get_temp::<Edit>(key);
        d.remove::<Edit>(key);
        e
    }) else {
        return;
    };
    if edit.account != app.account.id
        || !app.account.premium
        || edit.generation != app.auth_generation
        || app.selected_chat != Some(edit.account)
    {
        return;
    }
    let mut ok = false;
    let mut cancel = false;
    let modal = join::dialog(root, "saved-tag-rename").show(root.ctx(), |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(320., 156.), Sense::hover());
        join::heading(ui, r, title(edit.before));
        ui.painter().text(
            r.min + vec2(24., 57.),
            Align2::LEFT_CENTER,
            tr("lng_edit_tag_about", "Вы можете дать название эмодзи-тегу."),
            FontId::proportional(13.),
            color("windowFg"),
        );
        let line = Rect::from_min_size(r.min + vec2(24., 72.), vec2(272., 29.));
        let mut actions = vec![];
        paint_reaction(
            ui,
            app,
            &edit.tag,
            Rect::from_center_size(line.left_center() + vec2(10., 0.), Vec2::splat(18.)),
            color("windowFg"),
            &mut actions,
        );
        inline.extend(actions.into_iter().filter_map(|a| {
            if let MainAction::VisibleInlineEmoji(id) = a {
                Some(id)
            } else {
                None
            }
        }));
        let mut field = line;
        field.min.x += 24.;
        let id = key.with("title");
        if edit.focus && !ui.is_sizing_pass() {
            edit.focus = false;
            ui.memory_mut(|m| m.request_focus(id));
            let mut s = egui::text_edit::TextEditState::default();
            s.cursor.set_char_range(Some(egui::text::CCursorRange::one(
                egui::text::CCursor::end_of_str(&edit.text),
            )));
            s.store(ui.ctx(), id);
        }
        let response = ui.put(
            field,
            egui::TextEdit::singleline(&mut edit.text)
                .id(id)
                .frame(egui::Frame::NONE)
                .font(FontId::proportional(14.))
                .char_limit(24)
                .margin(egui::Margin::ZERO)
                .align(Align2::LEFT_CENTER)
                .hint_text(tr("lng_edit_tag_name", "Название")),
        );
        if response.changed() {
            edit.error = false;
        }
        let remaining = 12 - edit.text.encode_utf16().count() as i32;
        if remaining <= 3 {
            ui.painter().text(
                line.right_center(),
                Align2::RIGHT_CENTER,
                remaining.to_string(),
                FontId::proportional(12.),
                color(if remaining < 0 {
                    "boxTextFgError"
                } else {
                    "windowSubTextFg"
                }),
            );
        }
        ui.painter().hline(
            line.x_range(),
            line.bottom(),
            (
                if response.has_focus() || edit.error {
                    2.
                } else {
                    1.
                },
                color(if edit.error {
                    "boxTextFgError"
                } else if response.has_focus() {
                    "windowActiveTextFg"
                } else {
                    "inputBorderFg"
                }),
            ),
        );
        let buttons = join::footer(ui, r, "Сохранить", true);
        cancel = buttons.1;
        if buttons.0 || response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            if remaining >= 0 {
                ok = true;
            } else {
                edit.error = true;
                response.request_focus();
            }
        }
    });
    if cancel || modal.should_close() {
        return;
    }
    if ok {
        if app.saved_tags.title(&edit.tag).unwrap_or_default() != edit.text {
            app.load_saved_tags(Some((edit.tag, edit.text)));
        }
    } else {
        root.data_mut(|d| d.insert_temp(key, edit));
    }
}

// Reactions::Selector::extendTopForCategoriesAndAbout and
// defaultEmojiPanAbout. Keep the strip anchored even when a translation
// wraps. The label uses the narrowest width with the same line count.
pub(super) struct Hint {
    text: std::sync::Arc<egui::Galley>,
    link: std::ops::Range<usize>,
}
impl Hint {
    pub(super) fn new(response: &Response, premium: bool, width: f32) -> Self {
        let painter = response.ctx.layer_painter(response.layer_id);
        let mut job = egui::text::LayoutJob::default();
        job.halign = egui::Align::Center;
        let mut add = |s: &str, c| {
            job.append(
                s,
                0.,
                egui::TextFormat {
                    font_id: FontId::proportional(11.),
                    line_height: Some(15.),
                    color: color(c),
                    ..Default::default()
                },
            )
        };
        let link = if premium {
            add(
                tr(
                    "lng_add_tag_about",
                    "Добавьте эмодзи-тег для быстрого поиска.",
                ),
                "windowSubTextFg",
            );
            0..0
        } else {
            let url = tr("lng_subscribe_tag_link", "Подробнее…");
            let (a, b) = tr(
                "lng_subscribe_tag_about",
                "Эмодзи-теги для «Избранного». {link}",
            )
            .split_once("{link}")
            .unwrap_or_default();
            add(a, "windowSubTextFg");
            add(url, "windowActiveTextFg");
            add(b, "windowSubTextFg");
            let begin = a.chars().count();
            begin..begin + url.chars().count()
        };
        let mut max = (width - 24.).floor().max(1.) as usize;
        let mut min = 20.min(max);
        let mut wrap = |w: usize| {
            job.wrap.max_width = w as f32;
            painter.layout_job(job.clone())
        };
        let mut text = wrap(max);
        while max - min > 1 {
            let mid = (max + min) / 2;
            let shorter = wrap(mid);
            if shorter.rows.len() > text.rows.len() {
                min = mid;
            } else {
                max = mid;
                text = shorter;
            }
        }
        Self { text, link }
    }

    pub(super) fn height(&self) -> f32 {
        self.text.size().y + 5.
    }

    pub(super) fn paint(self, ui: &Ui, strip: Rect, actions: &mut Vec<MainAction>) {
        let pos = pos2(strip.center().x, strip.top() + 3.);
        if !self.link.is_empty() {
            let mut offset = 0;
            for (i, row) in self.text.rows.iter().enumerate() {
                let span = offset..offset + row.glyphs.len();
                offset = span.end + usize::from(row.ends_with_newline);
                let from = self.link.start.max(span.start);
                let to = self.link.end.min(span.end);
                if from >= to {
                    continue;
                }
                let left = row.x_offset(egui::text::CharIndex(from - span.start));
                let right = row.x_offset(egui::text::CharIndex(to - span.start));
                let bounds = Rect::from_min_size(
                    pos + row.pos.to_vec2() + vec2(left, 0.),
                    vec2(right - left, row.size.y),
                );
                if ui
                    .interact(
                        bounds,
                        ui.scope_id().with(("tags-about", i)),
                        Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .menu_click()
                {
                    actions.push(MainAction::TagInfo);
                    ui.close();
                }
            }
        }
        ui.painter()
            .galley(pos, self.text, color("windowSubTextFg"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shift_accumulates_and_clicking_an_active_tag_only_unchecks_it() {
        let a = ReactionId::Emoji("🔥".into());
        let b = ReactionId::CustomEmoji(111);
        let mut ids = vec![a.clone()];
        toggle(&mut ids, b.clone(), true);
        assert_eq!(ids, [a.clone(), b.clone()]);
        toggle(&mut ids, a.clone(), false);
        assert_eq!(ids, [b]);
        toggle(&mut ids, a.clone(), false);
        assert_eq!(ids, [a.clone()]);
        toggle(&mut ids, a, false);
        assert!(ids.is_empty());
    }
}
