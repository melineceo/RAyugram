use super::*;
use crate::ui::theme::semibold;
use bridge::Cut;
use egui::{Align2, FontId, Pos2, Sense, pos2, vec2};

#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub(super) enum Action {
    Settings,
    Open,
    Reload,
    Terms,
    Privacy,
    Report,
    Back,
    Close,
    Button(usize),
    Cancel,
    Accept,
    Popup(usize),
}

fn entry_list(web: &WebApp, settings: bool) -> Vec<Action> {
    let mut rows = Vec::with_capacity(6);
    if settings {
        rows.push(Action::Settings);
    }
    if web.open_bot {
        rows.push(Action::Open);
    }
    rows.extend([Action::Reload, Action::Terms, Action::Privacy]);
    if web.can_report {
        rows.push(Action::Report);
    }
    rows
}

fn icon(ui: &egui::Ui, key: &'static str, data: [&[u8]; 2], center: Pos2, tint: Color32) {
    let id = egui::Id::unique(("webview-icon", key, ui.ctx().pixels_per_point() > 1.));
    let texture = ui
        .ctx()
        .data(|data| data.get_temp::<egui::TextureHandle>(id))
        .unwrap_or_else(|| {
            let handle = assets::load_mask_for_dpr(ui.ctx(), key, data[0], data[1]);
            ui.ctx().data_mut(|d| d.insert_temp(id, handle.clone()));
            handle
        });
    let size = texture.size_vec2()
        / if ui.ctx().pixels_per_point() > 1. {
            2.
        } else {
            1.
        };
    assets::paint_icon(
        ui.painter(),
        &texture,
        Rect::from_center_size(center, size),
        tint,
    );
}
macro_rules! mask {
    ($ui:expr,$name:literal,$center:expr,$fg:expr) => {
        icon(
            $ui,
            $name,
            [
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/.upstream/AyuGramDesktop/Telegram/",
                    $name,
                    ".png"
                )),
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/.upstream/AyuGramDesktop/Telegram/",
                    $name,
                    "@2x.png"
                )),
            ],
            $center,
            $fg,
        )
    };
}

pub(super) fn parse_color(v: &Value) -> Option<Color32> {
    let s = v.as_str()?.strip_prefix('#')?;
    if s.len() != 6 || !s.as_bytes().iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(s, 16).ok()?.to_be_bytes();
    Some(Color32::from_rgb(r, g, b))
}

pub(super) fn requested_color(args: &Value) -> Option<Color32> {
    parse_color(&args["color"]).or_else(|| {
        let theme: Value = serde_json::from_str(&web_theme()).ok()?;
        parse_color(theme.get(args["color_key"].as_str()?)?)
    })
}

fn contrast(c: Color32) -> (Color32, Color32) {
    let lum = (0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32) / 255.;
    let (fg, level) = if lum > 0.5 {
        (Color32::BLACK, 0.)
    } else {
        (Color32::WHITE, 1.)
    };
    (
        fg,
        fg.gamma_multiply(((lum - level + 2.5) / 2.5).clamp(0.5, 0.64)),
    )
}

#[derive(Default)]
pub(super) struct Panel {
    pub header: Option<Color32>,
    pub body: Option<Color32>,
    pub bottom: Option<Color32>,
    pub menu: bool,
    pub settings: bool,
    pub back: bool,
    pub confirm: bool,
    pub asking: bool,
    pub popup: Option<Value>,
    pub buttons: [Value; 2],
    cursor: Option<usize>,
}
impl Panel {
    pub fn blocked(&self) -> bool {
        self.asking || self.popup.is_some()
    }
    fn buttons(&self) -> [bool; 2] {
        self.buttons.each_ref().map(|btn| {
            btn["is_visible"] == true && btn["text"].as_str().is_some_and(|s| !s.trim().is_empty())
        })
    }
    fn vertical(&self) -> bool {
        matches!(self.buttons[1]["position"].as_str(), Some("top" | "bottom"))
    }
    pub fn body_rect(&self, panel: Rect, full: bool, username: bool) -> Rect {
        let bottom = match self.buttons() {
            [false, false] => {
                if full || !username {
                    0.
                } else {
                    42.
                }
            }
            [true, true] if self.vertical() => 112.,
            _ => 64.,
        };
        let mut r = panel;
        if !full {
            r.min.y += 62.;
        }
        r.max.y = (r.max.y - bottom).max(r.min.y + 1.);
        r
    }

    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        web: &WebApp,
        panel: Rect,
        full: bool,
    ) -> (Rect, Vec<Cut>, Option<Action>) {
        let body = self.body_rect(panel, full, !web.username.is_empty());
        let mut cuts = Vec::new();
        let mut action = None;
        let bg = self.body.unwrap_or_else(|| color("windowBg"));
        let header = self.header.unwrap_or_else(|| color("windowBg"));
        let p = ui.painter().clone();
        let radius = if full { 0. } else { 8. };
        if !full {
            for i in 1..=8 {
                p.rect_filled(
                    panel.translate(vec2(0., 1.)).expand(i as f32),
                    radius + i as f32,
                    Color32::from_black_alpha((9 - i) * 2),
                );
            }
        }
        p.rect_filled(panel, radius, bg);
        let (fg, muted) = contrast(header);
        let center_y = panel.top() + 30.;
        let menu_center = pos2(panel.right() - 82., center_y);
        let close_center = pos2(panel.right() - 30., center_y);
        let back_center = pos2(panel.left() + 30., center_y);
        if !full {
            let title = Rect::from_min_max(panel.min, pos2(panel.right(), body.top()));
            p.rect_filled(
                title,
                egui::CornerRadius {
                    nw: 8,
                    ne: 8,
                    sw: 0,
                    se: 0,
                },
                header,
            );
            let left = panel.left() + if self.back { 60. } else { 22. };
            let right = menu_center.x - 22.;
            let reserve = if web.verified { 24. } else { 0. };
            let mut job = egui::text::LayoutJob::simple_singleline(
                web.title.replace(['\n', '\r'], " "),
                semibold(18.),
                fg,
            );
            job.wrap.max_width = (right - left - reserve).max(0.);
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            let galley = p.layout_job(job);
            let end = left + galley.size().x;
            p.galley(pos2(left, center_y - galley.size().y / 2.), galley, fg);
            if web.verified {
                let badge = pos2(end + 15., center_y);
                mask!(
                    ui,
                    "Resources/icons/dialogs/dialogs_verified_star",
                    badge,
                    color("windowBgActive")
                );
                mask!(
                    ui,
                    "Resources/icons/dialogs/dialogs_verified_check",
                    badge,
                    Color32::WHITE
                );
            }
        }
        let was_menu = self.menu;
        for (idx, center) in [close_center, menu_center, back_center]
            .into_iter()
            .enumerate()
        {
            if idx == 2 && !self.back {
                continue;
            }
            let circle = Rect::from_center_size(center, Vec2::splat(44.));
            let hit = if full {
                circle
            } else {
                Rect::from_center_size(center, vec2(if idx == 1 { 44. } else { 60. }, 60.))
            };
            let response = ui.interact(hit, ui.scope_id().with(("chrome", idx)), Sense::click());
            let over = response.hovered() || idx == 1 && self.menu;
            if full {
                cuts.push(Cut::Circle(circle));
                p.circle_filled(
                    center,
                    22.,
                    Color32::from_black_alpha(if over { 180 } else { 115 }),
                );
            } else if over {
                p.circle_filled(
                    center,
                    22.,
                    fg.gamma_multiply(if response.is_pointer_button_down_on() {
                        0.18
                    } else {
                        0.08
                    }),
                );
            }
            let ink = if full {
                Color32::WHITE
            } else if over {
                fg
            } else {
                muted
            };
            match idx {
                0 => mask!(ui, "lib_ui/icons/box_button_close", center, ink),
                1 => mask!(ui, "lib_ui/icons/title_menu_dots", center, ink),
                _ => mask!(ui, "lib_ui/icons/box_button_back", center, ink),
            }
            if !self.blocked()
                && response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
            {
                if idx == 1 {
                    self.menu = !self.menu;
                    self.cursor = None;
                } else {
                    action = Some(if idx == 0 {
                        Action::Close
                    } else {
                        Action::Back
                    });
                }
            }
        }

        if body.bottom() < panel.bottom() {
            let footer = Rect::from_min_max(pos2(panel.left(), body.bottom()), panel.max);
            if self.buttons() == [false, false] {
                p.text(
                    footer.center(),
                    Align2::CENTER_CENTER,
                    format!("@{}", web.username),
                    FontId::proportional(13.),
                    contrast(bg).1,
                );
            } else {
                if let Some(bottom) = self.bottom {
                    p.rect_filled(
                        footer,
                        egui::CornerRadius {
                            sw: 8,
                            se: 8,
                            nw: 0,
                            ne: 0,
                        },
                        bottom,
                    );
                }
                if let Some(idx) = self.footer(ui, footer) {
                    action = Some(Action::Button(idx));
                }
            }
        }
        if self.menu && !self.blocked() {
            let rows = entry_list(web, self.settings);
            let rect = Rect::from_min_size(
                pos2(menu_center.x + 17. - 270., panel.top() + 44.),
                vec2(270., 10. + 34. * rows.len() as f32),
            );
            if was_menu
                && ui.input(|i| {
                    i.pointer.any_pressed()
                        && i.pointer.interact_pos().is_some_and(|pos| {
                            !rect.contains(pos) && pos.distance(menu_center) > 22.
                        })
                })
            {
                self.menu = false;
            } else {
                cuts.push(Cut::Menu(rect));
                if let Some(chosen) = self.menu_rows(ui, rect, &rows) {
                    self.menu = false;
                    action = Some(chosen);
                }
            }
        }
        if self.blocked() {
            action = self.dialog(ui);
        }
        (body, cuts, action)
    }

    fn menu_rows(&mut self, ui: &egui::Ui, rect: Rect, rows: &[Action]) -> Option<Action> {
        let p = ui.painter();
        p.rect_filled(rect, 6., color("windowBg"));
        if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
            self.cursor = Some(self.cursor.map_or(0, |i| (i + 1) % rows.len()));
        }
        if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
            self.cursor = Some((self.cursor.unwrap_or(0) + rows.len() - 1) % rows.len());
        }
        if ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
            self.cursor = None;
        }
        let mut chosen = None;
        for (idx, &item) in rows.iter().enumerate() {
            let row = Rect::from_min_size(
                rect.min + vec2(0., 5. + idx as f32 * 34.),
                vec2(rect.width(), 34.),
            );
            let response = ui
                .interact(row, ui.scope_id().with(("app-menu", idx)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.hovered() || self.cursor == Some(idx) {
                p.rect_filled(row, 0., color("windowBgOver"));
            }
            let center = row.left_center() + vec2(27., 0.);
            let fg = color("windowFg");
            let text = match item {
                Action::Settings => {
                    mask!(ui, "Resources/icons/menu/settings", center, fg);
                    "Настройки"
                }
                Action::Open => {
                    mask!(ui, "Resources/icons/menu/leave", center, fg);
                    "Открыть бота"
                }
                Action::Reload => {
                    mask!(ui, "Resources/icons/menu/restore", center, fg);
                    "Обновить страницу"
                }
                Action::Terms => {
                    mask!(ui, "Resources/icons/menu/group_log", center, fg);
                    "Условия использования"
                }
                Action::Privacy => {
                    mask!(ui, "Resources/icons/menu/antispam", center, fg);
                    "Политика конфиденциальности"
                }
                Action::Report => {
                    mask!(ui, "Resources/icons/menu/report", center, fg);
                    "Пожаловаться"
                }
                _ => continue,
            };
            p.text(
                row.left_center() + vec2(54., 0.),
                Align2::LEFT_CENTER,
                text,
                FontId::proportional(13.),
                fg,
            );
            if response.clicked()
                || self.cursor == Some(idx) && ui.input(|i| i.key_pressed(egui::Key::Enter))
            {
                chosen = Some(item);
            }
        }
        chosen
    }
    fn footer(&self, ui: &mut egui::Ui, footer: Rect) -> Option<usize> {
        let visible = self.buttons();
        let mut chosen = None;
        for (idx, btn) in self.buttons.iter().enumerate() {
            if !visible[idx] {
                continue;
            }
            let mut rect = footer.shrink(12.);
            if visible == [true, true] {
                let first = matches!(self.buttons[1]["position"].as_str(), Some("left" | "top"))
                    == (idx == 1);
                if self.vertical() {
                    if first {
                        rect.max.y = rect.center().y - 4.;
                    } else {
                        rect.min.y = rect.center().y + 4.;
                    }
                } else if first {
                    rect.max.x = rect.center().x - 6.;
                } else {
                    rect.min.x = rect.center().x + 6.;
                }
            }
            let active = btn["is_active"] == true && !self.blocked() && !self.menu;
            let bg = parse_color(&btn["color"]).unwrap_or_else(|| color("windowBgActive"));
            let fg = parse_color(&btn["text_color"]).unwrap_or_else(|| color("windowFgActive"));
            let response = ui.interact(
                rect,
                ui.scope_id().with(("bot-button", idx)),
                if active {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let p = ui.painter_at(rect);
            p.rect_filled(rect, 8., bg);
            if response.is_pointer_button_down_on() {
                p.rect_filled(rect, 8., Color32::from_black_alpha(20));
            }
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                btn["text"].as_str().unwrap_or(""),
                semibold(14.),
                fg,
            );
            if btn["is_progress_visible"] == true {
                ui.put(
                    Rect::from_center_size(rect.right_center() - vec2(21., 0.), Vec2::splat(18.)),
                    egui::Spinner::new().color(fg),
                );
            }
            if active
                && response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
            {
                chosen = Some(idx);
            }
        }
        chosen
    }
    fn dialog(&self, ui: &egui::Ui) -> Option<Action> {
        let modal = egui::Modal::new(egui::Id::unique("app-popup"))
            .frame(crate::ui::chats::popup_frame())
            .show(ui.ctx(), |ui| {
                ui.set_width(300.);
                ui.add_space(12.);
                let mut click = None;
                let popup = self.popup.as_ref().unwrap_or(&Value::Null);
                let title = if self.asking {
                    "Закрыть мини-приложение?"
                } else {
                    popup["title"].as_str().unwrap_or("")
                };
                if !title.is_empty() {
                    ui.label(egui::RichText::new(title).font(semibold(16.)));
                }
                ui.add_space(8.);
                history_menu::confirmation_text(
                    ui,
                    if self.asking {
                        "Несохранённые изменения будут потеряны."
                    } else {
                        popup["message"].as_str().unwrap_or("")
                    },
                );
                ui.add_space(12.);
                if self.asking {
                    let (ok, cancel, _) =
                        history_menu::footer(ui, "Всё равно закрыть", true, true, false, true);
                    if ok {
                        click = Some(Action::Accept)
                    } else if cancel {
                        click = Some(Action::Cancel)
                    }
                } else if let Some(buttons) = popup["buttons"].as_array() {
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true),
                        |ui| {
                            for (idx, btn) in buttons.iter().enumerate().rev() {
                                let kind = btn["type"].as_str().unwrap_or("default");
                                let label = match kind {
                                    "cancel" => "Отмена",
                                    "ok" => "ОК",
                                    "close" => "Закрыть",
                                    _ => btn["text"].as_str().unwrap_or(""),
                                };
                                let tint = color(if kind == "destructive" {
                                    "attentionButtonFg"
                                } else {
                                    "windowActiveTextFg"
                                });
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new(label)
                                                .font(semibold(14.))
                                                .color(tint),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    click = Some(Action::Popup(idx));
                                }
                            }
                        },
                    );
                }
                click
            });
        modal
            .inner
            .or_else(|| modal.should_close().then_some(Action::Cancel))
    }
}

#[test]
fn isolated_panel_clicks_route_to_the_expected_action() {
    use egui::{Event, PointerButton};
    let ctx = egui::Context::default();
    crate::ui::install_theme(&ctx);
    let web = WebApp {
        title: "Demo".into(),
        username: "demo_bot".into(),
        can_report: true,
        ..Default::default()
    };
    let mut panel = Panel::default();
    let frame = |panel: &mut Panel, events: Vec<Event>| {
        let mut action = None;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(402., 712.))),
                events,
                ..Default::default()
            },
            |ui| {
                let rect = Rect::from_min_size(pos2(9., 8.), vec2(384., 694.));
                action = panel.draw(ui, &web, rect, false).2;
            },
        );
        out.textures_delta.clear();
        action
    };
    let click = |panel: &mut Panel, pos: Pos2, button: PointerButton| {
        frame(panel, vec![Event::PointerMoved(pos)]);
        let mut result = None;
        for pressed in [true, false] {
            result = frame(
                panel,
                vec![Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            )
            .or(result);
        }
        result
    };
    let left = PointerButton::Primary;
    let menu = pos2(311., 38.);
    click(&mut panel, menu, PointerButton::Secondary);
    assert!(!panel.menu);
    for (idx, action) in [
        Action::Reload,
        Action::Terms,
        Action::Privacy,
        Action::Report,
    ]
    .iter()
    .enumerate()
    {
        click(&mut panel, menu, left);
        assert!(panel.menu);
        assert_eq!(
            click(&mut panel, pos2(130., 74. + 34. * idx as f32), left),
            Some(*action)
        );
        assert!(!panel.menu);
    }
    panel.back = true;
    assert_eq!(click(&mut panel, pos2(39., 38.), left), Some(Action::Back));
    panel.buttons[0] = json!({"text":"Next","is_visible":true,"is_active":false});
    let button = pos2(201., 670.);
    assert_eq!(click(&mut panel, button, left), None);
    panel.buttons[0]["is_active"] = json!(true);
    assert_eq!(click(&mut panel, button, left), Some(Action::Button(0)));
    panel.buttons[1] = json!({"text":"Skip","position":"left","is_visible":true,"is_active":true});
    assert_eq!(
        click(&mut panel, pos2(86., 670.), left),
        Some(Action::Button(1))
    );
    assert_eq!(
        click(&mut panel, pos2(363., 38.), left),
        Some(Action::Close)
    );
}

#[test]
fn dimensions_match_separate_panel() {
    let rect = Rect::from_min_size(Pos2::ZERO, vec2(384., 694.));
    let mut panel = Panel::default();
    assert_eq!(
        panel.body_rect(rect, false, true),
        Rect::from_min_size(pos2(0., 62.), vec2(384., 590.))
    );
    assert_eq!(panel.body_rect(rect, true, true), rect);
    panel.buttons[0] = json!({"text":"Continue","is_visible":true});
    assert_eq!(panel.body_rect(rect, false, true).height(), 568.);
    panel.buttons[1] = json!({"text":"Back","is_visible":true,"position":"top"});
    assert_eq!(panel.body_rect(rect, false, true).height(), 520.);
    panel.buttons[1]["position"] = json!("left");
    assert_eq!(panel.body_rect(rect, false, true).height(), 568.);
}
#[test]
fn conditional_menu_order_and_colors() {
    use Action::*;
    let mut web = WebApp {
        can_report: true,
        ..Default::default()
    };
    assert_eq!(entry_list(&web, false), [Reload, Terms, Privacy, Report]);
    web.open_bot = true;
    web.can_report = false;
    assert_eq!(
        entry_list(&web, true),
        [Settings, Open, Reload, Terms, Privacy]
    );
    assert_eq!(
        requested_color(&json!({"color":"#0c1011"})),
        Some(Color32::from_rgb(12, 16, 17))
    );
    assert_eq!(parse_color(&json!("#123456ff")), None);
}
