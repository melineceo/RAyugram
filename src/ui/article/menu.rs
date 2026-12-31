use super::*;
use crate::ui::history_menu;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Which {
    Block,
    Head,
    Inline,
    List,
    Link,
    Media,
    Cells,
    Insert,
    Align,
    Delete,
    Text,
    Attachment,
    Send,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Attach {
    Photos,
    Audio,
    File,
}
#[derive(Clone)]
pub(super) enum Act {
    More(Which),
    Kind(D),
    Mark(Format),
    Divider,
    Link,
    Button,
    File(Attach),
    Map,
    Flag(u8),
    Axis(bool, u8),
    Cells(bool, bool, bool),
    Copy,
    Cut,
    Remove,
    Blur,
    Send(schedule::Choice),
}
struct Row {
    label: &'static str,
    key: &'static str,
    shortcut: &'static str,
    action: Act,
    chosen: bool,
    enabled: bool,
}
fn row(label: &'static str, key: &'static str, action: Act) -> Row {
    Row {
        label,
        key,
        action,
        shortcut: "",
        chosen: false,
        enabled: true,
    }
}
fn divider() -> Row {
    row("", "", Act::Divider)
}
impl Row {
    fn hot(mut self, s: &'static str) -> Self {
        self.shortcut = s;
        self
    }
    fn on(mut self, active: bool) -> Self {
        self.chosen = active;
        self
    }
    fn enable(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    fn height(&self) -> f32 {
        if matches!(self.action, Act::Divider) {
            11.
        } else {
            34.
        }
    }
}
use Which as W;
pub(super) struct Menu {
    pub kind: Which,
    origin: Pos2,
    sub: Option<Which>,
    selected: [Option<usize>; 2],
    keyboard: bool,
    open: bool,
    focus: crate::ui::window::MenuFocus,
    pub(super) closed: bool,
}

fn selectable(row: &Row) -> bool {
    row.enabled && !matches!(row.action, Act::Divider)
}

impl Menu {
    pub fn new(kind: Which, origin: Pos2) -> Self {
        Self {
            kind,
            origin,
            sub: None,
            selected: [None; 2],
            keyboard: false,
            open: true,
            focus: Default::default(),
            closed: false,
        }
    }

    // Menu::handleKeyPress cycles through enabled actions, skipping separators.
    // Child menus hide independently (PopupMenu::childHiding).
    pub(super) fn keys(&mut self, ui: &Ui, editor: &Editor, app: &App) -> Option<Act> {
        let keys = ui.input_mut(|i| {
            let mut keys = Vec::new();
            i.events.retain(|event| {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = *event
                    && modifiers.is_none()
                    && matches!(
                        key,
                        Key::Escape
                            | Key::ArrowLeft
                            | Key::ArrowRight
                            | Key::ArrowDown
                            | Key::ArrowUp
                            | Key::Enter
                            | Key::Space
                    )
                {
                    keys.push(key);
                    return false;
                }
                true
            });
            keys
        });
        for key in keys {
            self.keyboard = true;
            let level = usize::from(self.sub.is_some());
            let rows = editor.rows(app, self.sub.unwrap_or(self.kind));
            if rows.is_empty() {
                self.closed = true;
                break;
            }
            let selected = self.selected[level];
            match key {
                Key::Escape | Key::ArrowLeft => {
                    if self.sub.take().is_some() {
                        self.selected[1] = None;
                    } else if key == Key::Escape {
                        self.closed = true;
                        break;
                    }
                }
                Key::ArrowDown | Key::ArrowUp => {
                    let n = rows.len();
                    let step = if key == Key::ArrowDown { 1 } else { n - 1 };
                    let start = selected.unwrap_or(if key == Key::ArrowDown { n - 1 } else { 0 });
                    self.selected[level] = (1..=n)
                        .map(|m| (start + m * step) % n)
                        .find(|&j| selectable(&rows[j]));
                }
                _ => {
                    let Some(row) = selected.and_then(|j| rows.get(j)).filter(|r| selectable(r))
                    else {
                        continue;
                    };
                    if let Act::More(kind) = row.action {
                        self.sub = Some(kind);
                        self.selected[1] = editor.rows(app, kind).iter().position(selectable);
                    } else if key != Key::ArrowRight {
                        return Some(row.action.clone());
                    }
                }
            }
        }
        None
    }
}
impl Editor {
    fn rows(&self, app: &App, w: Which) -> Vec<Row> {
        use Act::*;
        let kind = &self.doc.block().kind;
        let table = if let D::Table(t) = kind {
            Some(t)
        } else {
            None
        };
        let style = table
            .and_then(|t| t.cells.get(self.doc.caret.field.wrapping_sub(1)))
            .copied()
            .unwrap_or_default();
        let chat = self.source.target.chat;
        match w {
            W::Block => vec![
                row("Заголовок", "heading", More(W::Head)).on(matches!(kind, D::Heading(_))),
                row("Текст", "plain_text", Kind(D::Text))
                    .hot("Ctrl+Shift+B")
                    .on(*kind == D::Text),
                row(
                    "Цитата",
                    "blockquote",
                    Kind(D::Quote {
                        pull: false,
                        collapsed: false,
                    }),
                )
                .hot("Ctrl+Shift+.")
                .on(matches!(kind, D::Quote { pull: false, .. })),
                row(
                    "Выносная цитата",
                    "pullquote",
                    Kind(D::Quote {
                        pull: true,
                        collapsed: false,
                    }),
                )
                .on(matches!(kind, D::Quote { pull: true, .. })),
                row("Код", "code", Kind(D::Code(String::new())))
                    .hot("Ctrl+Shift+M")
                    .on(matches!(kind, D::Code(_))),
                row("Мелкий шрифт", "footer", Kind(D::Footer)).on(*kind == D::Footer),
                row("Разделитель", "divider", Kind(D::Divider)),
            ],
            W::Head => [
                ("Заголовок 1", "heading1", "Ctrl+T"),
                ("Заголовок 2", "heading2", "Ctrl+Shift+H"),
                ("Заголовок 3", "heading3", ""),
                ("Заголовок 4", "heading4", ""),
                ("Заголовок 5", "heading5", ""),
                ("Заголовок 6", "heading6", ""),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (s, key, hot))| {
                let k = D::Heading(i as u8 + 1);
                row(s, key, Kind(k.clone())).hot(hot).on(k == *kind)
            })
            .collect(),
            W::Inline => [
                ("Жирный", "bold", "Ctrl+B", Format::Bold),
                ("Курсив", "italic", "Ctrl+I", Format::Italic),
                ("Подчёркнутый", "underline", "Ctrl+U", Format::Underline),
                ("Зачёркнутый", "strikeout", "Ctrl+Shift+X", Format::Strike),
                ("Скрытый", "spoiler", "Ctrl+Shift+P", Format::Spoiler),
                ("Подстрочный", "subscript", "", Format::Sub),
                ("Надстрочный", "superscript", "", Format::Super),
                ("Выделенный", "marked", "", Format::Mark),
            ]
            .into_iter()
            .map(|(s, key, hot, f)| {
                row(s, key, Mark(f.clone()))
                    .hot(hot)
                    .on(self.doc.active(&f))
            })
            .collect(),
            W::List => vec![
                row(
                    "Нумерованный список",
                    "ordered_list",
                    Kind(D::List(List::Ordered, vec![false])),
                )
                .on(matches!(kind, D::List(List::Ordered, _))),
                row(
                    "Маркированный список",
                    "bullet_list",
                    Kind(D::List(List::Bullets, vec![false])),
                )
                .on(matches!(kind, D::List(List::Bullets, _))),
                row(
                    "Контрольный список",
                    "task_list",
                    Kind(D::List(List::Check, vec![false])),
                )
                .on(matches!(kind, D::List(List::Check, _))),
                row(
                    "Сворачиваемый блок",
                    "details",
                    Kind(D::Details { open: true }),
                )
                .on(matches!(kind, D::Details { .. })),
            ],
            W::Link => vec![
                row("Текстовая ссылка", "link", Link).hot("Ctrl+K"),
                row("Кнопка", "button", Button),
            ],
            W::Media => {
                let r = send_files::restrictions(app, chat);
                let mut result = vec![];
                if !r.photos || !r.videos {
                    result.push(row("Фото или видео", "media_add", File(Attach::Photos)));
                }
                if !r.music {
                    result.push(row("Аудиофайл", "audio", File(Attach::Audio)));
                }
                if !r.documents {
                    result.push(row("Файл", "attach", File(Attach::File)));
                }
                if !r.other {
                    result.push(row("Геопозиция", "location", Map));
                }
                result
            }
            W::Cells => vec![
                row("Добавить ячейки", "table_add_cells", More(W::Insert)),
                row("Выровнять", "table_alignment", More(W::Align)),
                if table.is_some_and(|t| t.cells.len() == 1) {
                    row("Удалить таблицу", "discard", Remove)
                } else {
                    row("Удалить ячейки", "table_delete_cells", More(W::Delete))
                },
                divider(),
                row(
                    "Ячейка-заголовок",
                    if style.header {
                        "table_highlight_off"
                    } else {
                        "table_highlight"
                    },
                    Flag(0),
                )
                .on(style.header),
                divider(),
                row("Прозрачная граница", "table_borderless", Flag(1))
                    .on(table.is_some_and(|t| !t.bordered)),
                row("Чередующиеся строки", "table_striped", Flag(2))
                    .on(table.is_some_and(|t| t.striped)),
                row("Компактный вид", "table_compact", Flag(3))
                    .on(table.is_some_and(|t| t.compact)),
            ],
            W::Insert => {
                let more = table.is_some_and(|t| t.cols < app.article_limits.cols);
                vec![
                    row(
                        "Добавить строку сверху",
                        "table_add_row_above",
                        Cells(false, false, false),
                    ),
                    row(
                        "Добавить строку снизу",
                        "table_add_row_below",
                        Cells(false, true, false),
                    ),
                    divider(),
                    row(
                        "Добавить столбец слева",
                        "table_add_column_left",
                        Cells(true, false, false),
                    )
                    .enable(more),
                    row(
                        "Добавить столбец справа",
                        "table_add_column_right",
                        Cells(true, true, false),
                    )
                    .enable(more),
                ]
            }
            W::Delete => vec![
                if table.is_some_and(|t| t.cells.len() == t.cols) {
                    row("Удалить таблицу", "discard", Remove)
                } else {
                    row(
                        "Удалить строку",
                        "table_delete_row",
                        Cells(false, false, true),
                    )
                },
                if table.is_some_and(|t| t.cols == 1) {
                    row("Удалить таблицу", "discard", Remove)
                } else {
                    row(
                        "Удалить столбец",
                        "table_delete_column",
                        Cells(true, false, true),
                    )
                },
            ],
            W::Align => vec![
                row("По левому краю", "align_left", Axis(true, 0)).on(style.horizontal == 0),
                row("По центру", "align_center", Axis(true, 1)).on(style.horizontal == 1),
                row("По правому краю", "align_right", Axis(true, 2)).on(style.horizontal == 2),
                divider(),
                row("По верху", "align_top", Axis(false, 0)).on(style.vertical == 0),
                row("По центру", "align_middle", Axis(false, 1)).on(style.vertical == 1),
                row("По низу", "align_bottom", Axis(false, 2)).on(style.vertical == 2),
            ],
            W::Text => vec![
                row("Вырезать", "cut", Cut).hot("Ctrl+X"),
                row("Копировать", "copy", Copy).hot("Ctrl+C"),
                divider(),
                row("Форматирование", "bold", More(W::Inline)),
                row("Текстовая ссылка", "link", Link).hot("Ctrl+K"),
            ],
            W::Attachment => {
                let mut rows = Vec::new();
                if let D::Attachment(file) = kind
                    && file.item.spoiler_allowed(file.way())
                {
                    rows.push(row("Скрыть под спойлер", "spoiler", Blur).on(file.spoiler));
                }
                rows.push(row("Удалить", "discard", Remove));
                rows
            }
            W::Send => schedule::choices(app, &[chat])
                .into_iter()
                .filter(|(c, _)| !self.source.queue || matches!(c, schedule::Choice::When))
                .map(|(choice, label)| row(label, choice.icon(), Send(choice)))
                .collect(),
        }
    }
    pub(super) fn act(&mut self, ui: &Ui, app: &mut App, action: Act) {
        use Act::*;
        self.doc.focus = true;
        match action {
            More(_) | Divider => (),
            Kind(D::Divider) => self.doc.add(Block {
                kind: D::Divider,
                ..Block::default()
            }),
            Kind(kind) => self.doc.transform(kind),
            Mark(f) => self.doc.mark(f),
            Link => self.link(),
            Button => self.button(),
            File(kind) => self.pick_files(app, kind),
            Map => self.map = Some(geo::Picker::article()),
            Flag(_) | Axis(..) => {
                self.doc.change();
                if let D::Table(t) = &mut self.doc.page.blocks[self.doc.caret.block].kind
                    && let Some(s) = t.cells.get_mut(self.doc.caret.field.wrapping_sub(1))
                {
                    match action {
                        Flag(0) => s.header = !s.header,
                        Flag(1) => t.bordered = !t.bordered,
                        Flag(2) => t.striped = !t.striped,
                        Flag(3) => t.compact = !t.compact,
                        Axis(true, n) => s.horizontal = n,
                        Axis(false, n) => s.vertical = n,
                        _ => (),
                    }
                }
            }
            Cells(col, after, remove) => {
                self.doc
                    .cell_change(col, after, remove, app.article_limits.cols)
            }
            Remove => self.doc.remove(),
            Blur => {
                self.doc.change();
                if let D::Attachment(f) = &mut self.doc.page.blocks[self.doc.caret.block].kind {
                    f.spoiler = !f.spoiler;
                }
            }
            Copy | Cut => {
                ui.ctx().copy_text(self.doc.selected().to_owned());
                if matches!(action, Cut) {
                    self.doc.insert("", None);
                }
            }
            Send(choice) => match choice.action() {
                schedule::Entry::When => self.schedule(app),
                schedule::Entry::Send(opts) => self.submit(app, opts, false),
                schedule::Entry::None => (),
            },
        }
    }
    pub(super) fn show_menu(&mut self, ui: &Ui, app: &mut App) {
        let Some(mut menu) = self.menu.take() else {
            return;
        };
        let rows = self.rows(app, menu.kind);
        if rows.is_empty() {
            return;
        }
        let owner = ui.ctx().content_rect();
        let desktop = if cfg!(windows) && !ui.ctx().embed_viewports() {
            ui.input(|i| i.viewport().inner_rect).and_then(|r| {
                let point = r.min + menu.origin.to_vec2();
                crate::ui::notifications::overlay::displays(ui.ctx())
                    .into_iter()
                    .find(|s| s.work.contains(point))
                    .map(|s| (r.min, s.work.translate(-r.min.to_vec2())))
            })
        } else {
            None
        };
        let bounds = desktop.map_or(owner, |(_, work)| work);
        let main = place(menu.kind, &rows, menu.origin, bounds, None);
        let id = ui
            .scope_id()
            .with(("article-menu", menu.kind as u8, ui.ctx().viewport_id()));
        let detached_parent = desktop.is_some() && !owner.contains_rect(main);
        let mut focused = ui.input(|i| i.focused);
        let mut inside = false;
        let mut detached = false;
        let mut main_layer = None;
        for level in 0..2 {
            let subitems;
            let (kind, panel, items) = if level == 0 {
                (menu.kind, main, &rows)
            } else {
                let (Some(kind), Some(j)) = (menu.sub, menu.selected[0]) else {
                    break;
                };
                if j >= rows.len() {
                    break;
                }
                subitems = self.rows(app, kind);
                let y = main.top() + rows[..j].iter().map(Row::height).sum::<f32>();
                let rect = place(kind, &subitems, pos2(main.right(), y), bounds, Some(main));
                (kind, rect, &subitems)
            };
            let mut pick = None;
            let here = id.with(level);
            let had_child = menu.sub.is_some();
            if let Some((origin, _)) = desktop
                && (detached_parent || !owner.contains_rect(panel))
            {
                // Windows menus can extend past the parent editor. Only the
                // monitor's work area can make the submenu open to the left.
                detached = true;
                let pad = Vec2::splat(5.);
                let builder = egui::ViewportBuilder::default()
                    .with_title("RAyugram")
                    .with_resizable(false)
                    .with_decorations(false)
                    .with_taskbar(false)
                    .with_transparent(true)
                    .with_active(false)
                    .with_inner_size(panel.size() + 2. * pad)
                    .with_position(origin + panel.min.to_vec2() - pad)
                    .with_visible(true);
                ui.ctx().show_viewport_immediate(
                    egui::ViewportId::from_hash_of(here),
                    builder,
                    |popup, _| {
                        let active = popup.input(|i| i.focused);
                        focused |= active;
                        if popup.input(|i| i.viewport().close_requested()) {
                            menu.closed = true;
                            return;
                        }
                        if active {
                            pick = menu.keys(popup, self, app);
                            if menu.closed || pick.is_some() {
                                return;
                            }
                        }
                        let r = Rect::from_min_size(popup.max_rect().min + pad, panel.size());
                        let mut child = popup.new_child(egui::UiBuilder::new().max_rect(r));
                        pick = menu.display(&mut child, kind, items, level);
                    },
                );
                if menu.closed {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                    break;
                }
                if had_child && menu.sub.is_none() {
                    // PopupMenu::childHiding returns keyboard input to the
                    // parent, which may itself extend past the editor.
                    let parent = if detached_parent {
                        egui::ViewportId::from_hash_of(id.with(0usize))
                    } else {
                        ui.ctx().viewport_id()
                    };
                    ui.ctx().send_viewport_cmd_to(parent, egui::ViewportCommand::Focus);
                    focused = true;
                    break;
                }
            } else {
                inside |= ui.input(|i| i.pointer.interact_pos().is_some_and(|p| panel.contains(p)));
                let layer = egui::LayerId::new(egui::Order::Foreground, here);
                if let Some(parent) = main_layer {
                    ui.ctx().set_sublayer(parent, layer);
                } else {
                    main_layer = Some(layer);
                }
                egui::Area::new(here)
                    .order(layer.order)
                    .fixed_pos(panel.min)
                    .default_size(panel.size())
                    .movable(false)
                    .fade_in(false)
                    .show(ui.ctx(), |popup| {
                        pick = menu.display(popup, kind, items, level)
                    });
            }
            if let Some(act) = pick {
                if detached {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                self.act(ui, app, act);
                return;
            }
            if menu.closed {
                break;
            }
        }
        let lost_focus =
            desktop.is_some() && menu.focus.left_chain(ui, focused || menu.open);
        if menu.closed
            || lost_focus
            || (!menu.open
                && !inside
                && ui.input(|i| {
                    i.pointer.any_pressed() || i.smooth_scroll_delta != Vec2::ZERO
                }))
        {
            self.doc.focus = true;
            return;
        }
        menu.open = false;
        self.menu = Some(menu);
    }
}
fn width(kind: Which) -> f32 {
    match kind {
        W::Block => 186.,
        W::Head => 225.,
        W::Inline => 231.,
        W::List => 223.,
        W::Link => 221.,
        W::Media => 169.,
        W::Cells => 243.,
        W::Insert => 231.,
        W::Align => 212.,
        W::Delete => 175.,
        W::Text => 228.,
        W::Attachment => 196.,
        W::Send => 232.,
    }
}
fn place(kind: Which, rows: &[Row], anchor: Pos2, bounds: Rect, parent: Option<Rect>) -> Rect {
    let size = vec2(width(kind), 10. + rows.iter().map(Row::height).sum::<f32>());
    let mut origin = anchor;
    if kind == W::Send {
        origin -= size;
    }
    if origin.x + size.x > bounds.right() {
        if let Some(p) = parent {
            let x = p.left() - size.x;
            // Embedded rendering cannot open native popups. Keep the child
            // on top, overlapping only the minimum part of its parent.
            if x >= bounds.left() || p.left() - bounds.left() > bounds.right() - p.right() {
                origin.x = x;
            }
        } else if matches!(kind, W::Cells | W::Attachment | W::Text) {
            origin.x -= size.x + 10.;
        }
    }
    if parent.is_none() && origin.y + size.y > bounds.bottom() {
        origin.y -= size.y;
    }
    Rect::from_min_size(
        origin
            .max(bounds.min)
            .min((bounds.max - size).max(bounds.min)),
        size,
    )
}

impl Menu {
    fn display(&mut self, ui: &mut Ui, kind: Which, rows: &[Row], level: usize) -> Option<Act> {
        let mut chosen = None;
        let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO || i.pointer.any_pressed());
        history_menu::history_popup_frame().show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.set_width(width(kind));
            for (i, row) in rows.iter().enumerate() {
                if matches!(row.action, Act::Divider) {
                    history_menu::separator(ui);
                    continue;
                }
                let (r, _) = ui.allocate_exact_size(vec2(width(kind), 34.), Sense::hover());
                let hit = ui.interact(r, ui.scope_id().with(i), Sense::click());
                let more = if let Act::More(w) = row.action {
                    Some(w)
                } else {
                    None
                };
                let clicked = hit.clicked() || hit.secondary_clicked();
                if hit.hovered() && row.enabled && (!self.keyboard || moved || clicked) {
                    self.keyboard = false;
                    self.selected[level] = Some(i);
                    if level == 0 && self.sub != more {
                        self.sub = more;
                        self.selected[1] = None;
                    }
                    if clicked && more.is_none() {
                        chosen = Some(row.action.clone());
                    }
                }
                if self.selected[level] == Some(i) {
                    ui.painter().rect_filled(r, 0., color("windowBgOver"));
                }
                let check = matches!(kind, W::Align | W::Cells | W::Attachment);
                if check && row.chosen {
                    let tex = assets::load_adaptive_mask(
                        ui.ctx(),
                        "article-check",
                        crate::ui::channel_tools::resource!("player/player_check"),
                    );
                    assets::paint_icon(
                        ui.painter(),
                        &tex,
                        Rect::from_center_size(r.right_center() - vec2(20., 0.), Vec2::splat(24.)),
                        color("mediaPlayerActiveFg"),
                    );
                }
                let fg = if !row.enabled {
                    color("menuFgDisabled")
                } else if !check && row.chosen {
                    color("windowActiveTextFg")
                } else {
                    color("windowFg")
                };
                let at = r.left_center() + vec2(27., 0.);
                let mask = match row.key {
                    "calendar" => Some(crate::ui::channel_tools::resource!("menu/calendar")),
                    "mute" => Some(crate::ui::channel_tools::resource!("menu/mute")),
                    "unmute" => Some(crate::ui::channel_tools::resource!("menu/unmute")),
                    "send_when_online" => {
                        Some(crate::ui::channel_tools::resource!("menu/send_when_online"))
                    }
                    "copy" => Some(crate::ui::channel_tools::resource!("menu/copy")),
                    _ => None,
                };
                if kind != W::Text {
                    if let Some(mask) = mask {
                        let texture = assets::load_adaptive_mask(ui.ctx(), row.key, mask);
                        assets::paint_icon(
                            ui.painter(),
                            &texture,
                            Rect::from_center_size(at, Vec2::splat(24.)),
                            fg,
                        );
                    } else {
                        controls::icon(ui, row.key, at, fg);
                    }
                }
                ui.painter().text(
                    r.left_center() + vec2(if kind == W::Text { 17. } else { 54. }, 0.),
                    Align2::LEFT_CENTER,
                    row.label,
                    FontId::proportional(13.),
                    fg,
                );
                if more.is_some() {
                    history_menu::arrow(ui, r);
                } else if !row.shortcut.is_empty() {
                    ui.painter().text(
                        r.right_center() - vec2(17., 0.),
                        Align2::RIGHT_CENTER,
                        row.shortcut,
                        FontId::proportional(12.),
                        if row.chosen {
                            fg
                        } else {
                            color("windowSubTextFg")
                        },
                    );
                }
            }
        });
        chosen
    }
}
