use super::*;
use menu::Which;

macro_rules! svg {
    ($s:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/.upstream/AyuGramDesktop/Telegram/Resources/icons/",
            $s,
            ".svg"
        )) as &'static [u8]
    };
}
macro_rules! rich_icons{
    ($($s:literal),*)=>{fn source(key:&str)->&'static [u8]{
        match key{
            $($s=>include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),"/.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/rich/",$s,".svg")),)*
            "undo"=>svg!("menu/tabs_undo"),"redo"=>svg!("menu/tabs_redo"),
            "ai"=>svg!("chat/ai_letters"),"star1"=>svg!("chat/ai_star1"),"star2"=>svg!("chat/ai_star2"),
            _=>unreachable!("article resource {key}")
        }
    }}
}
rich_icons!(
    "align_bottom",
    "align_center",
    "align_left",
    "align_middle",
    "align_right",
    "align_top",
    "attach",
    "audio",
    "blockquote",
    "bold",
    "bullet_list",
    "button",
    "cancel",
    "code",
    "details",
    "discard",
    "divider",
    "emoji",
    "footer",
    "heading",
    "heading1",
    "heading2",
    "heading3",
    "heading4",
    "heading5",
    "heading6",
    "italic",
    "link",
    "location",
    "marked",
    "math",
    "media_add",
    "ordered_list",
    "plain_text",
    "pullquote",
    "save",
    "send",
    "spoiler",
    "strikeout",
    "subscript",
    "superscript",
    "table_add_cells",
    "table_add_column_left",
    "table_add_column_right",
    "table_add_row_above",
    "table_add_row_below",
    "table_alignment",
    "table_borderless",
    "table_compact",
    "table_delete_cells",
    "table_delete_column",
    "table_delete_row",
    "table_highlight",
    "table_highlight_off",
    "table_striped",
    "table",
    "task_checked",
    "task_list",
    "task_unchecked",
    "text_style",
    "underline"
);

pub(super) fn icon(ui: &Ui, key: &'static str, center: Pos2, tint: Color32) {
    if key == "close" || key == "prev" || key == "next" || key == "search" {
        let p = ui.painter();
        let s = Stroke::new(1.5, tint);
        if key == "close" {
            for sign in [-1., 1.] {
                let d = vec2(5., 5. * sign);
                p.line_segment([center - d, center + d], s);
            }
        } else if key == "search" {
            p.circle_stroke(center - vec2(1.5, 1.5), 5., s);
            p.line_segment([center + vec2(2., 2.), center + vec2(6., 6.)], s);
        } else {
            let dy = if key == "prev" { 3. } else { -3. };
            p.add(egui::Shape::line(
                vec![
                    center + vec2(-7., dy),
                    center - vec2(0., dy),
                    center + vec2(7., dy),
                ],
                s,
            ));
        }
        return;
    }
    let mask = assets::load_svg_mask(ui.ctx(), &format!("iv-rich-{key}"), source(key), 24);
    assets::paint_icon(
        ui.painter(),
        &mask,
        Rect::from_center_size(center, Vec2::splat(24.)),
        tint,
    );
    if key == "ai" {
        icon(ui, "star1", center, tint);
        icon(ui, "star2", center, tint);
    }
}
fn pill(ui: &Ui, r: Rect) {
    ui.painter().rect(
        r,
        20.,
        color("windowBg"),
        Stroke::new(1., color("windowFg").linear_multiply(0.105)),
        egui::StrokeKind::Inside,
    );
}
fn button(
    ui: &Ui,
    center: Pos2,
    key: &'static str,
    tip: &'static str,
    on: bool,
    active: bool,
) -> egui::Response {
    let r = Rect::from_center_size(center, Vec2::splat(36.));
    let mut hit = ui.interact(
        r,
        ui.scope_id().with(("article", key, tip)),
        if on { Sense::click() } else { Sense::hover() },
    );
    if on {
        hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    let hover = hit.hovered();
    let submit = matches!(key, "send" | "save");
    if submit {
        ui.painter().circle_filled(
            center,
            20.,
            color(if hover {
                "activeButtonBgOver"
            } else {
                "activeButtonBg"
            }),
        );
    } else if on && (hover || active) {
        ui.painter()
            .circle_filled(center, 18., color("windowBgOver"));
    }
    let tint = if submit {
        color("activeButtonFg")
    } else if !on {
        color("windowSubTextFg")
    } else if active {
        color("windowActiveTextFg")
    } else {
        color("windowBoldFg")
    };
    icon(ui, key, center, tint);
    hit.on_hover_text(tip)
}

impl Editor {
    fn toggle_emoji(&mut self, ui: &Ui) {
        self.emoji = !self.emoji;
        if !self.emoji {
            emoji_panel::release_query(ui);
        }
        let width = if self.emoji { 308. } else { -308. };
        if !ui.input(|i| i.viewport().maximized == Some(true)) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(
                ui.ctx().content_rect().size() + vec2(width, 0.),
            ));
        }
        self.doc.focus = true;
        ui.ctx().request_repaint();
    }
    pub(super) fn controls(&mut self, ui: &mut Ui, app: &mut App, content: Rect) {
        let x = content.center().x;
        let y = content.top() + 32.;
        let delta = ((content.width() - 166.) / 7.).clamp(32., 42.);
        let left = x - 9. - delta * 2.285714;
        let point = |i: usize| pos2(left + delta * i as f32, y);
        let first = pos2(point(0).x - delta - 10., y);
        let last = pos2(point(6).x + delta + 10., y);
        pill(
            ui,
            Rect::from_min_max(first - vec2(delta + 20., 20.), first + vec2(20., 20.)),
        );
        pill(
            ui,
            Rect::from_min_max(point(0) - vec2(20., 20.), point(6) + vec2(20., 20.)),
        );
        pill(ui, Rect::from_center_size(last, Vec2::splat(40.)));
        if button(
            ui,
            first - vec2(delta, 0.),
            "undo",
            "Отменить (Ctrl+Z)",
            self.doc.has_undo(),
            false,
        )
        .clicked()
        {
            self.doc.undo(false);
        }
        if button(
            ui,
            first,
            "redo",
            "Повторить (Ctrl+Y)",
            self.doc.has_redo(),
            false,
        )
        .clicked()
        {
            self.doc.undo(true);
        }
        let in_cell = matches!(self.doc.block().kind, D::Table(_)) && self.doc.caret.field > 0;
        for (i, (key, tip, menu)) in [
            ("text_style", "Форматирование", Some(Which::Block)),
            ("bold", "Стиль текста", Some(Which::Inline)),
            (
                "bullet_list",
                if matches!(self.doc.block().kind, D::List(..)) {
                    "Стиль списка"
                } else {
                    "Вставить список"
                },
                Some(Which::List),
            ),
            (
                "table",
                if in_cell {
                    "Стиль таблицы"
                } else {
                    "Таблица (Ctrl+Shift+T)"
                },
                in_cell.then_some(Which::Cells),
            ),
            ("link", "Вставить ссылку (Ctrl+K)", Some(Which::Link)),
            ("media_add", "Медиа", Some(Which::Media)),
            ("math", "Формула", None),
        ]
        .into_iter()
        .enumerate()
        {
            let active = self.menu.as_ref().is_some_and(|m| menu == Some(m.kind));
            let center = point(i);
            let on = i != 5 || send_files::allowed(app, self.source.target.chat);
            if button(ui, center, key, tip, on, active).clicked() && on {
                self.menu = None;
                if let Some(menu) = menu {
                    if !active {
                        self.menu = Some(Menu::new(menu, center + vec2(-13., 18.)));
                    }
                } else if i == 3 {
                    self.doc.add(Block::table());
                } else {
                    self.formula();
                }
            }
        }
        if button(ui, last, "emoji", "Эмодзи", true, self.emoji).clicked() {
            self.toggle_emoji(ui);
        }
        let base = content.bottom() - 34.;
        let ai = pos2(content.left() + 30., base);
        let submit = pos2(content.right() - 32., base);
        let discard = submit - vec2(49., 0.);
        for pt in [ai, discard] {
            pill(ui, Rect::from_center_size(pt, Vec2::splat(40.)));
        }
        if button(ui, ai, "ai", "Генерация текста", true, false).clicked() {
            self.generate();
        }
        let edit = self.source.edit.is_some();
        let (key, label) = if edit {
            ("cancel", "Отменить редактирование")
        } else {
            ("discard", "Удалить черновик")
        };
        if button(ui, discard, key, label, true, false).clicked() {
            if edit || self.doc.page.empty() {
                self.end = Some(End::Discard);
            } else {
                self.dialog = Some(Dialog::Discard);
            }
        }
        let (key, label) = if edit {
            ("save", "Сохранить")
        } else {
            ("send", "Отправить")
        };
        let hit = button(ui, submit, key, label, true, false);
        if !app.account.premium && !self.doc.page.empty() && self.doc.page.simple(4096).is_none() {
            let center = submit + vec2(14., 14.);
            ui.painter().circle_filled(center, 8., color("windowBg"));
            let texture = assets::load_adaptive_mask(
                ui.ctx(),
                "article-lock",
                crate::ui::channel_tools::resource!("chat/mini_lock"),
            );
            assets::paint_icon(
                ui.painter(),
                &texture,
                Rect::from_center_size(center, Vec2::splat(12.)),
                color("windowFgActive"),
            );
        }
        if hit.clicked() {
            self.submit(app, Options::default(), false);
        }
        if hit.secondary_clicked() && !edit {
            self.menu = Some(Menu::new(Which::Send, submit - vec2(0., 20.)));
        }
        if let Some(search) = &mut self.search {
            let r = Rect::from_center_size(
                pos2(x, y + 50.),
                vec2((content.width() - 24.).min(438.), 40.),
            );
            pill(ui, r);
            icon(
                ui,
                "search",
                r.left_center() + vec2(28., 0.),
                color("windowSubTextFg"),
            );
            let field = Rect::from_min_max(r.min + vec2(48., 1.), r.max - vec2(132., 13.));
            let hit = ui.put(
                field,
                egui::TextEdit::singleline(&mut search.query)
                    .desired_width(field.width())
                    .frame(egui::Frame::NONE)
                    .font(FontId::proportional(13.))
                    .hint_text("Поиск")
                    .align(Align2::LEFT_CENTER),
            );
            if std::mem::take(&mut search.focus) {
                hit.request_focus();
            }
            let can = search.count > 0;
            let prev = button(
                ui,
                r.right_center() - vec2(104., 0.),
                "prev",
                "Предыдущее",
                can,
                false,
            )
            .clicked();
            let next = button(
                ui,
                r.right_center() - vec2(62., 0.),
                "next",
                "Следующее",
                can,
                false,
            )
            .clicked();
            let enter = (hit.has_focus() || hit.lost_focus())
                .then(|| {
                    ui.input(|i| {
                        i.events.iter().find_map(|e| match e {
                            egui::Event::Key {
                                key: Key::Enter,
                                pressed: true,
                                modifiers,
                                ..
                            } => Some(modifiers.shift),
                            _ => None,
                        })
                    })
                })
                .flatten();
            if prev || next || hit.changed() || enter.is_some() {
                search.count =
                    self.doc
                        .find(&search.query, prev || enter == Some(true), hit.changed());
                self.doc.focus = search.count > 0;
                hit.request_focus();
            }
            if button(
                ui,
                r.right_center() - vec2(20., 0.),
                "close",
                "Закрыть поиск",
                true,
                false,
            )
            .clicked()
            {
                self.search = None;
                self.doc.focus = true;
            }
        }
    }
    pub(super) fn emoji_column(&mut self, ui: &mut Ui, app: &mut App, r: Rect) {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
        child.set_clip_rect(r);
        child.painter().rect_filled(r, 0., color("windowBg"));
        child
            .painter()
            .vline(r.left(), r.y_range(), Stroke::new(1., color("shadowFg")));
        let picked = emoji_panel::pick_article_emoji(&mut child, app, self.random, r);
        let close = r.right_top() + vec2(-28., 27.);
        pill(&child, Rect::from_center_size(close, Vec2::splat(32.)));
        if button(&child, close, "close", "Закрыть эмодзи", true, false).clicked() {
            self.toggle_emoji(ui);
            return;
        }
        match picked {
            Some(emoji_panel::EmojiChoice::Plain(idx)) => {
                if let Some(text) = emoji_panel::emoji::text(idx) {
                    self.doc.insert(text, None);
                }
            }
            Some(emoji_panel::EmojiChoice::Custom(item)) => {
                if app.account.premium
                    || self.source.target.chat == app.account.id
                    || item.free_custom_emoji()
                {
                    self.doc
                        .insert(&item.emoji, Some(Format::Emoji(item.doc.id())));
                } else {
                    self.inform("Эти эмодзи доступны с Telegram Premium.");
                }
            }
            None => (),
        }
    }
    pub(super) fn keys(&mut self, ui: &Ui, app: &mut App) {
        if let Some(mut menu) = self.menu.take() {
            if let Some(action) = menu.keys(ui, self, app) {
                self.act(ui, app, action);
            } else if menu.closed {
                self.doc.focus = true;
            } else {
                self.menu = Some(menu);
            }
            return;
        }
        // The modifier state at the end of a frame can already be empty,
        // particularly when the editor is a secondary, low-FPS viewport.
        let Some((key, m)) = ui.input(|i| {
            i.events.iter().find_map(|e| match *e {
                egui::Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    ..
                } if !crate::ui::shortcuts::is_modifier(key) => Some((key, modifiers)),
                _ => None,
            })
        }) else {
            return;
        };
        let take = |wanted| key == wanted && ui.input_mut(|i| i.consume_key(m, key));
        if take(Key::Escape) {
            if self.search.take().is_none() {
                self.close(ui.ctx());
            }
            self.doc.focus = true;
            return;
        }
        if m.alt || self.emoji && emoji_panel::query_focused(ui) {
            return;
        }
        let ctrl = m.command || m.ctrl;
        if ctrl && !m.shift && take(Key::F) {
            self.search.get_or_insert_with(Search::default).focus = true;
            return;
        }
        if self.search.is_some() {
            return;
        }
        if ctrl {
            if take(Key::Z) {
                self.doc.undo(m.shift);
            } else if take(Key::Y) {
                self.doc.undo(true);
            } else if take(Key::B) {
                if m.shift {
                    self.doc.transform(D::Text);
                } else {
                    self.doc.mark(Format::Bold);
                }
            } else if take(Key::I) {
                self.doc.mark(Format::Italic);
            } else if take(Key::U) {
                self.doc.mark(Format::Underline);
            } else if m.shift && take(Key::X) {
                self.doc.mark(Format::Strike);
            } else if m.shift && take(Key::P) {
                self.doc.mark(Format::Spoiler);
            } else if take(Key::T) {
                if m.shift {
                    self.doc.add(Block::table());
                } else {
                    self.doc.transform(D::Heading(1));
                }
            } else if m.shift && take(Key::H) {
                self.doc.transform(D::Heading(2));
            } else if m.shift && take(Key::Period) {
                self.doc.transform(D::Quote {
                    pull: false,
                    collapsed: false,
                });
            } else if m.shift && take(Key::M) {
                self.doc.transform(D::Code(String::new()));
            } else if take(Key::K) {
                self.link();
            }
            // Only the explicit submit button sends the article. Ctrl+Enter
            // inside the multiline field must never submit a user's draft.
        } else if take(Key::Tab) {
            self.doc.next(m.shift);
        } else if take(Key::Enter) {
            if m.shift {
                self.doc.insert("\n", None);
            } else {
                self.doc.split();
            }
        } else if self.doc.caret.range == (0..0) && take(Key::Backspace) {
            self.doc.backspace();
        } else if self.doc.caret.range.is_empty()
            && self.doc.caret.range.start == self.doc.field().len()
            && self.doc.caret.block + 1 < self.doc.page.blocks.len()
            && take(Key::Delete)
        {
            self.doc.move_to(self.doc.caret.block + 1, 0, 0);
            self.doc.backspace();
        }
    }
}
