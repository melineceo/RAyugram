//! The closing period is relative until submit, a calendar choice is absolute.
use super::{Local, PollDraft, RAyugramApp, TimeZone, appearance, assets, color, fields, semibold};
use crate::ui::calls::join;
use chrono::Datelike;
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Vec2, vec2};

pub(super) fn row(
    ui: &mut egui::Ui,
    title: &str,
    right: &str,
    toggle: Option<&mut bool>,
) -> egui::Response {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::click());
    if hit.hovered() {
        ui.painter().rect_filled(r, 0., color("windowBgOver"));
    }
    let fg = color("windowFg");
    let font = FontId::proportional(14.);
    let w = ui
        .painter()
        .text(
            r.left_center() + vec2(22., 0.),
            Align2::LEFT_CENTER,
            title,
            font.clone(),
            fg,
        )
        .width();
    if let Some(value) = toggle {
        let control = Rect::from_center_size(r.right_center() - vec2(36., 0.), vec2(32., 18.));
        let changed = appearance::toggle_at(ui, control, hit.id.with("switch"), value, true);
        if !changed && hit.clicked() {
            *value = !*value;
        }
    } else {
        let fg = color("lightButtonFg");
        let text =
            appearance::elided_text(ui, right, font.clone(), fg, (r.width() - w - 52.).max(8.)).0;
        ui.painter_at(r).text(
            r.right_center() - vec2(22., 0.),
            Align2::RIGHT_CENTER,
            text,
            font,
            fg,
        );
    }
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
}
pub(super) fn toast(ui: &egui::Ui, message: &str) {
    let p = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        ui.scope_id().with("poll-error"),
    ));
    let text = p.layout(
        message.into(),
        FontId::proportional(14.),
        Color32::WHITE,
        (ui.available_width() - 42.).max(120.),
    );
    let r = Rect::from_center_size(ui.ctx().content_rect().center(), text.size());
    p.rect_filled(
        r.expand2(vec2(16., 10.)),
        8.,
        Color32::from_black_alpha(192),
    );
    p.galley(r.min, text, Color32::WHITE);
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(150));
}
const CHOICES: [(i32, &str, &str); 6] = [
    (3600, "1 час", "1ч"),
    (10800, "3 часа", "3ч"),
    (28800, "8 часов", "8ч"),
    (86400, "1 день", "1д"),
    (259200, "3 дня", "3д"),
    (0, "Другое", ""),
];

#[derive(Default)]
pub(super) struct Duration {
    preset: Option<i32>,
    absolute: Option<i32>,
    choose: Option<join::Schedule>,
    selected: Option<usize>,
    anchor: Option<egui::Pos2>,
}
impl Duration {
    fn time(&self, now: i32) -> (i32, i32) {
        let until = self
            .absolute
            .unwrap_or_else(|| now.saturating_add(self.preset.unwrap_or(86400)));
        (until.saturating_sub(now), until)
    }
    fn select(&mut self, n: usize, now: i32) {
        let (period, _, _) = CHOICES[n];
        if period == 0 {
            let (delta, end) = self.time(now);
            let until = if delta > 0 {
                end
            } else {
                now.saturating_add(86400)
            };
            if let Some(local) = Local.timestamp_opt(i64::from(until), 0).single() {
                self.choose = Some(join::Schedule::starting(local.naive_local()));
            }
        } else {
            self.preset = Some(period);
            self.absolute = None;
        }
    }
    pub(super) fn nested(&mut self, root: &egui::Ui) -> bool {
        let Some(schedule) = &mut self.choose else {
            return false;
        };
        let now = Local::now();
        let min = now + chrono::Duration::minutes(1);
        let max = now + chrono::Duration::days(365);
        if schedule.calendar(
            root,
            "poll-end-calendar",
            min.date_naive()..=max.date_naive(),
        ) {
            return true;
        }
        let modal = join::dialog(root, "poll-end-date").show(root.ctx(), |ui| {
            let r = ui.allocate_exact_size(vec2(364., 197.), Sense::hover()).0;
            join::heading(ui, r, "Окончание опроса");
            let (time, enter) = schedule.restriction_fields(ui, r.min, now);
            let time = time
                .and_then(|v| Local.from_local_datetime(&v).earliest())
                .filter(|v| *v >= min && *v <= max)
                .and_then(|v| i32::try_from(v.timestamp()).ok());
            let (ok, cancel) = join::footer(ui, r, "Выбрать", time.is_some());
            (cancel, if ok || enter { time } else { None })
        });
        let (cancel, time) = modal.inner;
        if cancel || modal.should_close() {
            self.choose = None;
        } else if let Some(t) = time {
            self.choose = None;
            self.absolute = Some(t);
            self.preset = None;
        }
        true
    }
    pub(super) fn show(&mut self, ui: &mut egui::Ui, _app: &RAyugramApp, draft: &mut PollDraft) {
        let now = Local::now();
        let ts = now.timestamp() as i32;
        let (_, end) = self.time(ts);
        let label = Local
            .timestamp_opt(i64::from(end), 0)
            .single()
            .map(|d| {
                let month = crate::model::short_month(d.month() as i32).unwrap_or_default();
                if d.year() == now.year() {
                    format!("{} {month} в {}", d.day(), d.format("%-H:%M"))
                } else {
                    format!("{} {month} {} в {}", d.day(), d.year(), d.format("%-H:%M"))
                }
            })
            .unwrap_or_default();
        if self.absolute.is_none() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(
                    1 + (59 - ts.rem_euclid(60)) as u64,
                ));
        }
        let hit = row(ui, "Завершение опроса", &label, None);
        let id = hit.id.with("deadline-presets");
        if hit.clicked() {
            self.selected = None;
            // Toggle does not store a PointerFixed position in egui. Keep the
            // opener's position through hover, arrow navigation and scrolling.
            self.anchor = Some(hit.interact_pointer_pos().unwrap_or(hit.rect.left_bottom()) + vec2(5., 0.));
        }
        let mut choice = None;
        egui::Popup::from_toggle_button_response(&hit)
          .id(id).at_position(self.anchor.unwrap_or(hit.rect.left_bottom())).align(egui::RectAlign::BOTTOM_START).gap(0.)
          .width(156.)
          .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(0,5)).fill(color("windowBg")).corner_radius(6.).shadow(ui.visuals().popup_shadow))
          .show(|ui|{
            ui.set_width(156.);
            ui.spacing_mut().item_spacing.y=0.;
            for (key,step) in [(egui::Key::ArrowUp,5),(egui::Key::ArrowDown,1)]{
                if ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,key)){
                    self.selected=Some(self.selected.map_or(if step==1{0}else{5},|n|(n+step)%6));
                }
            }
            if ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Enter)){choice=self.selected;}
            for (i,(_,title,tiny)) in CHOICES.iter().enumerate(){
                let (r,response)=ui.allocate_exact_size(vec2(156.,34.),Sense::click());
                if response.hovered()&&ui.input(|i|i.pointer.is_moving()){self.selected=Some(i);}
                if self.selected==Some(i)|| self.selected.is_none() && response.hovered(){ui.painter().rect_filled(r,0.,color("windowBgOver"));}
                if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked(){choice=Some(i);}
                let at=r.left_center()+vec2(27.,0.);
                let fg=color("menuIconFg");
                if !tiny.is_empty(){timer(ui,at+vec2(-1.,3.),tiny,fg);}
                else{
                    let icon=appearance::source_texture(ui,include_bytes!("../../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/customize@2x.png"));
                    assets::paint_icon(ui.painter(),&icon,Rect::from_center_size(at,Vec2::splat(20.)),fg);
                }
                ui.painter().text(r.left_center()+vec2(54.,0.),Align2::LEFT_CENTER,*title,FontId::proportional(13.),color("windowFg"));
            }
            if choice.is_some(){ui.close();}
          });
        if let Some(n) = choice {
            self.select(n, ts);
        }
        row(ui, "Скрыть результаты", "", Some(&mut draft.hide_results));
        ui.add_space(6.);
        fields::info(
            ui,
            "Если включено, результаты будут скрыты до завершения опроса.",
            60.,
        );
        let (period, date) = self.time(ts);
        draft.close_period = Some(period);
        draft.close_date = Some(date);
    }
}

// ui/effects/ttl_icon.cpp, solid left semicircle and dotted right semicircle.
fn timer(ui: &egui::Ui, center: egui::Pos2, label: &str, fg: Color32) {
    let point = |i: f32| center + egui::Vec2::angled(i * std::f32::consts::PI) * 8.;
    ui.painter().add(egui::Shape::line(
        (0..=24).map(|n| point(0.5 + n as f32 / 24.)).collect(),
        (1.5, fg),
    ));
    for i in 1..8 {
        ui.painter()
            .circle_filled(point(-0.5 + i as f32 / 8.), 0.85, fg);
    }
    ui.painter()
        .text(center, Align2::CENTER_CENTER, label, semibold(9.), fg);
}

#[test]
fn relative_periods_and_custom_end_are_not_interchanged() {
    let mut duration = Duration::default();
    assert_eq!(duration.time(10), (86400, 86410));
    duration.select(1, 11);
    assert_eq!(duration.time(20), (10800, 10820));
    duration.select(5, 22);
    assert!(duration.choose.is_some());
    assert_eq!(duration.time(24), (10800, 10824));
    duration.absolute = Some(8888);
    assert_eq!(duration.time(100), (8788, 8888));
    assert!(duration.time(9000).0 < 0);
    duration.select(0, 100);
    assert_eq!(duration.time(100), (3600, 3700));
}
