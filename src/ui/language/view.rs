use super::{App, Language, Picker, Screen, State, key_text, text};
use crate::ui::{
    appearance,
    calls::join,
    channel_settings::modal_footer_button,
    controls, scroll,
    theme::{color, semibold},
    translation::languages,
};
use eframe::egui::{self, Align2, FontId, Key, Rect, Sense, Ui, Vec2, vec2};
use std::time::Duration;

pub(super) enum Action {
    None,
    Close,
    Skip,
    Load(Language),
    Retry,
}

pub(super) struct Search {
    pub(super) query: String,
    pub(super) focus: bool,
    selected: Option<usize>,
    notice: Option<f64>,
}
impl Default for Search {
    fn default() -> Self {
        Self {
            query: String::new(),
            focus: true,
            selected: None,
            notice: None,
        }
    }
}

impl Search {
    fn matches(&self, values: [&str; 3]) -> bool {
        if self.query.trim().is_empty() {
            return true;
        }
        let full = values.join(" ").to_lowercase();
        self.query
            .to_lowercase()
            .split_whitespace()
            .all(|term| full.split_whitespace().any(|word| word.starts_with(term)))
    }
    fn field(&mut self, ui: &mut Ui, height: f32) -> bool {
        let r = space(ui, height);
        let icon = crate::ui::assets::load_adaptive_mask(
            ui.ctx(),
            "settings-filter-search",
            [
                include_bytes!(
                    "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/top_bar_search.png"
                ),
                include_bytes!(
                    "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/top_bar_search@2x.png"
                ),
                include_bytes!(
                    "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/top_bar_search@3x.png"
                ),
            ],
        );
        crate::ui::paint_icon(
            ui.painter(),
            &icon,
            Rect::from_center_size(r.left_center() + vec2(26., 0.), Vec2::splat(26.)),
            color("windowSubTextFg"),
        );
        let id = ui.scope_id().with("lang-filter");
        let esc = !self.query.is_empty() && !egui::Popup::is_any_open(ui.ctx())
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        let area = Rect::from_min_max(r.min + vec2(47., 8.), r.max - vec2(42., 8.));
        let input = ui.place(
            area,
            egui::TextEdit::singleline(&mut self.query)
                .id(id)
                .desired_width(area.width())
                .font(FontId::proportional(13.))
                .hint_text(text("Поиск").as_ref())
                .align(egui::Align2::LEFT_CENTER)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO),
        );
        let edited=appearance::input_menu::show(&input,&mut self.query,usize::MAX);
        let mut clear = esc;
        if !self.query.is_empty() {
            let button = Rect::from_center_size(r.right_center() - vec2(24., 0.), Vec2::splat(32.));
            let hit = ui
                .interact(button, id.with("clear"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.painter().text(
                button.center(),
                Align2::CENTER_CENTER,
                "×",
                FontId::proportional(22.),
                color(if hit.hovered() {
                    "windowFg"
                } else {
                    "windowSubTextFg"
                }),
            );
            clear |= hit.clicked();
        }
        if clear {
            self.query.clear();
        }
        if input.changed() || edited || clear {
            self.selected = None;
        }
        if std::mem::take(&mut self.focus) || clear {
            input.request_focus();
        }
        ui.painter().rect_filled(
            Rect::from_min_size(r.left_bottom() - vec2(0., 1.), vec2(r.width(), 1.)),
            0.,
            color("shadowFg"),
        );
        input.changed() || edited || clear
    }
    fn keys(&mut self, ui: &Ui, count: usize, page: usize) -> (bool, bool) {
        if count == 0 {
            self.selected = None;
            return (false, false);
        }
        let mut moved = false;
        for (key, step) in [
            (Key::ArrowDown, 1),
            (Key::ArrowUp, -1),
            (Key::PageDown, page as isize),
            (Key::PageUp, -(page as isize)),
        ] {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                let old = self.selected.map(|i| i as isize).unwrap_or(if step > 0 {
                    -1
                } else {
                    count as isize
                });
                self.selected = Some((old + step).clamp(0, count as isize - 1) as usize);
                moved = true;
            }
        }
        if ui.input(|i| i.pointer.delta().length_sq() > 0.) && !moved {
            self.selected = None;
        }
        let enter = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
        if enter {
            self.selected.get_or_insert(0);
            self.focus = true;
        }
        (moved, enter)
    }
}

fn space(ui: &mut Ui, height: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover())
        .0
}
fn heading(ui: &mut Ui, root: &Ui, label: &str) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    ui.set_width(320f32.min((root.max_rect().width() - 20.).max(1.)));
    let r = space(ui, 48.);
    join::heading(ui, r, &text(label));
}
#[derive(PartialEq, Clone, Copy)]
enum Mark {
    Interface,
    Skip,
    Target,
}
fn item(
    ui: &mut Ui,
    primary: &str,
    secondary: &str,
    active: bool,
    mark: Mark,
    selected: bool,
    scroll_to: bool,
) -> egui::Response {
    let skip = mark == Mark::Skip;
    let (r, hit) = ui.allocate_exact_size(
        vec2(
            ui.available_width(),
            if mark != Mark::Interface { 52. } else { 54. },
        ),
        Sense::click(),
    );
    if scroll_to {
        hit.scroll_to_me(None);
    }
    if ui.is_rect_visible(r) {
        let over = hit.hovered() || selected;
        if over {
            ui.painter().rect_filled(r, 0., color("windowBgOver"));
        }
        let left = r.left() + if mark != Mark::Interface { 22. } else { 66. };
        let right = r.right() - if skip { 72. } else { 16. };
        if skip {
            let toggle = Rect::from_center_size(r.right_center() - vec2(38., 0.), vec2(32., 18.));
            controls::paint_toggle(
                ui,
                hit.id,
                toggle,
                active,
                color("windowBgActive"),
                color(if over { "menuIconFgOver" } else { "menuIconFg" }),
            );
        } else if mark == Mark::Interface {
            let center = r.left_center() + vec2(33., 0.);
            let fg = color(if active {
                "windowBgActive"
            } else if over {
                "windowSubTextFg"
            } else {
                "menuIconFg"
            });
            ui.painter().circle_stroke(center, 9., (2., fg));
            if active {
                ui.painter().circle_filled(center, 5., fg);
            }
        }
        for (dy, label, font, fg) in [
            (-10., primary, semibold(13.), "windowFg"),
            (10., secondary, FontId::proportional(13.), "windowSubTextFg"),
        ] {
            appearance::paint_left_elided(
                ui,
                r.translate(vec2(0., dy)),
                label,
                font,
                color(fg),
                left,
                right,
            );
        }
    }
    hit.widget_info(|| {
        if mark == Mark::Target {
            return egui::WidgetInfo::labeled(egui::Role::Button, true, primary);
        }
        egui::WidgetInfo::selected(
            if skip {
                egui::Role::CheckBox
            } else {
                egui::Role::RadioButton
            },
            true,
            active,
            primary,
        )
    });
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
}
fn nothing(ui: &mut Ui, h: f32) {
    let r = space(ui, h.min(110.));
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        key_text("lng_languages_none", "Языки не найдены"),
        FontId::proportional(13.),
        color("windowSubTextFg"),
    );
}
fn available(root: &Ui, ui: &Ui, max: f32) -> f32 {
    let top = ui.next_widget_position().y - ui.min_rect().top();
    ((root.max_rect().height() - 48.).clamp(0., max) - top - 54.).max(40.)
}
pub(super) fn choose(root: &Ui, app: &mut App, state: &mut State) -> Action {
    let mut result = Action::None;
    let modal = join::dialog(root, "desktop-language").show(root.ctx(), |ui| {
        heading(ui, root, "Язык");
        if app.screen == Screen::Main {
            let p = &mut app.settings.translation;
            let button =
                appearance::toggle_row(ui, "Показать кнопку «Перевести»", &mut p.button, true);
            let chats = appearance::toggle_row(ui, "Переводить чаты целиком", &mut p.chats, true);
            if p.button || p.chats {
                let summary = match p.skip.as_slice() {
                    [one] => languages::name(one).to_owned(),
                    list => format!(
                        "{} {}",
                        list.len(),
                        crate::ui::chats::plural_ru(list.len() as i32, "язык", "языка", "языков")
                    ),
                };
                if appearance::no_icon_settings_row(ui, "Не переводить", Some(&summary), true)
                    .clicked()
                {
                    result = Action::Skip;
                }
            }
            if button || chats {
                crate::ui::translation::preferences_changed(app);
            }
            ui.add_space(6.);
            appearance::divider_text(
                ui,
                &key_text(
                    "lng_translate_settings_about",
                    "Кнопка «Перевести» появится в меню действий для сообщений, содержащих текст.",
                ),
            );
        }
        let updated = state.filter.field(ui, 46.);
        let list = state
            .list
            .iter()
            .filter(|l| {
                state
                    .filter
                    .matches([&l.choice.name, &l.english, &l.choice.code])
            })
            .collect::<Vec<_>>();
        let height = available(root, ui, 594.);
        let (moved, enter) = state
            .filter
            .keys(ui, list.len(), (height / 54.).max(1.) as usize);
        let mut view = scroll::vertical(ui, "ui-languages", false)
            .min_scrolled_height(height)
            .max_height(height)
            .auto_shrink([false, false]);
        if updated {
            view = view.vertical_scroll_offset(0.);
        }
        let area = view.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add_space(8.);
            if let Some((error, _)) = &state.error {
                let r = space(ui, 46.);
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    error,
                    FontId::proportional(13.),
                    color("windowSubTextFg"),
                );
                if appearance::no_icon_settings_row(ui, "Повторить", None, true).clicked()
                {
                    result = Action::Retry;
                }
            } else if state.pending.is_some() {
                ui.vertical_centered(|ui| ui.spinner());
            } else if list.is_empty() {
                nothing(ui, height);
            } else {
                for (i, l) in list.into_iter().enumerate() {
                    let selected = state.filter.selected == Some(i);
                    let current = l.choice.code == app.settings.language.code();
                    let hit = ui
                        .push_id(&l.choice.code, |ui| {
                            item(
                                ui,
                                &l.choice.name,
                                &l.english,
                                current,
                                Mark::Interface,
                                selected,
                                selected && moved,
                            )
                        })
                        .inner;
                    if !current && (hit.clicked() || (selected && enter)) {
                        result = Action::Load(l.clone());
                    }
                }
                ui.add_space(8.);
            }
        });
        scroll::overlay(ui, &area, scroll::Kind::History);
        let bar = space(ui, 54.);
        ui.painter().rect_filled(
            Rect::from_min_size(bar.min, vec2(bar.width(), 1.)),
            0.,
            color("shadowFg"),
        );
        if modal_footer_button(ui, bar, bar.right() - 10., "ОК", true).0 {
            result = Action::Close;
        }
    });
    if modal.should_close() {
        Action::Close
    } else {
        result
    }
}

fn ordered<'a>(selected: &[String], current: &str) -> Vec<(&'a str, &'a str, &'a str)> {
    let mut list = languages::LANGUAGES.to_vec();
    list.sort_by_key(|(code, ..)| (!selected.iter().any(|s| s == code), *code != current));
    list
}
pub(super) fn choose_translation(root: &Ui, skip: &mut Picker) -> Option<bool> {
    let mut result = None;
    let id = if skip.single {
        "translation-language"
    } else {
        "translation-skip-languages"
    };
    let modal = join::dialog(root, id).show(root.ctx(), |ui| {
        heading(
            ui,
            root,
            if skip.single {
                "Язык"
            } else {
                "Не переводить"
            },
        );
        // ChooseLanguageBox closes in one step even with a non-empty filter.
        if !egui::Popup::is_any_open(ui.ctx())
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            result = Some(false);
        }
        let updated = skip.filter.field(ui, 44.);
        let prefix=skip.filter.query.to_lowercase();
        let list = ordered(&skip.initial, &skip.current)
            .into_iter()
            .filter(|&(_, name, native)| prefix.is_empty() || name.to_lowercase().starts_with(&prefix) || native.to_lowercase().starts_with(&prefix))
            .collect::<Vec<_>>();
        let height = available(root, ui, 422.);
        let (moved, enter) = skip
            .filter
            .keys(ui, list.len(), (height / 52.).max(1.) as usize);
        let mut view = scroll::vertical(ui, "translate-skip", false)
            .min_scrolled_height(height)
            .max_height(height)
            .auto_shrink([false, false]);
        if updated {
            view = view.vertical_scroll_offset(0.);
        }
        let area = view.show(ui, |ui| {
            ui.set_width(ui.available_width());
            if list.is_empty() {
                nothing(ui, height);
            }
            for (i, (code, name, native)) in list.into_iter().enumerate() {
                let selected = skip.filter.selected == Some(i);
                let active = skip.chosen.iter().any(|s| s == code);
                let hit = ui
                    .push_id(code, |ui| {
                        let mut chars = native.chars();
                        let title = chars
                            .next()
                            .map(|c| format!("{}{}", c.to_uppercase(), chars.as_str()))
                            .unwrap_or_default();
                        item(
                            ui,
                            &title,
                            name,
                            active,
                            if skip.single {
                                Mark::Target
                            } else {
                                Mark::Skip
                            },
                            selected,
                            selected && moved,
                        )
                    })
                    .inner;
                if hit.clicked() || (selected && enter) {
                    if skip.single {
                        skip.chosen = vec![code.into()];
                        result = Some(true);
                    } else if active && skip.chosen.len() == 1 {
                        skip.filter.notice = Some(ui.input(|i| i.time) + 3.);
                    } else if active {
                        skip.chosen.retain(|s| s != code);
                    } else {
                        skip.filter.notice = None;
                        skip.chosen.push(code.into());
                    }
                }
            }
        });
        scroll::overlay(ui, &area, scroll::Kind::History);
        let bar = space(ui, 54.);
        ui.painter().rect_filled(
            Rect::from_min_size(bar.min, vec2(bar.width(), 1.)),
            0.,
            color("shadowFg"),
        );
        let (ok, cancel) = if skip.single {
            (
                false,
                modal_footer_button(ui, bar, bar.right() - 10., "Отмена", true).0,
            )
        } else {
            join::footer(ui, bar, "Сохранить", !skip.chosen.is_empty())
        };
        if ok || cancel {
            result = Some(ok);
        }
        if let Some(deadline) = skip.filter.notice {
            let remaining = deadline - ui.input(|i| i.time);
            if remaining > 0. {
                let galley = ui.painter().layout(
                    key_text(
                        "lng_translate_settings_one",
                        "Выберите хотя бы один язык, на который будут переводиться сообщения.",
                    )
                    .into_owned(),
                    FontId::proportional(13.),
                    egui::Color32::WHITE,
                    bar.width() - 68.,
                );
                let r = Rect::from_center_size(
                    area.inner_rect.center(),
                    galley.size() + vec2(28., 20.),
                );
                ui.painter()
                    .rect_filled(r, 8., egui::Color32::from_black_alpha(210));
                ui.painter()
                    .galley(r.min + vec2(14., 10.), galley, egui::Color32::WHITE);
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(remaining));
            } else {
                skip.filter.notice = None;
            }
        }
    });
    if modal.should_close() {
        Some(false)
    } else {
        result
    }
}

pub(super) fn confirm(root: &Ui, next: &str) -> Option<bool> {
    let mut result = None;
    let modal = join::dialog(root, "desktop-language-confirm").show(root.ctx(), |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.set_width(320.);
        let current = key_text(
            "lng_sure_save_language",
            "Для смены языка приложение перезапустится",
        );
        let ink = color("windowFg");
        let mut job = egui::text::LayoutJob::simple(
            format!("{current}\n\n{next}"),
            FontId::proportional(14.),
            ink,
            272.,
        );
        job.sections[0].format.line_height = Some(22.);
        let galley = ui.painter().layout_job(job);
        let r = space(ui, galley.size().y + 30.);
        ui.painter().galley(r.min + vec2(24., 20.), galley, ink);
        let bar = space(ui, 54.);
        let (yes, cancel) = join::footer(ui, bar, "ОК", true);
        if yes || cancel {
            result = Some(yes);
        }
    });
    if modal.should_close() {
        Some(false)
    } else {
        result
    }
}
