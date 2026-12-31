//! Boxes::EditFilterBox, with a private draft until Save or Export.
use super::*;
use picker::Selection;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Chooser {
    Icon,
    Emoji,
}

pub(super) fn shared(d: &FolderEdit) -> bool {
    d.original
        .as_ref()
        .is_some_and(|f| matches!(f.kind, FilterKind::Chatlist { .. }))
}

pub(super) fn auto_title(d: &mut FolderEdit, ed: &Editor) {
    if !ed.custom_title {
        d.title = sidebar::draft_icon(d).1.to_owned();
    }
}

pub(super) fn height(d: &FolderEdit, ed: &Editor, tags: bool) -> f32 {
    let n = |m| picker::chosen(d, m).len() as f32;
    let group = |m| 147. + n(m) * 44.;
    102. + 79.
        + group(Membership::Include)
        + if shared(d) {
            0.
        } else {
            group(Membership::Exclude)
        }
        + if tags { 163. } else { 0. }
        + if ed.links.is_empty() {
            147.
        } else {
            87. + ed.links.len() as f32 * 56.
        }
}

pub(super) fn valid(d: &FolderEdit, ed: &mut Editor) -> bool {
    let title = d.title.trim();
    ed.name_error = title.is_empty() || title.graphemes(true).count() > 12;
    if ed.name_error {
        ed.refocus = true;
        ed.to_top = true;
        return false;
    }
    let r = &d.rules;
    if d.ids(Membership::Include).is_empty() {
        if !(r.contacts || r.non_contacts || r.bots || r.groups || r.broadcasts) {
            ed.error = Some("Добавьте чаты или выберите хотя бы один тип чатов.".into());
            return false;
        }
        if r.contacts
            && r.non_contacts
            && r.bots
            && r.groups
            && r.broadcasts
            && r.exclude_archived
            && !r.exclude_read
            && !r.exclude_muted
            && d.ids(Membership::Exclude).is_empty()
        {
            ed.error = Some("Эти правила совпадают с папкой «Все чаты».".into());
            return false;
        }
    }
    true
}

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    ed: &mut Editor,
    d: &mut FolderEdit,
) -> bool {
    let mut save = false;
    let mut scroll = egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    if std::mem::take(&mut ed.to_top) {
        scroll = scroll.vertical_scroll_offset(0.)
    }
    let response = scroll.show(ui, |ui| {
        save = name(ui, app, ed, d);
        divide(ui);
        for mode in [Membership::Include, Membership::Exclude] {
            let add = mode == Membership::Include;
            if !add && shared(d) {
                break;
            }
            section(
                ui,
                if add {
                    "Выбранные чаты"
                } else {
                    "Исключённые чаты"
                },
            );
            if activate(
                ui,
                if add {
                    "Добавить чаты"
                } else {
                    "Добавить исключения"
                },
                if add { 1 } else { -1 },
            ) {
                ed.picker = Some(Selection::new(d, mode));
                ed.error = None;
            }
            for item in picker::chosen(d, mode) {
                if item.preview(ui, app, &item.name(app)) {
                    item.set(d, Membership::Automatic);
                    auto_title(d, ed);
                }
            }
            ui.add_space(6.);
            about(
                ui,
                if add {
                    "Выберите чаты или типы чатов, которые нужно показывать в этой папке."
                } else {
                    "Выберите чаты или типы чатов, которые не нужно показывать в этой папке."
                },
            );
        }
        if app.filter_tags_enabled {
            tag_colors(ui, app, d);
        }
        links::section(ui, app, ed, d);
    });
    scroll::overlay(ui, &response, scroll::Kind::Dialogs);
    save
}

fn insert_title_emoji(
    ctx: &egui::Context,
    field: egui::Id,
    ed: &mut Editor,
    d: &mut FolderEdit,
    fallback: &str,
    custom: Option<i64>,
) {
    use crate::text::offsets::{Utf16Range, utf16_len};
    if fallback.is_empty() {
        return;
    }
    let mut state = egui::TextEdit::load_state(ctx, field).unwrap_or_default();
    let selection = ed.title_selection.or_else(|| state.cursor.char_range());
    let byte = |i| {
        d.title
            .char_indices()
            .nth(i)
            .map_or(d.title.len(), |(i, _)| i)
    };
    let (from, to) = selection
        .map(|range| {
            let [a, b] = range.sorted_cursors();
            (byte(a.index.0), byte(b.index.0))
        })
        .unwrap_or((d.title.len(), d.title.len()));
    let start = utf16_len(&d.title[..from]);
    let removed = Utf16Range::new(start, utf16_len(&d.title[from..to]));
    let added = utf16_len(fallback);
    d.title_data.update(&d.title);
    d.title.replace_range(from..to, fallback);
    d.title_data.replace(&d.title, removed, added);
    if let Some(document) = custom {
        d.title_data.push(Utf16Range::new(start, added), document);
    }
    let cursor = d.title[..from + fallback.len()].chars().count();
    ed.title_selection = Some(egui::text::CCursorRange::one(egui::text::CCursor::new(
        cursor,
    )));
    state.cursor.set_char_range(ed.title_selection);
    state.store(ctx, field);
    ed.custom_title = true;
    ed.name_error = false;
    ed.error = None;
    ctx.memory_mut(|m| m.request_focus(field));
    ctx.request_repaint();
}

fn title_input(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    ed: &mut Editor,
    d: &mut FolderEdit,
    rect: Rect,
) -> egui::Response {
    use crate::ui::rich_text;
    let id = ui.scope_id().with("title");
    let mut field = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(
        egui::Layout::top_down(egui::Align::Min),
    ));
    // TextEdit uses the theme’s minimum control height. Anchor its galley
    // at the top of the input so that clipping never cuts off the baseline.
    field.shrink_clip_rect(rect);
    let fg = color("windowFg");
    let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, _: f32| {
        if let Some(rich) = d.title_data.preview(text.as_str()) {
            rich_text::galley_with_emoji(
                ui,
                &rich,
                &rich_text::TextColors::from_text(fg),
                f32::INFINITY,
                true,
                14.,
                &app.emoji_panel.media,
            )
        } else {
            ui.painter()
                .layout_no_wrap(text.as_str().to_owned(), FontId::proportional(14.), fg)
        }
    };
    let out = egui::TextEdit::singleline(&mut d.title)
        .id(id)
        .align(Align2::LEFT_TOP)
        .font(FontId::proportional(14.))
        .margin(0.)
        .frame(egui::Frame::NONE)
        .desired_width(f32::INFINITY)
        .text_color(fg)
        .layouter(&mut layouter)
        .show(&mut field);
    if out.response.has_focus() {
        ed.title_selection = out.cursor_range;
    }
    d.title_data.update(&d.title);
    if let Some(rich) = d.title_data.preview(&d.title) {
        let play = !d.title_noanimate && crate::ui::power::effective(ui.ctx()).emoji_panel;
        for (document, slot) in rich_text::inline_emoji_rects(&rich, &out.galley, true) {
            let dest = slot.translate(out.galley_pos.to_vec2());
            if field.is_rect_visible(dest) {
                app.emoji_panel
                    .media
                    .paint_inline_preview(&field, document, dest, play, fg);
            }
        }
    }
    out.response.response
}

fn name(ui: &mut egui::Ui, app: &mut RAyugramApp, ed: &mut Editor, d: &mut FolderEdit) -> bool {
    let r = row(ui, 71., Sense::hover()).0;
    let pic = Rect::from_center_size(r.min + vec2(44., 31.), Vec2::splat(44.));
    let icon = ui
        .interact(pic, ui.scope_id().with("folder-icon"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let active = color("windowActiveTextFg");
    let blue = color("windowBgActive");
    let fg = color("windowFgActive");
    let (emoji, _) = sidebar::draft_icon(d);
    ui.painter().circle_filled(pic.center(), 22., blue);
    if let Some(texture) = sidebar::draft_texture(ui.ctx(), emoji) {
        paint_icon(
            ui.painter(),
            &texture,
            Rect::from_center_size(pic.center(), Vec2::splat(80. / 3.)),
            fg,
        );
    }
    let pen = pic.max - vec2(6., 6.);
    ui.painter().circle_filled(pen, 10., color("boxBg"));
    ui.painter().circle_filled(pen, 8., blue);
    let pencil = crate::ui::assets::load_svg_mask(
        ui.ctx(),
        "filter-pencil",
        include_bytes!(
            "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/paid_edit.svg"
        ),
        14,
    );
    paint_icon(
        ui.painter(),
        &pencil,
        Rect::from_center_size(pen, Vec2::splat(14.)),
        fg,
    );

    let line = Rect::from_min_max(r.min + vec2(86., 21.), r.right_top() + vec2(-22., 53.));
    let input = title_input(
        ui,
        app,
        ed,
        d,
        Rect::from_min_max(line.min + vec2(0., 4.), line.max - vec2(30., 1.)),
    );
    if std::mem::take(&mut ed.refocus) {
        input.request_focus()
    }
    if input.changed() {
        ed.name_error = false;
        ed.custom_title = true;
        ed.error = None;
    }
    let over = d.title.graphemes(true).count() as i32 - 12;
    let ink = if ed.name_error || over > 0 {
        color("attentionButtonFg")
    } else if input.has_focus() {
        active
    } else {
        color("windowSubTextFg")
    };
    ui.painter().text(
        r.min + vec2(86., 15.),
        Align2::LEFT_CENTER,
        "Название папки",
        FontId::proportional(13.),
        ink,
    );
    ui.painter().line_segment(
        [line.left_bottom(), line.right_bottom()],
        Stroke::new(if input.has_focus() { 2. } else { 1. }, ink),
    );
    if over > 0 {
        ui.painter().text(
            line.right_center() - vec2(40., 0.),
            Align2::CENTER_CENTER,
            (-over).to_string(),
            FontId::proportional(12.),
            ink,
        );
    }
    let smile_rect = Rect::from_center_size(line.right_center() - vec2(15., 0.), Vec2::splat(30.));
    let smile = ui
        .interact(smile_rect, ui.scope_id().with("emoji"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let smile_color = if smile.hovered() {
        active
    } else {
        color("windowSubTextFg")
    };
    paint_icon(
        ui.painter(),
        &app.assets.smile,
        Rect::from_center_size(smile_rect.center(), Vec2::splat(40.)),
        smile_color,
    );
    ui.painter()
        .circle_stroke(smile_rect.center(), 10., Stroke::new(1.5, smile_color));
    let has_emoji = d.title_data.spans().iter().any(|e| {
        matches!(
            e.kind,
            crate::text::entities::EntityKind::CustomEmoji { .. }
        )
    });
    if has_emoji {
        let label = if d.title_noanimate {
            "Включить анимацию"
        } else {
            "Отключить анимацию"
        };
        let text = ui.painter().text(
            r.right_top() + vec2(-22., 15.),
            Align2::RIGHT_CENTER,
            label,
            FontId::proportional(13.),
            active,
        );
        if ui
            .interact(text, ui.scope_id().with("animate"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
        {
            d.title_noanimate = !d.title_noanimate;
        }
    }
    for (hit, kind) in [(&icon, Chooser::Icon), (&smile, Chooser::Emoji)] {
        if hit.clicked()
            || hit.secondary_clicked()
            || (ed.icons.is_none() && hit.hovered() && ui.input(|i| i.pointer.is_moving()))
        {
            ed.icons = Some(kind);
        }
    }
    if let Some(kind) = ed.icons {
        let (hit, width) = if kind == Chooser::Icon {
            (&icon, 284.)
        } else {
            (&smile, 345.)
        };
        let mut open = true;
        let popup = egui::Popup::from_response(hit)
            .anchor(if kind == Chooser::Emoji {
                hit.rect.translate(vec2(50., 0.))
            } else {
                hit.rect.translate(vec2(2., -6.))
            })
            .align(if kind == Chooser::Icon {
                egui::RectAlign::BOTTOM_START
            } else {
                egui::RectAlign::BOTTOM_END
            })
            .gap(if kind == Chooser::Icon { 9. } else { 10. })
            .width(width)
            .open_bool(&mut open)
            .frame(
                egui::Frame::new()
                    .fill(color("windowBg"))
                    .corner_radius(6)
                    .shadow(ui.visuals().popup_shadow),
            )
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(width);
                if kind == Chooser::Icon {
                    if let Some(choice) = icon_grid(ui) {
                        d.emoticon = Some(choice.into());
                        return true;
                    }
                } else {
                    use crate::ui::emoji_panel::{self, EmojiChoice};
                    let height = (ui.ctx().content_rect().height() - 180.).clamp(182., 321.);
                    match emoji_panel::pick_field_emoji(ui, app, input.id, height) {
                        Some(EmojiChoice::Plain(index)) => {
                            if let Some(value) = emoji_panel::emoji::text(index) {
                                insert_title_emoji(ui.ctx(), input.id, ed, d, value, None);
                            }
                        }
                        Some(EmojiChoice::Custom(item)) => {
                            if !app.account.premium {
                                ed.premium_preview = true;
                                app.open_settings(crate::ui::SettingsPage::Premium);
                                app.store_settings.animated_emoji_preview();
                                return true;
                            }
                            insert_title_emoji(
                                ui.ctx(),
                                input.id,
                                ed,
                                d,
                                &item.emoji,
                                Some(item.doc.id()),
                            );
                            emoji_panel::recent::custom(ui.ctx(), app, item);
                        }
                        None => {}
                    }
                }
                false
            });
        let away = popup.as_ref().is_some_and(|p| {
            ui.input(|i| {
                i.pointer.hover_pos().is_some_and(|pt| {
                    !hit.rect.expand(12.).contains(pt) && !p.response.rect.expand(12.).contains(pt)
                })
            })
        });
        if !open || away || popup.is_some_and(|p| p.inner) {
            ed.icons = None;
            input.request_focus();
        }
    }
    input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

fn icon_grid(ui: &mut egui::Ui) -> Option<&'static str> {
    let r = row(ui, 254., Sense::hover()).0;
    ui.painter().text(
        r.min + vec2(18., 22.),
        Align2::LEFT_CENTER,
        "Выберите значок",
        semibold(13.),
        color("emojiPanHeaderFg"),
    );
    for i in 0..30 {
        let Some((emoji, image)) = sidebar::choice_icon(ui.ctx(), i) else {
            continue;
        };
        let center = r.min + vec2(32. + (i % 6) as f32 * 44., 57. + (i / 6) as f32 * 42.);
        let rect = Rect::from_center_size(center, vec2(44., 42.));
        let button = ui
            .interact(rect, ui.scope_id().with(i), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let over = button.hovered() || button.is_pointer_button_down_on();
        if over {
            ui.painter().rect_filled(rect, 6., color("dialogsBgOver"));
        }
        paint_icon(
            ui.painter(),
            &image,
            Rect::from_center_size(center, Vec2::splat(36.)),
            color(if over {
                "dialogsUnreadBgMutedOver"
            } else {
                "dialogsUnreadBgMuted"
            }),
        );
        if button.clicked() {
            return Some(emoji);
        }
    }
    None
}

fn tag_colors(ui: &mut egui::Ui, _app: &RAyugramApp, d: &mut FolderEdit) {
    let head = section(ui, "Цвет тега");
    let palette = crate::ui::theme::folder_tag_color;
    if let Some(c) = d.color {
        let rect = ui
            .painter()
            .layout_no_wrap(d.title.clone(), semibold(11.), palette(c));
        let size = rect.size().x.min(head.width() - 154.);
        let p = Rect::from_min_size(
            head.right_center() - vec2(32. + size, 9.),
            vec2(size + 10., 18.),
        );
        ui.painter()
            .rect_filled(p, 5., palette(c).gamma_multiply(0.2));
        paint_left_elided(
            ui,
            p,
            &d.title,
            semibold(11.),
            palette(c),
            p.left() + 5.,
            p.right() - 5.,
        );
    }
    let bar = row(ui, 62., Sense::hover()).0.shrink2(vec2(22., 0.));
    for i in 0..8 {
        let value = (i < 7).then_some(i);
        let at = bar.left_center() + vec2((i as f32 + 0.5) * bar.width() / 8., -5.);
        let size = (bar.width() / 8.).min(36.);
        let button = ui
            .interact(
                Rect::from_center_size(at, Vec2::splat(size)),
                ui.scope_id().with(("tag", i)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        let c = if value.is_some() {
            palette(i)
        } else {
            color("windowSubTextFg")
        };
        let selected = d.color == value;
        let radius = size * 0.45;
        ui.painter()
            .circle_filled(at, radius - if selected { 4. } else { 0. }, c);
        if selected {
            ui.painter().circle_stroke(at, radius, Stroke::new(2., c));
        }
        if i == 7 {
            ui.painter().line_segment(
                [at - vec2(6., -6.), at + vec2(6., -6.)],
                Stroke::new(2., color("windowFgActive")),
            );
        }
        if button.clicked() {
            d.color = value
        }
    }
    about(
        ui,
        "Выберите цвет тега, который будет отображаться рядом с названием чата.",
    );
}
