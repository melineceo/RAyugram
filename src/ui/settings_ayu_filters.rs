use super::{
    appearance::{divider_text, section_divider, source_texture, subsection_title},
    chats::{ellipsize, menu_row, popup_frame},
    history_menu::{confirmation_text, footer},
    theme::{color, semibold},
    widgets::avatar,
};
use crate::{
    app::RAyugramApp,
    ayu::filters::{Change, Rule, ayu_id},
    model::{Chat, ChatKind},
};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2, vec2};
use std::collections::BTreeMap;

mod transfer;
use transfer::{Plan, Transfer};

#[derive(Default)]
pub struct State {
    pub mode: Option<Mode>,
    dialog: Option<(i64, String)>,
    pub(super) exclude: bool,
    layer: Option<Layer>,
    pub pending: bool,
    pub error: Option<String>,
    pub sharing: std::collections::HashSet<i64>,
}

enum Layer {
    Choose(String),
    Edit(Rule),
    Clear,
    Transfer(Transfer),
    Import(Plan),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Regex,
    Shadow,
}

impl State {
    pub fn title(&self) -> Option<&str> {
        match self.mode? {
            Mode::Shadow => Some("Теневой бан"),
            Mode::Regex if self.exclude => Some("Общие фильтры"),
            Mode::Regex => Some(
                self.dialog
                    .as_ref()
                    .map_or("Общие фильтры", |(_, title)| title.as_str()),
            ),
        }
    }

    pub fn reset(&mut self) {
        self.mode = None;
        self.dialog = None;
        self.exclude = false;
        self.layer = None;
        self.error = None;
    }

    pub fn back(&mut self) -> bool {
        if self.pending || self.layer.take().is_some() {
            return true;
        }
        if self.exclude {
            self.exclude = false;
            return true;
        }
        let nested = self.mode.is_some();
        self.reset();
        nested
    }
    pub fn for_chat(&mut self, chat: i64, title: String) {
        self.reset();
        self.dialog = Some((ayu_id(chat), title));
        self.mode = Some(Mode::Regex);
    }
    pub fn can_exclude(&self) -> bool {
        self.dialog.is_some() && !self.exclude
    }
    pub fn from_selection(&mut self, chat: i64, text: String) {
        if self.pending { return; }
        self.reset();
        self.layer = Some(Layer::Edit(Rule {
            text, insensitive: true, dialog: Some(ayu_id(chat)), ..Default::default()
        }));
    }
    pub fn add(&mut self) {
        if self.pending {
            return;
        }
        self.error = None;
        self.layer = Some(if self.mode == Some(Mode::Shadow) {
            Layer::Choose(String::new())
        } else {
            Layer::Edit(Rule {
                insensitive: true,
                dialog: self.dialog.as_ref().filter(|_| !self.exclude).map(|x| x.0),
                ..Default::default()
            })
        });
    }
    fn apply(&mut self, app: &RAyugramApp, change: Change) {
        if self.pending {
            return;
        }
        self.error = None;
        if app.change_regex_filter(change) {
            self.pending = true;
        } else {
            self.error = Some("Локальная база недоступна. Повторите сохранение.".into());
        }
    }
    pub fn saved(
        &mut self,
        result: Result<Vec<Rule>, String>,
        engine: &mut crate::ayu::filters::Engine,
    ) {
        let pending = std::mem::take(&mut self.pending);
        match result {
            Ok(r) => {
                engine.replace(r);
                if pending {
                    self.layer = None;
                    self.exclude = false;
                    self.error = None;
                }
            }
            Err(e) => self.error = Some(e),
        }
    }
}
macro_rules! icon {
    ($ui:expr, $path:literal) => {
        source_texture(
            $ui,
            include_bytes!(concat!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/",
                $path,
                ".png"
            )),
        )
    };
}
fn separator(ui: &mut egui::Ui) {
    ui.add_space(4.);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.), Sense::hover());
    ui.painter().rect_filled(r, 0., color("boxDividerBg"));
    ui.add_space(4.);
}

pub(super) fn menu(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    ui.set_width(156.);
    let fg = color("windowFg");
    let state = &mut app.ayu_filter_ui;
    let action = if menu_row(ui, Some(&icon!(ui, "search")), "Выбрать чат", fg).clicked()
    {
        Some(Layer::Choose(String::new()))
    } else {
        None
    };
    separator(ui);
    let import = menu_row(ui, Some(&icon!(ui, "archive")), "Импорт", fg).clicked();
    let export = !app.ayu_filters.rules.is_empty()
        && menu_row(ui, Some(&icon!(ui, "unarchive")), "Экспорт", fg).clicked();
    separator(ui);
    let clear = menu_row(
        ui,
        Some(&icon!(ui, "clear")),
        "Очистить",
        color("attentionButtonFg"),
    )
    .clicked();
    if !state.pending && (action.is_some() || import || export || clear) {
        state.error = None;
        state.layer = action.or_else(|| {
            Some(if clear {
                Layer::Clear
            } else {
                Layer::Transfer(Transfer::new(import))
            })
        });
        ui.close();
    }
}

fn peer_row(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    id: i64,
    title: &str,
    subtitle: &str,
) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(r) {
        if response.hovered() {
            ui.painter().rect_filled(r, 0., color("windowBgOver"));
        }
        let title = app.display_text(title);
        if !app.ayu.streamer_mode {
            app.request_avatar(id);
        }
        avatar(
            ui,
            Rect::from_min_size(r.min + vec2(16., 7.), Vec2::splat(42.)),
            (!app.ayu.streamer_mode)
                .then(|| app.avatars.get(&id))
                .flatten(),
            title,
            id,
        );
        let label = ellipsize(ui, title, semibold(13.), r.width() - 92.);
        ui.painter().text(
            r.min + vec2(74., if subtitle.is_empty() { 19. } else { 9. }),
            Align2::LEFT_TOP,
            label,
            semibold(13.),
            color("windowBoldFg"),
        );
        ui.painter().text(
            r.min + vec2(74., 31.),
            Align2::LEFT_TOP,
            subtitle,
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
    }
    response
}
fn peer(app: &RAyugramApp, did: i64) -> (i64, String) {
    app.chats
        .iter()
        .chain(&app.archived_chats)
        .find(|c| ayu_id(c.id) == did)
        .map_or_else(|| (did, did.to_string()), |c| (c.id, c.title.clone()))
}
pub(super) fn dialog_rows(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let mut counts = BTreeMap::<i64, (usize, usize)>::new();
    for rule in &app.ayu_filters.rules {
        if let Some(id) = rule.dialog {
            counts.entry(id).or_default().0 += 1;
        }
        for &id in &rule.excluded {
            counts.entry(id).or_default().1 += 1;
        }
    }
    if !counts.is_empty() {
        section_divider(ui);
    }
    for (did, (count, excluded)) in counts {
        let (id, name) = peer(app, did);
        let mut parts = Vec::new();
        if count > 0 {
            let unit = match (count % 10, count % 100) {
                (_, 11..=14) => "фильтров",
                (1, _) => "фильтр",
                (2..=4, _) => "фильтра",
                _ => "фильтров",
            };
            parts.push(format!("{count} {unit}"));
        }
        if excluded > 0 {
            parts.push(format!("{excluded} исключено"));
        }
        if peer_row(ui, app, id, &name, &parts.join(", ")).clicked() {
            app.ayu_filter_ui
                .for_chat(id, app.display_text(&name).to_owned());
        }
    }
}

fn rule_row(ui: &mut egui::Ui, app: &RAyugramApp, state: &mut State, rule: &Rule, excluded: bool) {
    let response = super::appearance::settings_row_response(
        ui,
        22.,
        app.display_text(&rule.text.replace('\n', " ")),
        None,
        !state.pending,
        rule.enabled,
    );
    if state.exclude {
        if response.clicked()
            && let Some((did, _)) = state.dialog
        {
            let mut changed = rule.clone();
            changed.excluded.insert(did);
            state.apply(app, Change::Save(changed));
        }
        return;
    }
    egui::Popup::menu(&response)
        .frame(popup_frame())
        .show(|ui| {
            ui.set_width(174.);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let fg = color("windowFg");
            if !excluded {
                if menu_row(ui, Some(&icon!(ui, "edit")), "Изменить", fg).clicked() {
                    state.layer = Some(Layer::Edit(rule.clone()));
                    ui.close();
                }
                let (label, mask) = if rule.enabled {
                    ("Отключить", icon!(ui, "block"))
                } else {
                    ("Включить", icon!(ui, "unblock"))
                };
                if menu_row(ui, Some(&mask), label, fg).clicked() {
                    state.apply(
                        app,
                        Change::Save(Rule {
                            enabled: !rule.enabled,
                            ..rule.clone()
                        }),
                    );
                    ui.close();
                }
                separator(ui);
            }
            if menu_row(ui, Some(&icon!(ui, "delete")), "Удалить", fg).clicked() {
                if excluded {
                    if let Some((did, _)) = state.dialog {
                        let mut changed = rule.clone();
                        changed.excluded.remove(&did);
                        state.apply(app, Change::Save(changed));
                    }
                } else {
                    state.apply(app, Change::Delete(rule.id.clone()));
                }
                ui.close();
            }
        });
}

pub fn show(ui: &mut egui::Ui, app: &mut RAyugramApp) -> bool {
    let Some(mode) = app.ayu_filter_ui.mode else {
        return false;
    };
    let mut state = std::mem::take(&mut app.ayu_filter_ui);
    let mut empty = true;
    if mode == Mode::Shadow {
        let ids = app.ayu.shadow_ban_ids.iter().copied().collect::<Vec<_>>();
        if !ids.is_empty() {
            empty = false;
            subsection_title(ui, "Фильтры");
        }
        for did in ids {
            let (id, title) = peer(app, did);
            let row = peer_row(ui, app, id, &title, "");
            egui::Popup::menu(&row).frame(popup_frame()).show(|ui| {
                ui.set_width(156.);
                if menu_row(ui, Some(&icon!(ui, "delete")), "Удалить", color("windowFg")).clicked()
                {
                    app.update_ayu_settings(|s| {
                        s.remove_shadow_ban(did);
                    });
                    ui.close();
                }
            });
        }
    } else {
        let did = state.dialog.as_ref().map(|v| v.0);
        let choosing = state.exclude;
        for excluded in [false, true] {
            let mut rules = app
                .ayu_filters
                .rules
                .iter()
                .filter(|r| {
                    let exception = did.is_some_and(|id| r.excluded.contains(&id));
                    if choosing {
                        !excluded && r.dialog.is_none() && !exception
                    } else if excluded {
                        exception
                    } else {
                        r.dialog == did
                    }
                })
                .peekable();
            if rules.peek().is_some() {
                if !empty {
                    section_divider(ui);
                }
                empty = false;
                subsection_title(
                    ui,
                    if excluded {
                        "Исключённые фильтры"
                    } else {
                        "Фильтры"
                    },
                );
                for rule in rules {
                    rule_row(ui, app, &mut state, rule, excluded);
                }
            }
        }
    }
    if empty {
        divider_text(ui, "Здесь пока нет фильтров.");
        ui.add_space(5.);
    }
    if state.layer.is_none()
        && let Some(error) = &state.error
    {
        ui.colored_label(color("attentionButtonFg"), error);
    }
    app.ayu_filter_ui = state;
    true
}

fn choose_allowed(chat: &Chat, shadow: bool) -> bool {
    if shadow {
        chat.kind == ChatKind::Private
    } else {
        chat.bot || matches!(chat.kind, ChatKind::Group | ChatKind::Channel)
    }
}

fn chooser(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    shadow: bool,
    query: &mut String,
) -> Option<(i64, String)> {
    heading(ui, "Выбрать чат");
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
    super::paint_icon(
        ui.painter(),
        &icon!(ui, "search"),
        Rect::from_center_size(bar.left_center() + vec2(26., 0.), Vec2::splat(20.)),
        color("windowSubTextFg"),
    );
    let search = ui.put(
        bar.shrink2(vec2(48., 5.)),
        egui::TextEdit::singleline(query)
            .frame(egui::Frame::NONE)
            .hint_text("Поиск")
            .font(FontId::proportional(13.))
            .align(Align2::LEFT_CENTER),
    );
    search.request_focus();
    ui.painter().hline(
        bar.x_range(),
        bar.bottom(),
        egui::Stroke::new(1., color("shadowFg")),
    );
    let q = query.trim().trim_start_matches('@').to_lowercase();
    let list = app
        .chats
        .iter()
        .chain(&app.archived_chats)
        .filter(|c| {
            choose_allowed(c, shadow)
                && (q.is_empty()
                    || c.title.to_lowercase().contains(&q)
                    || c.username
                        .as_ref()
                        .is_some_and(|name| name.to_lowercase().contains(&q)))
        })
        .map(|c| {
            (
                c.id,
                c.title.clone(),
                if c.bot {
                    "бот"
                } else if c.broadcast {
                    "канал"
                } else if c.kind == ChatKind::Private {
                    ""
                } else {
                    "группа"
                },
            )
        })
        .collect::<Vec<_>>();
    let height = (ui.ctx().content_rect().height() - 216.).max(56.);
    let mut chosen = None;
    ui.add_space(10.);
    egui::ScrollArea::vertical()
        .id_salt(("filter-peers", &q))
        .max_height(height)
        .auto_shrink([false, true])
        .show_rows(ui, 56., list.len(), |ui, range| {
            for (id, title, kind) in &list[range] {
                if peer_row(ui, app, *id, title, kind).clicked() {
                    chosen = Some((*id, title.clone()));
                }
            }
        });
    if list.is_empty() {
        divider_text(ui, "Ничего не найдено");
    }
    if footer(ui, "Отмена", false, false, false, true).0 {
        ui.close();
    }
    chosen
}

fn heading(ui: &mut egui::Ui, title: &str) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
    ui.painter().text(
        r.left_center() + vec2(24., 0.),
        Align2::LEFT_CENTER,
        title,
        semibold(16.),
        color("boxTitleFg"),
    );
    r
}

fn editor(ui: &mut egui::Ui, rule: &mut Rule) -> bool {
    heading(
        ui,
        if rule.id.is_empty() {
            "Добавить фильтр"
        } else {
            "Редактировать фильтр"
        },
    );
    // windowFilterNameInput and markdownLinkFieldPadding. Keep long
    // expressions scrollable instead of drawing them over the checkboxes.
    let width = ui.available_width();
    let text_width = (width - 44. - 52.).max(1.);
    let font = FontId::proportional(14.);
    let lines = ui.painter().layout(rule.text.clone(), font.clone(), color("windowFg"), text_width);
    let height = (lines.size().y + 26. + 4.).clamp(55., 148.);
    let (field, _) = ui.allocate_exact_size(vec2(width, height + 10.), Sense::hover());
    let field = field.shrink2(vec2(22., 0.));
    let input = Rect::from_min_size(field.min + vec2(0., 26.), vec2(text_width, height - 30.));
    let mut edit_ui = ui.new_child(egui::UiBuilder::new().max_rect(input));
    let response = egui::ScrollArea::vertical()
        .max_height(input.height())
        .show(&mut edit_ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut rule.text)
                    .desired_width(text_width)
                    .desired_rows(1)
                    .font(font)
                    .frame(egui::Frame::NONE),
            )
        })
        .inner;
    if ui.memory(|m| m.focused().is_none()) {
        response.request_focus();
    }
    let fg = color(if response.has_focus() {
        "windowActiveTextFg"
    } else {
        "windowSubTextFg"
    });
    ui.painter().text(
        field.min + vec2(0., 6.),
        Align2::LEFT_TOP,
        "Выражение",
        FontId::proportional(13.),
        fg,
    );
    ui.painter().hline(
        field.x_range(),
        field.bottom() - 11.,
        egui::Stroke::new(if response.has_focus() { 2. } else { 1. }, fg),
    );
    for (label, value) in [
        ("Включить фильтр", &mut rule.enabled),
        ("Без учёта регистра", &mut rule.insensitive),
        ("Обратный фильтр", &mut rule.reversed),
    ] {
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::click());
        if response.clicked() {
            *value = !*value;
        }
        super::controls::check_with_id(
            ui,
            response.id,
            Rect::from_center_size(rect.left_center() + vec2(33., 0.), Vec2::splat(22.)),
            *value,
            response.hovered(),
        );
        ui.painter().text(
            rect.left_center() + vec2(56., 0.),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(14.),
            color("windowFg"),
        );
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    let (save, cancel, _) = footer(ui, "Сохранить", false, true, false, true);
    if cancel {
        ui.close();
    }
    save && !rule.text.is_empty()
}

pub(super) fn overlay(root: &egui::Ui, app: &mut RAyugramApp) {
    let Some(mut layer) = app.ayu_filter_ui.layer.take() else {
        return;
    };
    let mut state = std::mem::take(&mut app.ayu_filter_ui);
    let ctx = root.ctx();
    let id = egui::Id::unique(("filter-modal", std::mem::discriminant(&layer)));
    let area = egui::Modal::default_area(id).anchor(
        Align2::CENTER_CENTER,
        super::window::body_rect(root).center() - ctx.content_rect().center(),
    );
    let modal = egui::Modal::new(id)
        .area(area)
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(ctx, |ui| {
            let width: f32 = if matches!(layer, Layer::Choose(_)) {
                364.
            } else {
                320.
            };
            ui.set_width(width.min(ctx.content_rect().width()));
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            if state.pending {
                ui.disable();
            }
            match &mut layer {
                Layer::Choose(query) => {
                    let shadow = state.mode == Some(Mode::Shadow);
                    if let Some((chat, title)) = chooser(ui, app, shadow, query) {
                        if shadow {
                            app.update_ayu_settings(|s| {
                                s.add_shadow_ban(ayu_id(chat));
                            });
                        } else {
                            state.for_chat(chat, app.display_text(&title).to_string());
                        }
                        ui.close();
                    }
                }
                Layer::Edit(rule) => {
                    if editor(ui, rule) {
                        match crate::ayu::filters::validate(rule) {
                            Ok(()) => state.apply(app, Change::Save(rule.clone())),
                            Err(e) => state.error = Some(e),
                        }
                    }
                }
                Layer::Clear => {
                    confirmation_text(ui, "Вы уверены, что хотите очистить все фильтры?");
                    let (clear, cancel, _) = footer(ui, "Очистить", true, true, false, true);
                    if cancel {
                        ui.close();
                    }
                    if clear {
                        state.apply(
                            app,
                            Change::Replace {
                                before: app.ayu_filters.rules.clone(),
                                after: vec![],
                            },
                        );
                    }
                }
                Layer::Transfer(transfer) => transfer.show(ui, app, &mut state),
                Layer::Import(plan) => {
                    heading(ui, "Применить изменения фильтров?");
                    confirmation_text(ui, &plan.summary);
                    let (apply, cancel, _) = footer(ui, "Импорт", false, true, false, true);
                    if cancel {
                        ui.close();
                    }
                    if apply {
                        state.apply(app, plan.change.clone());
                    }
                }
            }
            if let Some(error) = &state.error {
                divider_text(ui, error);
            }
        });
    if !modal.should_close() && state.layer.is_none() {
        state.layer = Some(layer);
    } else {
        state.error = None;
    }
    app.ayu_filter_ui = state;
}
