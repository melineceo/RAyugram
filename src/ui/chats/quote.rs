//! DraftOptions uses the history renderer so wrapping, captions, inline emoji,
//! timestamps and sender information match the original message.
use super::*;
use crate::{
    telegram::{reply::Quote, settings_security::labels::tr},
    text::offsets::{Utf16Map, Utf16Range},
    ui::{calls::join, fragment},
};
use egui::{
    text::{CCursor, CCursorRange},
    text_selection::TextCursorState,
    vec2,
};

pub(super) fn sender<'a>(app: &'a RAyugramApp, source: i64, m: &'a Message) -> Option<&'a str> {
    app.chats
        .iter()
        .chain(&app.archived_chats)
        .find(|c| c.id == source)
        .and_then(|c| {
            if displayed_sender(c, m).0 == Some(app.account.id) && !app.account.name.is_empty() {
                Some(app.display_text(&app.account.name))
            } else {
                sender_title(app, c, m)
            }
        })
        .or(m.sender.as_deref())
        .or_else(|| {
            (m.sender_id == Some(app.account.id) || m.outgoing).then_some(app.account.name.as_str())
        })
}

pub(super) fn from_selection(m: &Message, s: &fragment::Selected, limit: usize) -> Option<Quote> {
    // HistoryView::Message::selectedQuote accepts only flat selections.
    // A RichPage is a block slice, even when only one table cell is selected.
    if m.filter_meta.kind==Some(36){return None;}
    let source = &m.formatted;
    let span = Utf16Range::new(s.offset, s.body.text.encode_utf16().count());
    if Utf16Map::new(&source.text).slice(span).ok()? != s.body.text {
        return None;
    }
    Quote::select(source, span, limit)
}

pub(crate) struct State {
    chat: i64,
    source: i64,
    message: i32,
    cursor: TextCursorState,
    initial: bool,
    can_move: bool,
}

pub(super) fn open(app: &mut RAyugramApp) {
    let Some((chat, m, ComposeMode::Reply)) = &app.compose_message else {
        return;
    };
    let source = app.reply_data.as_ref().map_or(*chat, |d| d.source);
    let mut cursor = TextCursorState::default();
    if let Some(q) = app.reply_data.as_ref().and_then(|d| d.quote.as_ref())
        && let Ok(bytes) = Utf16Map::new(&m.formatted.text).range_to_utf8(q.span())
    {
        let at = |b: usize| CCursor::new(m.formatted.text[..b].chars().count());
        cursor.set_char_range(Some(CCursorRange::two(at(bytes.start), at(bytes.end))));
    }
    app.quote_options = Some(State {
        chat: *chat,
        source,
        message: m.id,
        cursor,
        initial: true,
        can_move: !app.ayu.streamer_mode
            && app.allows_copy(source, m)
            && !m.is_service
            && m.call.is_none(),
    });
}

#[derive(Clone, Default)]
struct Preview {
    cursor: TextCursorState,
    initial: bool,
}
fn preview_id(ui: &egui::Ui) -> egui::Id {
    egui::Id::unique(("reply-quote-preview", ui.ctx().viewport_id()))
}

pub(in crate::ui) fn previewing(ui: &egui::Ui) -> bool {
    let id = preview_id(ui);
    ui.data(|d| d.get_temp::<Preview>(id).is_some())
}

pub(in crate::ui) fn preview_cursor(
    ui: &mut egui::Ui,
    response: &Response,
    galley: &mut std::sync::Arc<egui::Galley>,
    out: bool,
) -> bool {
    let id = preview_id(ui);
    let Some(mut p) = ui.data(|d| d.get_temp::<Preview>(id)) else {
        return false;
    };
    fragment::interact(ui, response, galley, &mut p.cursor);
    if let Some(r) = p.cursor.range(galley).filter(|r| !r.is_empty()) {
        if p.initial && !ui.is_sizing_pass() {
            let y = galley
                .pos_from_cursor(r.sorted_cursors()[0])
                .translate(response.rect.min.to_vec2());
            if !ui.clip_rect().contains_rect(y) {
                ui.scroll_to_rect(y, Some(Align::Center));
            }
        }
        fragment::paint(ui, galley, r, out);
    }
    ui.data_mut(|d| d.insert_temp(id, p));
    true
}

fn preview(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    st: &mut State,
    view: Rect,
    chat: &Chat,
    m: &Message,
    inline: &mut Vec<i64>,
) {
    let mut part = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(view)
            .layout(Layout::top_down(Align::Min)),
    );
    part.set_clip_rect(view.intersect(ui.clip_rect()));
    part.painter()
        .rect_filled(view, 0., palette_color("sideBarBg"));
    if let Some(texture) = crate::ui::saved_appearance::background(app, st.source) {
        paint_background(&mut part, texture, &Default::default());
    } else {
        paint_background(&mut part, &app.assets.background, &app.appearance);
    }
    let id = preview_id(ui);
    part.data_mut(|d| {
        d.insert_temp(
            id,
            Preview {
                cursor: st.cursor.clone(),
                initial: st.initial,
            },
        )
    });
    let before = std::mem::replace(&mut app.extras.rendering_shot, true);
    let mut actions = vec![];
    let scroll = crate::ui::scroll::vertical(&part, "reply-options-preview", false)
        .auto_shrink([false, false]);
    scroll.show(&mut part, |ui| {
        ui.set_width(view.width());
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.add_space(8.);
        message_bubble(ui, app, chat, m, false, false, None, false, &mut actions);
        ui.add_space(8.);
    });
    app.extras.rendering_shot = before;
    for action in actions {
        match action {
            MainAction::LoadMedia(c, m, doc) => app.load_media(c, m, doc),
            MainAction::VisibleInlineEmoji(doc) => inline.push(doc),
            _ => {}
        }
    }
    if let Some(p) = part.data_mut(|d| d.remove_temp::<Preview>(id)) {
        st.cursor = p.cursor;
    }
    if !ui.is_sizing_pass() {
        st.initial = false;
    }
}

#[derive(Copy, Clone, PartialEq)]
enum Action {
    Cancel,
    Save,
    Remove,
    Other,
    Show,
}
pub(super) fn show(root: &mut egui::Ui, app: &mut RAyugramApp, inline: &mut Vec<i64>) {
    if app.forwarding.selecting() {
        return;
    }
    let Some(mut st) = app.quote_options.take() else {
        return;
    };
    let Some((_, m, ComposeMode::Reply)) = app
        .compose_message
        .as_ref()
        .filter(|(c, m, _)| *c == st.chat && m.id == st.message)
    else {
        return;
    };
    let m = m.clone();
    let Some(chat) = app
        .discussion(st.source)
        .and_then(|thread| thread.chat())
        .into_iter()
        .chain(&app.chats)
        .chain(&app.archived_chats)
        .find(|c| c.id == st.source)
        .cloned()
    else {
        return;
    };
    let can_select =
        !app.ayu.streamer_mode && app.allows_copy(st.source, &m) && !m.formatted.is_empty();
    let has_quote = app.reply_data.as_ref().is_some_and(|r| r.quote.is_some());
    let mut action = None;
    let mut span = None;
    let modal = join::dialog(root, "draft-options-quote").show(root.ctx(), |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let max = crate::ui::window::body_rect(root).size() - vec2(20., 22.);
        let width = 364_f32.min(max.x);
        let bottom =
            54. + 8. + 40. * if st.can_move { 3. } else { 2. } + if can_select { 42. } else { 0. };
        let available = (max.y - 48. - bottom).max(64.);
        let estimated = if m.media.is_some() {
            available
        } else {
            let g = crate::ui::rich_text::galley_with_emoji(
                ui,
                &m.formatted,
                &crate::ui::rich_text::TextColors::incoming(),
                (width - 94.).max(50.),
                true,
                13.,
                &app.emoji_panel.media,
            );
            (g.size().y + 53. + if m.reply_to.is_some() { 45. } else { 0. }).min(available)
        };
        let (r, _) = ui.allocate_exact_size(vec2(width, 48. + estimated + bottom), Sense::hover());
        join::heading(
            ui,
            r,
            if has_quote {
                tr("lng_reply_options_quote", "Изменение цитаты")
            } else {
                tr("lng_reply_options_header", "Ответ на сообщение")
            },
        );
        let view = Rect::from_min_size(r.min + vec2(0., 48.), vec2(width, estimated));
        preview(ui, app, &mut st, view, &chat, &m, inline);
        if can_select && let Some(range) = st.cursor.char_range().filter(|r| !r.is_empty()) {
            span = Some(fragment::range(&m.formatted.text, range));
        }
        let mut y = view.bottom() + 4.;
        use crate::ui::channel_tools::resource;
        for (a, icon, name, label) in [
            (
                Action::Other,
                resource!("chat/input_replace"),
                "draft-quote-replace",
                tr("lng_reply_in_another_chat", "Ответить в другом чате"),
            ),
            (
                Action::Show,
                resource!("menu/show_in_chat"),
                "draft-quote-show",
                tr("lng_reply_show_in_chat", "Показать в чате"),
            ),
            (
                Action::Remove,
                resource!("menu/delete"),
                "draft-quote-remove",
                tr("lng_reply_remove", "Убрать ответ"),
            ),
        ] {
            if a == Action::Other && !st.can_move {
                continue;
            }
            let row = Rect::from_min_size(egui::pos2(r.left(), y), vec2(width, 40.));
            let hit = ui
                .interact(row, ui.scope_id().with(name), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if hit.hovered() {
                ui.painter()
                    .rect_filled(row, 0., palette_color("windowBgOver"));
            }
            let fg = palette_color(if a == Action::Remove {
                "attentionButtonFg"
            } else {
                "windowFg"
            });
            let texture = crate::ui::assets::load_adaptive_mask(ui.ctx(), name, icon);
            paint_icon(
                ui.painter(),
                &texture,
                Rect::from_center_size(row.left_center() + vec2(32., 0.), Vec2::splat(24.)),
                fg,
            );
            ui.painter().text(
                row.left_center() + vec2(60., 0.),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(14.),
                fg,
            );
            if hit.clicked() {
                action = Some(a);
            }
            y += 40.;
        }
        if can_select {
            let info = Rect::from_min_size(egui::pos2(r.left(), y + 4.), vec2(width, 42.));
            ui.painter()
                .rect_filled(info, 0., palette_color("windowBgOver"));
            ui.painter().text(
                info.left_center() + vec2(22., -3.),
                Align2::LEFT_CENTER,
                tr(
                    "lng_reply_about_quote",
                    "Вы можете процитировать фрагмент текста.",
                ),
                FontId::proportional(13.),
                palette_color("windowSubTextFg"),
            );
        }
        let (save, cancel) = join::footer(
            ui,
            r,
            if span.is_some() {
                tr("lng_reply_quote_selected", "Цитировать фрагмент")
            } else {
                "Сохранить"
            },
            true,
        );
        if save {
            action = Some(Action::Save);
        }
        if cancel {
            action = Some(Action::Cancel);
        }
    });
    if modal.should_close() {
        action = Some(Action::Cancel);
    }
    let quote = span.and_then(|r| Quote::select(&m.formatted, r, app.quote_limit));
    match action {
        Some(Action::Show) => app.open_search_message(st.source, st.message),
        Some(Action::Remove) => app.cancel_compose(),
        Some(Action::Save) if span.is_some_and(|r| r.length > app.quote_limit) => {
            app.global_error = Some(
                tr(
                    "lng_reply_quote_long_text",
                    "Выделенный фрагмент слишком длинный для цитаты.",
                )
                .into(),
            );
            app.quote_options = Some(st);
        }
        Some(Action::Save) => app.reply_with(st.chat, st.source, m, quote),
        Some(Action::Other) => {
            crate::ui::forwarding::reply_in_another(app, st.source, m, quote);
            app.quote_options = Some(st);
        }
        Some(Action::Cancel) => {}
        None => app.quote_options = Some(st),
    }
}
