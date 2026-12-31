use super::*;
use grammers_tl_types::enums as e;
use crate::telegram::{
    peer_info::bot::program::{Draft, FOREVER},
    settings_security::labels::counted,
};
use crate::ui::{
    appearance,
    channel_settings::group::{permissions::header, visibility::space},
    controls,
    theme::semibold,
};

pub(super) const TERMS: &str = "https://telegram.org/tos/mini-apps";

pub(super) enum Event {
    Stay,
    Back,
    Dismiss,
}

pub(super) fn layer(
    root: &mut egui::Ui,
    body: Rect,
    chat: i64,
    s: &mut State,
    next: &mut Option<Work>,
) -> Event {
    let id = egui::Id::unique(("bot-starref", chat));
    let (width, margin) = crate::ui::ayu_settings::layer_size(body, 392.);
    let top = if margin > 0. { margin + 1. } else { 0. };
    let available = (body.height() - 2. * top).max(192.);
    let covered = s.dialog != Some(Dialog::Setup);
    let mut actions = Vec::new();
    let layer = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .constrain_to(body)
                .default_size(vec2(width, available))
                .anchor(Align2::CENTER_TOP, vec2(0., top)),
        )
        .backdrop_color(color("layerBg"))
        .frame(egui::Frame::new().fill(color("windowBg")).corner_radius(6.))
        .show(root.ctx(), |ui| {
            ui.set_width(width);
            ui.set_max_height(available);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            if covered {
                ui.disable();
                ui.set_opacity(1.);
            }
            let bar = Rect::from_min_size(ui.cursor().min, vec2(width, 56.));
            let footer_height =
                102. + approval_extra(ui, width, s.program.as_ref().is_some_and(|d| d.active()));
            let inner = egui::ScrollArea::vertical()
                .id_salt(("program", chat))
                .max_height((available - footer_height).max(74.))
                .min_scrolled_height(64.)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(width);
                    settings_store::program_cover(ui, true, covered);
                    let Some(draft) = s.program.as_mut() else {
                        return;
                    };
                    slider(
                        ui,
                        true,
                        &draft.commissions,
                        draft.min_commission,
                        &mut draft.commission,
                    );
                    slider(
                        ui,
                        false,
                        &draft.durations,
                        draft.min_duration,
                        &mut draft.duration,
                    );
                    ui.add_space(6.);
                    if settings_store::existing_programs_button(ui) {
                        s.dialog = Some(Dialog::Existing);
                        s.programs.clear();
                        s.owner = None;
                        s.offset = Some(String::new());
                        *next = Some(Work::Existing(String::new()));
                    }
                    ui.add_space(6.);
                    appearance::divider_bar(ui);
                    if draft.active() {
                        ui.add_space(6.);
                        if attention(ui, tr("lng_star_ref_end", "Завершить программу"))
                        {
                            s.stopping = true;
                            s.dialog = Some(Dialog::ConfirmProgram);
                        }
                        ui.add_space(6.);
                        appearance::divider_bar(ui);
                    }
                });
            if inner.state.clamped_offset().y > 95. {
                ui.painter().rect_filled(
                    bar,
                    egui::CornerRadius {
                        nw: 6,
                        ne: 6,
                        ..Default::default()
                    },
                    color("windowBgOver"),
                );
                ui.painter().text(
                    bar.left_center() + vec2(60., 0.),
                    Align2::LEFT_CENTER,
                    tr("lng_star_ref_title", "Партнёрская программа"),
                    semibold(16.),
                    color("windowBoldFg"),
                );
                ui.painter().hline(
                    bar.x_range(),
                    bar.bottom(),
                    Stroke::new(1., color("shadowFg")),
                );
            }
            super::super::back_button(ui, bar, false, &mut actions);
            super::super::close_button(ui, bar, false, &mut actions);
            if let Some(d) = s.program.as_ref()
                && bottom(ui, d)
            {
                s.stopping = false;
                s.dialog = Some(Dialog::ConfirmProgram);
            }
        });
    if covered {
        return Event::Stay;
    }
    if layer.backdrop_response.clicked()
        || matches!(actions.first(), Some(super::super::Action::Close))
    {
        return Event::Dismiss;
    }
    if !actions.is_empty() || layer.should_close() {
        return Event::Back;
    }
    Event::Stay
}

fn commission_title() -> &'static str {
    tr("lng_star_ref_commission_title", "Комиссия")
}
fn duration_title() -> &'static str {
    tr("lng_star_ref_duration_title", "Срок действия")
}

fn slider(ui: &mut egui::Ui, commission: bool, values: &[i32], minimum: u16, index: &mut u16) {
    ui.add_space(6.);
    header(
        ui,
        if commission {
            commission_title()
        } else {
            duration_title()
        },
    );
    let band = space(ui, 17.).shrink2(vec2(24., 0.));
    ui.add_space(6.);
    let sections = values.len().saturating_sub(1) as u16;
    let hit = egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(24, 0))
        .show(ui, |ui| {
            controls::bounded_settings_slider(
                ui,
                ui.scope_id().with(("ref-slider", commission)),
                index,
                0..=sections,
                minimum,
                sections > 0,
            )
        })
        .inner;
    let shift = 7.;
    let travel = (band.width() - 15.).max(0.);
    let step = travel / f32::from(sections.max(1));
    let mut left = band.left();
    let mut right = band.right();
    // Both endpoint labels stay visible. Only the commission label travels
    // with the knob, pinned between the actual measured endpoint widths.
    for i in [0, sections]
        .into_iter()
        .take(if sections > 0 { 2 } else { 1 })
        .chain(1..sections)
    {
        if commission && i != 0 && i != sections && i != *index {
            continue;
        }
        let n = values[usize::from(i)];
        let value = if commission {
            percent(n)
        } else if n == FOREVER {
            "∞".to_owned()
        } else if n < 12 {
            counted("lng_months_tiny", n as usize, ["{count}м"; 3])
        } else {
            counted("lng_years_tiny", (n / 12) as usize, ["{count}г"; 3])
        };
        let fg = color(if *index == i {
            "windowActiveTextFg"
        } else {
            "windowSubTextFg"
        });
        let g = ui
            .painter()
            .layout_no_wrap(value, FontId::proportional(12.), fg);
        let w = g.size().x;
        let x = if commission && i == 0 {
            left += w;
            band.left()
        } else if commission && i == sections {
            right -= w;
            right
        } else {
            let x = band.left() + shift + (f32::from(i) * step).round() - (w / 2.).floor();
            x.clamp(left, (right - w).max(left))
        };
        let rect = Rect::from_min_size(pos2(x, band.center().y - g.size().y / 2.), g.size());
        ui.painter().galley(rect.min, g, fg);
        if i < minimum {
            ui.painter()
                .rect_filled(rect, 0, color("windowBg").gamma_multiply(0.3));
        }
    }
    if minimum != 0 {
        let w = (7.5 + step * f32::from(minimum))
            .min(step * f32::from(*index))
            .round();
        ui.painter().rect_filled(
            Rect::from_min_size(hit.rect.min, vec2(w, hit.rect.height())),
            0,
            color("windowBg").gamma_multiply(0.3),
        );
    }
    ui.add_space(13.);
    appearance::divider_text(
        ui,
        if commission {
            tr(
                "lng_star_ref_commission_about",
                "Выберите, какой процент от дохода в звёздах будут получать партнёры за пользователей, которых привлекли в бота.",
            )
        } else {
            tr(
                "lng_star_ref_duration_about",
                "Выберите срок, в течение которого партнёру будет выплачиваться комиссия за привлечённого пользователя.",
            )
        },
    );
}

fn attention(ui: &mut egui::Ui, text: &str) -> bool {
    let response = ui
        .allocate_response(vec2(ui.available_width(), 38.), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() {
        ui.painter()
            .rect_filled(response.rect, 0, color("windowBgOver"));
    }
    ui.painter().text(
        response.rect.left_center() + vec2(22., 0.),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(14.),
        color("attentionButtonFg"),
    );
    response.clicked()
}

fn terms(active: bool) -> (&'static str, &'static str, &'static str) {
    let line = if active {
        tr(
            "lng_star_ref_update_info",
            "Обновляя программу, Вы принимаете {terms} партнёрских программ.",
        )
    } else {
        tr(
            "lng_star_ref_start_info",
            "Создавая программу, Вы принимаете {terms} партнёрских программ.",
        )
    };
    let (before, after) = line.split_once("{terms}").unwrap_or((line, ""));
    (before, tr("lng_star_ref_button_link", "условия"), after)
}

fn approval_extra(ui: &egui::Ui, width: f32, active: bool) -> f32 {
    let (before, link, after) = terms(active);
    let message = format!("{before}{link}{after}");
    let galley = ui.painter().layout(
        message,
        FontId::proportional(13.),
        color("windowSubTextFg"),
        (width - 44.).max(1.),
    );
    (galley.size().y - 36.).max(0.)
}

fn countdown(t: i64) -> String {
    let m = t / 60;
    let s = t % 60;
    if t >= 3600 {
        format!("{}:{:02}:{s:02}", t / 3600, m % 60)
    } else {
        format!("{m}:{s:02}")
    }
}

fn bottom(ui: &mut egui::Ui, draft: &Draft) -> bool {
    let seconds = draft.wait_seconds(chrono::Utc::now().timestamp());
    let label = if draft.active() {
        tr("lng_star_ref_update", "Обновить программу")
    } else {
        tr("lng_star_ref_start", "Запустить программу")
    };
    ui.add_space(12.);
    let r = space(ui, 44.).shrink2(vec2(12., 0.));
    let hit = ui.interact(
        r,
        ui.scope_id().with("open-confirm-program"),
        if seconds == 0 {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let bg = color(if seconds == 0 && hit.hovered() {
        "activeButtonBgOver"
    } else {
        "activeButtonBg"
    });
    ui.painter().rect_filled(r, 6, bg);
    let clicked = if seconds > 0 {
        let message = tr("lng_star_ref_start_disabled", "Доступно через {time}")
            .replace("{time}", &countdown(seconds));
        ui.painter().text(
            r.center_top() + vec2(0., 5.),
            Align2::CENTER_TOP,
            label,
            semibold(14.),
            color("windowFgActive").gamma_multiply(0.7),
        );
        ui.painter().text(
            r.center_top() + vec2(0., 23.),
            Align2::CENTER_TOP,
            message,
            FontId::proportional(12.),
            color("windowFgActive").gamma_multiply(0.7),
        );
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        false
    } else {
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            label,
            semibold(14.),
            color("activeButtonFg"),
        );
        hit.on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    };
    ui.add_space(10.);
    let (before, link, after) = terms(draft.active());
    if appearance::paragraph_link(ui, before, link, after, Some(TERMS), false) {
        ui.ctx().open_url(egui::OpenUrl::new_tab(TERMS));
    }
    clicked
}

pub(super) fn confirmation_label(s: &State) -> &'static str {
    if s.stopping {
        tr("lng_star_ref_warning_end", "Всё равно завершить")
    } else if s.program.as_ref().is_some_and(|d| d.active()) {
        tr("lng_star_ref_warning_update", "Обновить")
    } else {
        tr("lng_star_ref_warning_start", "Запустить")
    }
}

pub(super) fn confirm(ui: &mut egui::Ui, s: &State) {
    let Some(d) = s.program.as_ref() else { return };
    if s.stopping {
        paragraph(
            ui,
            tr(
                "lng_star_ref_warning_if_end",
                "Если Вы завершите партнёрскую программу",
            ),
            false,
        );
        for line in [
            tr(
                "lng_star_ref_warning_if_end1",
                "Все распространённые реферальные ссылки перестанут работать через **24** часа.",
            ),
            tr(
                "lng_star_ref_warning_if_end2",
                "Все партнёры получат уведомление.",
            ),
            tr(
                "lng_star_ref_warning_if_end3",
                "Запустить новую партнёрскую программу можно будет только через **24** часа.",
            ),
        ] {
            paragraph(ui, line, true);
        }
    } else {
        let warning = if d.active() {
            tr(
                "lng_star_ref_warning_change",
                "Это изменение необратимо. Вы не сможете уменьшить комиссию или срок действия. Вы сможете только увеличить их или завершить программу. В этом случае все ранее распространённые реферальные ссылки перестанут работать.",
            )
        } else {
            tr(
                "lng_star_ref_warning_text",
                "После запуска программы Вы не сможете уменьшить комиссию или срок действия. Вы сможете только увеличить их или завершить программу. В этом случае все ранее распространённые реферальные ссылки перестанут работать.",
            )
        };
        paragraph(ui, warning, false);
        let update = d.update(false);
        ui.add_space(4.);
        table(
            ui,
            &percent(update.commission),
            &settings_store::program_duration(update.months),
        );
        ui.add_space(4.);
    }
}

fn paragraph(ui: &mut egui::Ui, text: &str, bullet: bool) {
    let indent = if bullet { 20. } else { 0. };
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = (ui.available_width() - 48. - indent).max(1.);
    for (index, part) in text.split("**").enumerate() {
        let font = if index % 2 == 0 {
            FontId::proportional(14.)
        } else {
            semibold(14.)
        };
        let mut format = egui::TextFormat::simple(font, color("windowFg"));
        format.line_height = Some(22.);
        job.append(part, 0., format);
    }
    let g = ui.painter().layout_job(job);
    let r = space(ui, g.size().y + 6.);
    if bullet {
        ui.painter()
            .circle_filled(r.min + vec2(27., 11.), 3., color("windowFg"));
    }
    ui.painter()
        .galley(r.min + vec2(24. + indent, 0.), g, color("windowFg"));
}

fn table(ui: &mut egui::Ui, commission: &str, duration: &str) {
    let items = [
        (commission_title(), commission),
        (duration_title(), duration),
    ];
    let labels = items.map(|(label, _)| {
        ui.painter()
            .layout_no_wrap(label.into(), semibold(12.), color("windowBoldFg"))
    });
    let w = labels.iter().map(|g| g.size().x + 26.).fold(91., f32::max);
    let area = space(ui, 74.).shrink2(vec2(24., 0.));
    let x = area.left() + w.min(area.width() * 0.5);
    let stroke = Stroke::new(1., color("inputBorderFg"));
    ui.painter().rect_filled(
        Rect::from_min_max(area.min, pos2(x, area.bottom())),
        egui::CornerRadius {
            nw: 6,
            sw: 6,
            ..Default::default()
        },
        color("windowBgOver"),
    );
    ui.painter()
        .rect_stroke(area, 6, stroke, egui::StrokeKind::Inside);
    ui.painter().vline(x, area.y_range(), stroke);
    ui.painter().hline(area.x_range(), area.center().y, stroke);
    for (i, (g, (_, value))) in labels.into_iter().zip(items).enumerate() {
        let y = area.top() + 18.5 + i as f32 * 37.;
        ui.painter_at(Rect::from_min_max(area.min, pos2(x, area.bottom())))
            .galley(
                pos2(area.left() + 13., y - g.size().y / 2.),
                g,
                color("windowBoldFg"),
            );
        ui.painter().text(
            pos2(x + 13., y),
            Align2::LEFT_CENTER,
            value,
            FontId::proportional(12.),
            color("windowFg"),
        );
    }
}

fn add_button(ui: &mut egui::Ui, bot: &str) -> bool {
    let hit = ui
        .allocate_response(vec2(ui.available_width(), 38.), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let r = hit.rect;
    let fg = color("windowActiveTextFg");
    if hit.hovered() {
        ui.painter().rect_filled(r, 0, color("windowBgOver"));
    }
    mask(
        ui,
        "program-add-bot",
        resource!("menu/bot_add"),
        r.left_center() + vec2(34., 0.),
        24.,
        fg,
    );
    let text = tr("lng_star_ref_add_bot", "Добавить {bot}").replace("{bot}", bot);
    let mut job = egui::text::LayoutJob::simple_singleline(text, FontId::proportional(14.), fg);
    job.wrap = egui::text::TextWrapping::truncate_at_width((r.width() - 92.).max(1.));
    let label = ui.painter().layout_job(job);
    ui.painter()
        .galley(r.left_center() + vec2(74., -label.size().y / 2.), label, fg);
    hit.clicked()
}

pub(super) fn existing(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    b: &Details,
    s: &mut State,
    next: &mut Option<Work>,
) {
    ui.add_space(6.);
    if s.program.as_ref().is_some_and(|d| !d.active()) && add_button(ui, b.title(&chat.title)) {
        s.pending = None;
        s.dialog = Some(Dialog::Setup);
        return;
    }
    for item in &s.programs {
        let hit = settings_store::program_row(ui, app, item);
        if let Some(menu) = appearance::context_at_pointer(&hit) {
            menu.frame(crate::ui::chats::popup_frame().inner_margin(egui::Margin::symmetric(0, 5)))
                .show(|ui| {
                    ui.set_width(208.);
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    if menu_entry(
                        ui,
                        tr("lng_star_ref_list_my_open", "Открыть приложение"),
                        "starref-menu-bot",
                        resource!("menu/bot"),
                    ) {
                        let input: e::InputPeer = item.peer.reference.into();
                        if let e::InputPeer::User(p) = input {
                            s.open_program = Some(PeerTarget::User {
                                id: p.user_id,
                                access_hash: p.access_hash,
                            });
                        }
                        ui.close();
                    }
                });
        }
        if hit.clicked() {
            s.pending = None;
            s.selected = Some(item.clone());
            s.recipient = s.owner.clone();
            s.dialog = Some(Dialog::Referral);
            s.referral = None;
            s.checked = false;
            *next = Some(s.referral_request(false));
            break;
        }
    }
    if let Some(offset) = &s.offset
        && s.pending.is_none()
        && s.dialog == Some(Dialog::Existing)
        && (if s.error.is_some() {
            primary(ui, "Повторить", 22., 40.)
        } else {
            ui.cursor().top() < ui.clip_rect().bottom() + 80.
        })
    {
        *next = Some(Work::Existing(offset.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn start_timer_formats_as_in_starref_setup() {
        assert_eq!(countdown(4), "0:04");
        assert_eq!(countdown(3599), "59:59");
        assert_eq!(countdown(3661), "1:01:01");
        assert_eq!(countdown(86400), "24:00:00");
    }

    struct View {
        ctx: egui::Context,
        app: RAyugramApp,
        height: f32,
    }
    impl View {
        fn new(active: bool) -> Self {
            let ctx = egui::Context::default();
            let mut app = RAyugramApp::isolated(&ctx);
            let mut chat = crate::ui::chats::tests::private_chat(42);
            chat.bot = true;
            app.peer_info.chat = Some(chat.id);
            app.peer_info.linked = Some(chat);
            let b = Details {
                editable: true,
                setup_limits: Some((1, 800)),
                program: active.then_some(Program {
                    commission: 200,
                    months: Some(12),
                    daily: None,
                    end: None,
                }),
                ..Default::default()
            };
            app.peer_info.bot.program = Draft::new(&b);
            app.peer_info.bot.dialog = Some(Dialog::Setup);
            app.peer_info.result = Some(Ok(Info {
                bot: Some(b),
                ..Default::default()
            }));
            Self {
                ctx,
                app,
                height: 1048.,
            }
        }
        fn draw(&mut self, events: Vec<egui::Event>) -> Vec<(String, Pos2)> {
            let mut output = self.ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., self.height))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let mut body = ui.max_rect();
                    body.min.y += 24.;
                    ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                        crate::ui::peer_info::show_overlay(ui, &mut self.app)
                    });
                },
            );
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter_map(|x| match &x.shape {
                    egui::Shape::Text(t)
                        if x.clip_rect
                            .contains(t.pos + t.galley.rect.center().to_vec2()) =>
                    {
                        Some((
                            t.galley.job.text.clone(),
                            t.pos + t.galley.rect.center().to_vec2(),
                        ))
                    }
                    _ => None,
                })
                .collect()
        }
        fn at(&mut self, label: &str) -> Pos2 {
            for _ in 0..6 {
                self.draw(vec![]);
            }
            let all = self.draw(vec![]);
            all.iter()
                .rev()
                .find(|(s, _)| s == label)
                .unwrap_or_else(|| panic!("missing {label} in {all:?}"))
                .1
        }
        fn click(&mut self, at: Pos2, button: egui::PointerButton) {
            for pressed in [true, false] {
                self.draw(vec![
                    egui::Event::PointerMoved(at),
                    egui::Event::PointerButton {
                        pressed,
                        pos: at,
                        button,
                        modifiers: Default::default(),
                    },
                ]);
            }
        }
        fn escape(&mut self) {
            self.draw(vec![]);
            for pressed in [true, false] {
                self.draw(vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Default::default(),
                }]);
            }
        }
    }
    #[test]
    fn commission_slider_and_confirmation_are_a_draft_until_the_last_click() {
        use egui::PointerButton::*;
        let mut v = View::new(false);
        let commission = v.at("20%");
        let duration = v.at("1г");
        v.click(pos2(480., commission.y + 22.), Primary);
        v.click(pos2(370., duration.y + 22.), Primary);
        let state = &v.app.peer_info.bot;
        let change = state.program.as_ref().unwrap().update(false);
        assert_eq!((change.commission, change.months), (410, Some(3)));
        let start = v.at("Запустить программу");
        v.click(start, Secondary);
        assert_eq!(v.app.peer_info.bot.dialog, Some(Dialog::Setup));
        v.click(start, Primary);
        assert_eq!(v.app.peer_info.bot.dialog, Some(Dialog::ConfirmProgram));
        v.at("3 месяца");
        v.at("41%");
        assert!(v.app.peer_info.bot.pending.is_none());
        v.escape();
        assert_eq!(v.app.peer_info.bot.dialog, Some(Dialog::Setup));
        let start = v.at("Запустить программу");
        v.click(start, Primary);
        let action = v.at("Запустить");
        v.click(action, Secondary);
        assert!(v.app.peer_info.bot.pending.is_none());
        v.click(action, Primary);
        let token = v.app.peer_info.bot.pending.expect("isolated request");
        v.click(action, Primary);
        assert_eq!(v.app.peer_info.bot.pending, Some(token));
        v.app.peer_info.receive_page(token, Err("OFFLINE".into()));
        v.at("OFFLINE");
        assert!(v.app.peer_info.bot.pending.is_none());
    }

    #[test]
    fn bot_program_nested_layers_do_not_lose_draft_or_navigate_back_to_edit() {
        use egui::PointerButton::*;
        let mut v = View::new(false);
        let existing = v.at("Существующие программы");
        v.click(existing, Secondary);
        assert!(v.app.peer_info.bot.pending.is_none());
        v.click(existing, Primary);
        let pending = v.app.peer_info.bot.pending.unwrap();
        assert_eq!(v.app.peer_info.bot.dialog, Some(Dialog::Existing));
        let button = v.at("Закрыть");
        v.click(button, Primary);
        assert_eq!(v.app.peer_info.bot.dialog, Some(Dialog::Setup));
        v.app.peer_info.receive_page(pending, Err("STALE".into()));
        assert!(v.app.peer_info.bot.reply.is_none());
        v.height = 656.;
        let primary = v.at("Запустить программу");
        assert!(primary.y < 630.);
        v.escape();
        assert_eq!(v.app.peer_info.bot.dialog, None);
        assert_eq!(v.app.peer_info.chat, Some(42));
    }

    #[test]
    fn cannot_lower_published_terms_or_stop_with_a_secondary_click() {
        use egui::PointerButton::*;
        let mut v = View::new(true);
        let label = v.at("20%");
        v.click(pos2(317., label.y + 22.), Primary);
        assert_eq!(
            v.app
                .peer_info
                .bot
                .program
                .as_ref()
                .unwrap()
                .update(false)
                .commission,
            200
        );
        v.app.peer_info.bot.dialog = Some(Dialog::ConfirmProgram);
        v.app.peer_info.bot.stopping = true;
        let stop = v.at("Всё равно завершить");
        v.click(stop, Secondary);
        assert!(v.app.peer_info.bot.pending.is_none());
        v.escape();
        assert_eq!(v.app.peer_info.bot.dialog, Some(Dialog::Setup));
        assert!(v.app.peer_info.bot.pending.is_none());
    }
}
