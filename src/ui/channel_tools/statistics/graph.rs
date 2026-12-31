//! Channel and message statistics charts. The range handles, series choices and zoom
//! live in the section. The export always uses the original Telegram data.
use super::*;
use chrono::{Datelike, Timelike, Utc};
use egui::{CornerRadius, CursorIcon, Shape, StrokeKind};

mod stack;

enum Detail {
    Remote(String, i64),
    Day(usize),
}
fn percent(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Languages | Kind::GroupLanguages | Kind::GroupWeek
    )
}
pub(super) fn day(x: i64) -> String {
    date(x, Mode::Day)
}

use crate::telegram::peer_info::earn::{SCALE, Unit};
use crate::ui::peer_info::earn::{currency_icon, number, usd};

#[derive(Clone, Copy)]
enum ChartSubject {
    Metric(Kind),
    TopHours,
    Income(Unit, f64),
}
impl From<Kind> for ChartSubject {
    fn from(kind: Kind) -> Self {
        Self::Metric(kind)
    }
}
impl ChartSubject {
    fn title(self) -> &'static str {
        match self {
            Self::Metric(kind) => title(kind),
            Self::TopHours => tr("lng_channel_earn_chart_top_hours", "Часы активности"),
            Self::Income(Unit::Ton, _) => tr("lng_channel_earn_chart_revenue", "Вознаграждения"),
            Self::Income(Unit::Stars, _) => tr("lng_bot_earn_chart_revenue", "Поступления"),
        }
    }
    fn metric(self) -> Option<Kind> {
        if let Self::Metric(kind) = self {
            Some(kind)
        } else {
            None
        }
    }
    fn currency(self) -> Option<(Unit, f64)> {
        if let Self::Income(unit, rate) = self
            && rate.is_finite()
            && rate > 0.
        {
            Some((unit, rate))
        } else {
            None
        }
    }
}
pub(in crate::ui) struct Panel {
    kind: ChartSubject,
    overview: View,
    detail: Option<(i64, View)>,
}
struct View {
    data: Arc<Chart>,
    active: Vec<bool>,
    range: Range,
    grab: Option<(Handle, Range)>,
    slide: Option<(f64, Range, Range)>,
    day_width: f32,
    point: Option<usize>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Range {
    a: f32,
    b: f32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Handle {
    Start,
    End,
    Move,
}
impl Range {
    const FULL: Self = Self { a: 0., b: 1. };
    fn size(self) -> f32 {
        self.b - self.a
    }
    fn resize(self, handle: Handle, by: f32, minimum: f32) -> Self {
        let min = minimum.clamp(0.001, 1.).min(self.size());
        match handle {
            Handle::Start => Self {
                a: (self.a + by).clamp(0., (self.b - min).max(0.)),
                ..self
            },
            Handle::End => Self {
                b: (self.b + by).clamp((self.a + min).min(1.), 1.),
                ..self
            },
            Handle::Move => {
                let d = by.clamp(-self.a, 1. - self.b);
                Self {
                    a: self.a + d,
                    b: self.b + d,
                }
            }
        }
    }
    fn limits(self, last: usize) -> (usize, usize) {
        // The header includes the first and last dates inside the handles.
        // Keep exact day boundaries stable after conversion to fractions.
        let boundary = |f: f32| {
            let x = f * last as f32;
            if (x - x.round()).abs() <= f32::EPSILON * last as f32 {
                x.round()
            } else {
                x
            }
        };
        let first = (boundary(self.a).ceil() as usize).min(last);
        (
            first,
            (boundary(self.b).floor() as usize).clamp(first, last),
        )
    }
}

impl View {
    fn new(data: Arc<Chart>) -> Self {
        let (a, b) = data.default_zoom;
        let n = data.x.len().saturating_sub(1) as f32;
        let range = if a < b && n > 0. {
            Range {
                a: a as f32 / n,
                b: b as f32 / n,
            }
        } else {
            Range::FULL
        };
        Self {
            active: data.lines.iter().map(|line| !line.hidden).collect(),
            range,
            data,
            grab: None,
            slide: None,
            day_width: 0.,
            point: None,
        }
    }
    fn caption_width(&mut self, ui: &egui::Ui) -> f32 {
        // Times and dates have a bounded set of widths in Open Sans.
        let hour = self.data.step() < 86_400_000;
        if hour {
            // The Windows caption font uses integer advances for both the
            // tabular digits and the colon. This width also sets the index
            // offset in ChartWidget::updateBottomDates, not just the fade.
            let digit = (10.0_f32 * 1171. / 2048.).round();
            let colon = (10.0_f32 * 545. / 2048.).round();
            return 4. * digit + colon;
        }
        // StatisticalChart::measure uses the widest caption over the
        // whole time interval, including the next nine day labels.
        if self.day_width <= 0. {
            let start = self.data.x[0];
            let step = self.data.step();
            let count =
                (self.data.x[self.data.x.len() - 1].saturating_sub(start) / step).min(356) + 10;
            let mut seen = [[false; 2]; 12];
            self.day_width = ui.fonts_mut(|f| {
                let font = FontId::proportional(10.);
                let mut width = 1.0_f32;
                for index in 0..count {
                    let stamp = start.saturating_add(index.saturating_mul(step));
                    let Some(dt) = Local.timestamp_millis_opt(stamp).single() else {
                        continue;
                    };
                    let key = &mut seen[dt.month0() as usize][usize::from(dt.day() >= 10)];
                    if *key {
                        continue;
                    }
                    *key = true;
                    let label = date(stamp, Mode::Axis);
                    let advance = label
                        .chars()
                        .map(|c| f.glyph_width(&font, c).round())
                        .sum::<f32>();
                    width = width.max(advance);
                }
                width
            });
        }
        self.day_width
    }
    fn toggle(&mut self, i: usize) -> bool {
        if self.active[i] && !self.active.iter().enumerate().any(|(n, &on)| n != i && on) {
            return false;
        }
        self.active[i] = !self.active[i];
        true
    }
}

impl Panel {
    pub(super) fn new(kind: Kind, chart: Arc<Chart>) -> Self {
        Self::create(kind.into(), chart)
    }

    pub(in crate::ui) fn rewards(chart: Arc<Chart>, currency: Option<(Unit, f64)>) -> Self {
        let kind = currency.map_or(ChartSubject::TopHours, |(u, r)| ChartSubject::Income(u, r));
        Self::create(kind, chart)
    }

    fn create(kind: ChartSubject, chart: Arc<Chart>) -> Self {
        Self {
            kind,
            overview: View::new(chart),
            detail: None,
        }
    }
    pub(super) fn zoom(&mut self, data: Arc<Chart>, x: i64) {
        self.detail = Some((x, View::new(data)));
    }
    pub(in crate::ui) fn show(&mut self, ui: &mut egui::Ui, busy: bool) -> Option<(String, i64)> {
        let zoomed = self.detail.is_some();
        // A remote zoom is placed on top of the original ChartWidget. It
        // doesn't collapse the parent's filters or move the next chart.
        let top = ui.cursor().top();
        let reserved = if zoomed {
            let chart = &self.overview.data;
            let header = if chart.x[0] < 86_400_000 { 40. } else { 58. };
            let footer = if !chart.hide_footer && chart.x.len() > 1 {
                53.
            } else {
                0.
            };
            header + 201. + footer + filter_layout(ui, chart, |_, _| {})
        } else {
            0.
        };
        // A zoom response may include the previous and next days to allow
        // scrubbing. The heading is anchored to the point that was requested.
        let (selected, view) = match &mut self.detail {
            Some((x, view)) => (Some(*x), view),
            None => (None, &mut self.overview),
        };
        let pie = zoomed && self.kind.metric().is_some_and(percent);
        let (a, b) = if pie {
            stack::selected(view)
        } else {
            view.range.limits(view.data.x.len() - 1)
        };
        let head = item(
            ui,
            if view.data.x[0] < 86_400_000 {
                40.
            } else if self.kind.metric().is_none() {
                56.
            } else {
                58.
            },
        );

        let x = &view.data.x;
        let selected = selected.filter(|_| !pie);
        let from = date(selected.unwrap_or(x[a]), Mode::Day);
        let to = date(selected.unwrap_or(x[b]), Mode::Day);
        let sub = if x[0] < 86_400_000 {
            String::new()
        } else if from != to {
            format!("{from} — {to}")
        } else {
            from
        };
        let heading_y = if self.kind.metric().is_some() {
            24.
        } else {
            21.
        };
        heading(ui, head.min + vec2(22., heading_y), self.kind.title());
        single(
            ui,
            head.min + vec2(22., heading_y + 18.),
            head.width() - 44.,
            &sub,
            FontId::proportional(11.),
            color("windowSubTextFg"),
        );
        let mut back = false;
        if zoomed {
            let text = tr("lng_stats_zoom_out", "Уменьшить");
            let target = Rect::from_center_size(head.right_top() + vec2(-61., 31.), vec2(82., 20.));
            let r = ui
                .interact(target, ui.make_persistent_id("unzoom"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if r.hovered() {
                ui.painter().rect_filled(target, 12., color("windowBgOver"));
            }
            ui.painter().text(
                target.center(),
                Align2::CENTER_CENTER,
                text,
                semibold(11.),
                color("windowActiveTextFg"),
            );
            back = r.clicked();
        }
        if busy {
            let box_ = Rect::from_center_size(head.right_top() + vec2(-32., 24.), Vec2::splat(18.));
            egui::Spinner::new().size(16.).paint_at(ui, box_);
        }
        let area = item(ui, 201.).shrink2(vec2(21., 0.));
        let mut request = None;
        if ui.is_rect_visible(area) {
            if pie {
                stack::pie(ui, view, area);
            } else {
                request = plot(ui, view, self.kind, area, !zoomed && !busy);
            }
        }
        if !view.data.hide_footer && view.data.x.len() > 1 {
            ui.add_space(11.);
            let nav = item(ui, 42.).shrink2(vec2(20., 0.));
            if ui.is_rect_visible(nav) {
                navigator(ui, view, self.kind, nav, pie);
            }
        }
        filters(ui, view);
        let remaining = top + reserved - ui.cursor().top();
        if remaining > 0. {
            ui.add_space(remaining);
        }
        if back {
            self.detail = None;
        }
        match request {
            Some(Detail::Day(k)) => {
                let data = stack::detail(&self.overview, k);
                self.detail = Some((self.overview.data.x[k], data));
                ui.ctx().request_repaint();
                None
            }
            Some(Detail::Remote(token, x)) => Some((token, x)),
            None => None,
        }
    }
}

fn ink(c: Option<&str>, i: usize) -> Color32 {
    let raw = c.unwrap_or_default();
    let (key, rgb) = raw.rsplit_once('#').unwrap_or((raw, ""));
    let roles = [
        "statisticsChartLineBlue",
        "statisticsChartLineGreen",
        "statisticsChartLineRed",
        "statisticsChartLineGolden",
        "statisticsChartLineLightblue",
        "statisticsChartLineLightgreen",
        "statisticsChartLineOrange",
        "statisticsChartLineIndigo",
        "statisticsChartLinePurple",
        "statisticsChartLineCyan",
    ];
    let names = [
        "BLUE",
        "GREEN",
        "RED",
        "GOLDEN",
        "LIGHTBLUE",
        "LIGHTGREEN",
        "ORANGE",
        "INDIGO",
        "PURPLE",
        "CYAN",
    ];
    if let Some(n) = names.iter().position(|&k| k == key) {
        return color(roles[n]);
    }
    if rgb.len() == 6
        && let Ok(hex) = u32::from_str_radix(rgb, 16)
    {
        return Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    }
    color(roles[i % roles.len()])
}
#[derive(PartialEq, Eq, Clone, Copy)]
enum Mode {
    Day,
    Full,
    Axis,
    Hour,
    Moment,
}
fn date(x: i64, mode: Mode) -> String {
    if x < 86_400_000 {
        return format!("{x:02}:00");
    }
    let Some(utc) = Utc.timestamp_millis_opt(x).single() else {
        return String::new();
    };
    let t = utc.with_timezone(&Local);
    let month = [
        tr("lng_month1_small", "янв"),
        tr("lng_month2_small", "фев"),
        tr("lng_month3_small", "март"),
        tr("lng_month4_small", "апр"),
        tr("lng_month5_small", "мая"),
        tr("lng_month6_small", "июн"),
        tr("lng_month7_small", "июл"),
        tr("lng_month8_small", "авг"),
        tr("lng_month9_small", "сент"),
        tr("lng_month10_small", "окт"),
        tr("lng_month11_small", "ноя"),
        tr("lng_month12_small", "дек"),
    ][t.month0() as usize];
    let weekday =
        ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"][t.weekday().num_days_from_monday() as usize];
    let d = t.day();
    match mode {
        Mode::Day => format!("{d} {month} {}", t.year()),
        Mode::Full | Mode::Moment if utc.hour() == 0 && utc.minute() == 0 => {
            format!("{weekday}, {d} {month} {}", t.year())
        }
        Mode::Axis => format!("{d} {month}"),
        Mode::Hour => t.format("%H:%M").to_string(),
        Mode::Full | Mode::Moment => format!("{weekday}, {d} {month} {}", t.format("%H:%M")),
    }
}

struct Series {
    r: Rect,
    range: Range,
    start: usize,
    end: usize,
    dual: bool,
    bar: bool,
    stacked: bool,
    percentages: bool,
    floor: f32,
    peaks: Vec<f32>,
    colors: Vec<Color32>,
    n: usize,
}
impl Series {
    fn new(view: &View, subject: impl Into<ChartSubject>, r: Rect, range: Range) -> Self {
        let subject = subject.into();
        let kind = subject.metric();
        let n = view.data.x.len();
        let start = (range.a * (n - 1) as f32).floor() as usize;
        let end = ((range.b * (n - 1) as f32).ceil() as usize).min(n - 1);
        let dual = matches!(
            kind,
            Some(Kind::Activity | Kind::InstantView | Kind::StoryActivity | Kind::GroupActions)
        ) && view.data.lines.len() == 2;
        let stacked = matches!(
            kind,
            Some(Kind::Sources | Kind::JoinSources | Kind::GroupSources | Kind::GroupContent)
        ) || matches!(subject, ChartSubject::Income(..));
        let bar = stacked
            || matches!(subject, ChartSubject::TopHours)
            || matches!(kind, Some(Kind::Reactions | Kind::StoryReactions));
        let percentages = kind.is_some_and(percent);
        let mut floor = 0.;
        let mut peaks = vec![];
        let mut colors = vec![];
        for (i, line) in view.data.lines.iter().enumerate() {
            colors.push(ink(line.color.as_deref(), i));
            peaks.push(if view.active[i] {
                line.y[start..=end]
                    .iter()
                    .copied()
                    .max()
                    .unwrap_or(1)
                    .max(1) as f32
            } else {
                0.
            });
        }
        if percentages {
            peaks.fill(100.);
        } else if stacked {
            let max = (start..=end)
                .map(|j| stack::sum(view, j))
                .fold(1., f32::max);
            peaks.fill(max);
        } else if dual {
            // The scale ratio comes from the complete data and stays stable
            // while the user scrolls the range.
            let scale = view
                .data
                .lines
                .iter()
                .map(|l| l.y.iter().copied().max().unwrap_or(0).max(1) as f32)
                .collect::<Vec<_>>();
            let height = (peaks[0] / scale[0]).max(peaks[1] / scale[1]);
            for (p, m) in peaks.iter_mut().zip(scale) {
                *p = (m * height).max(1.);
            }
        } else {
            let mut max = peaks.iter().copied().fold(1., f32::max);
            if !bar {
                let (low, high) = stack::bounds(view, start, end, max);
                floor = low;
                max = high;
            }
            peaks.fill(max);
        }
        Self {
            r,
            range,
            start,
            end,
            dual,
            bar,
            stacked,
            percentages,
            floor,
            peaks,
            colors,
            n,
        }
    }
    fn x(&self, index: usize) -> f32 {
        let unit = if self.bar {
            (index as f32 + 0.5) / self.n as f32
        } else if self.n == 1 {
            0.5
        } else {
            index as f32 / (self.n - 1) as f32
        };
        self.r.left() + self.r.width() * (unit - self.range.a) / self.range.size()
    }
    fn nearest(&self, x: f32) -> usize {
        let t =
            self.range.a + self.range.size() * ((x - self.r.left()) / self.r.width()).clamp(0., 1.);
        let i = if self.bar {
            (t * self.n as f32).floor()
        } else {
            (t * (self.n - 1) as f32).round()
        };
        (i as usize).clamp(self.start, self.end)
    }
    fn point(&self, i: usize, x: usize, y: i64) -> Pos2 {
        pos2(
            self.x(x),
            self.r.bottom()
                - self.r.height() * (y as f32 - self.floor) / (self.peaks[i] - self.floor).max(1.),
        )
    }
    fn paint(&self, ui: &egui::Ui, v: &View, mini: bool) {
        let painter = ui.painter_at(self.r.expand2(vec2(0., 1.)));
        let stroke = if mini { 1. } else { 2. };
        let stride = ((self.end - self.start) / ((self.r.width().max(1.) * 2.) as usize)).max(1);
        if self.stacked || self.percentages {
            return stack::paint(self, v, &painter, mini, stride);
        }
        for (i, line) in v.data.lines.iter().enumerate() {
            if !v.active[i] {
                continue;
            }
            let color = self.colors[i];
            let mut points = Vec::new();
            let mut start = self.start;
            // Preserve narrow peaks when many samples occupy one pixel.
            while start <= self.end {
                let last = (start + stride - 1).min(self.end);
                let data = start..=last;
                let point = if stride > 1 {
                    data.clone().max_by_key(|&k| line.y[k]).unwrap_or(start)
                } else {
                    start
                };
                let peak = self.point(i, point, line.y[point]);
                if self.bar {
                    let step = self.r.width() / self.range.size() / self.n as f32 * stride as f32;
                    let left = peak.x - step * 0.5;
                    points.push(pos2(left, peak.y));
                    points.push(pos2(left + step, peak.y));
                } else {
                    if stride > 1 {
                        let low = data.min_by_key(|&k| line.y[k]).unwrap_or(start);
                        let p = self.point(i, low, line.y[low]);
                        if low < point {
                            points.push(p);
                        }
                        points.push(peak);
                        if low > point {
                            points.push(p);
                        }
                    } else {
                        points.push(peak);
                    }
                }
                start = last + 1;
            }
            {
                let stroke = if self.bar { 1. } else { stroke };
                if points.len() > 1 {
                    painter.add(Shape::line(points, Stroke::new(stroke, color)));
                } else if let Some(pt) = points.first() {
                    painter.circle_filled(*pt, stroke, color);
                }
            }
        }
    }
}

fn axis(v: f32) -> String {
    crate::model::compact_count(v as u32)
}

// A caption step is always a power of two. The same index remains labeled
// while scrolling and the nearest labels fade out as they reach the edges.
fn caption_step(intervals: f32) -> usize {
    let count = (intervals / 6.) as usize;
    count
        .saturating_add(1)
        .checked_next_power_of_two()
        .unwrap_or(usize::MAX)
}
fn rulers(ui: &egui::Ui, v: &mut View, s: &Series, hour: bool, currency: Option<(Unit, f64)>) {
    let grey = color("windowSubTextFg");
    let peak = (s.peaks[0] - s.floor).max(1.);
    let count = if peak < 6. {
        peak as i32
    } else if peak < 12. {
        (peak / 2.).ceil() as i32
    } else {
        5
    };
    for i in 0..=count {
        let step = if peak < 6. {
            1.
        } else if peak < 12. {
            2.
        } else {
            peak / 5.
        };
        let value = (i as f32 * step).floor();
        let frac = value / (step * count as f32).max(1.);
        let y = s.r.bottom() - s.r.height() * frac;
        ui.painter().hline(
            s.r.x_range(),
            y,
            Stroke::new(1., color("boxTextFg").gamma_multiply(0.06)),
        );
        if let Some((unit, rate)) = currency {
            let value = match unit {
                Unit::Stars => value as f64,
                Unit::Ton => value as f64 / SCALE as f64,
            };
            currency_icon(ui, unit, pos2(s.r.left() + 6., y - 8.), 12., grey);
            let font = FontId::proportional(10.);
            let left = if unit == Unit::Stars {
                axis(value as f32)
            } else {
                number((value * SCALE as f64).round() as i128, Unit::Ton, false)
            };
            ui.painter().text(
                pos2(s.r.left() + 14., y - 1.),
                Align2::LEFT_BOTTOM,
                left,
                font.clone(),
                grey,
            );
            ui.painter().text(
                pos2(s.r.right(), y - 1.),
                Align2::RIGHT_BOTTOM,
                usd(value, rate),
                font,
                grey,
            );
            continue;
        }
        for side in 0..if s.dual { 2 } else { 1 } {
            if s.dual && !v.active[side] {
                continue;
            }
            let value = if side == 0 {
                value
            } else {
                s.peaks[side] * i as f32 * step / peak
            };
            if side == 1 && s.peaks[side] * step / peak < 1. && (value - value.round()).abs() > 0.01
            {
                continue;
            }
            let (x, align) = if side == 0 {
                (s.r.left(), Align2::LEFT_BOTTOM)
            } else {
                (s.r.right(), Align2::RIGHT_BOTTOM)
            };
            ui.painter().text(
                pos2(x, y - 1.),
                align,
                axis(value + s.floor),
                FontId::proportional(10.),
                if s.dual { s.colors[side] } else { grey },
            );
        }
    }
    if s.n < 2 {
        return;
    }
    let step = caption_step(s.range.size() * (s.n - 1) as f32);
    // The captions span the full chart area including the one-pixel
    // insets on the plotted series. They follow timestamps, not bar centres.
    let width = s.r.width() + 2.;
    let font = FontId::proportional(10.);
    let caption_width = v.caption_width(ui);
    let offset = caption_width as usize / ((width / s.n as f32) as usize).max(1);
    let start = s.start + (offset % step + step - s.start % step) % step;
    let last = s.end.min(s.n - 2);
    let first = v.data.x[0];
    let span = v.data.x[s.n - 1].saturating_sub(first).max(1);
    for i in (start..=last).step_by(step) {
        let pct = v.data.x[i].saturating_sub(first) as f64 / span as f64;
        let at = (pct as f32 - s.range.a) / s.range.size() * width;
        let x = s.r.left() - 1. + at;
        let edge = at.min(width - at);
        let fade = (4. * edge / caption_width - 1.).clamp(0., 1.);
        if fade == 0. {
            continue;
        }
        let caption = date(v.data.x[i], if hour { Mode::Hour } else { Mode::Axis });
        ui.painter().text(
            pos2(x, s.r.bottom() + 14.),
            Align2::CENTER_CENTER,
            caption,
            font.clone(),
            grey.gamma_multiply(fade),
        );
    }
}

fn plot(
    ui: &mut egui::Ui,
    v: &mut View,
    kind: ChartSubject,
    area: Rect,
    zoom: bool,
) -> Option<Detail> {
    let bounds = Rect::from_min_max(area.min + vec2(0., 20.), area.max - vec2(0., 22.));
    if bounds.width() < 2. {
        return None;
    }
    let s = Series::new(v, kind, bounds, v.range);
    let hours = v.data.step() < 86_400_000;
    let r = ui.interact(
        area,
        ui.make_persistent_id("series"),
        Sense::click_and_drag(),
    );
    // RpMouseWidget tracks movement only while a button is down. Ordinary
    // hover must leave the selected sample in place on the way to its popup.
    let pressed = r.is_pointer_button_down_on() && ui.input(|i| i.pointer.any_pressed());
    let clicked = (r.clicked() || r.secondary_clicked()) && ui.input(|i| i.pointer.any_pressed());
    if (pressed || clicked || r.dragged())
        && let Some(at) = ui.input(|i| i.pointer.interact_pos())
    {
        let i = s.nearest(at.x);
        v.point = if (pressed || clicked) && v.point == Some(i) {
            None
        } else {
            Some(i)
        };
    }
    if !s.stacked && !s.percentages {
        rulers(ui, v, &s, hours, kind.currency());
    }
    s.paint(ui, v, false);
    if s.stacked || s.percentages {
        rulers(ui, v, &s, hours, kind.currency());
    }
    let k = v.point?;
    let x = s.x(k);
    let mut positive = false;
    let mut labels = vec![];
    if !s.bar {
        ui.painter().vline(
            x,
            bounds.y_range(),
            Stroke::new(1., color("boxTextFg").gamma_multiply(0.06)),
        );
    }
    for (i, line) in v.data.lines.iter().enumerate() {
        if !v.active[i] {
            continue;
        }
        let y = line.y[k];
        positive |= y > 0;
        if !s.bar && !s.percentages {
            ui.painter().circle(
                s.point(i, k, y),
                5.,
                color("windowBg"),
                Stroke::new(2., s.colors[i]),
            );
        }
        if let Some((unit, rate)) = kind.currency() {
            let (name, nanos) = match unit {
                Unit::Stars => (
                    tr(
                        "lng_channel_earn_chart_overriden_detail_credits",
                        "Вознаграждение в звёздах",
                    ),
                    i128::from(y) * SCALE,
                ),
                Unit::Ton => (
                    tr(
                        "lng_channel_earn_chart_overriden_detail_currency",
                        "Вознаграждение в TON",
                    ),
                    i128::from(y),
                ),
            };
            labels.push((name, number(nanos, unit, false), s.colors[i], Some(unit)));
            labels.push((
                tr(
                    "lng_channel_earn_chart_overriden_detail_usd",
                    "Вознаграждение в USD",
                ),
                usd(nanos as f64 / SCALE as f64, rate),
                s.colors[i],
                None,
            ));
        } else {
            labels.push((line.label.as_str(), y.to_string(), s.colors[i], None));
        }
    }
    let token = v
        .data
        .zoom
        .as_ref()
        .filter(|_| positive && zoom && kind.metric().is_some());
    let local = s.percentages && positive && zoom;
    let can_zoom = local || token.is_some();
    let w = labels
        .iter()
        .map(|(label, y, _, currency)| {
            ui.painter()
                .layout_no_wrap(
                    format!("{label}    {y}"),
                    FontId::proportional(12.),
                    Color32::WHITE,
                )
                .size()
                .x
                + 28.
                + if currency.is_some() { 15. } else { 0. }
        })
        .fold(
            if kind.currency().is_some() {
                228.
            } else {
                140.
            },
            f32::max,
        )
        .min(bounds.width());
    let height = 35. + 21. * labels.len() as f32;
    let pos = pos2(details_left(bounds, x, w), area.top() + 6.);
    let tip = Rect::from_min_size(pos, vec2(w, height));
    let details = can_zoom.then(|| {
        let response = ui
            .interact(tip, ui.make_persistent_id("point"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::PointingHand);
        response
    });
    ui.painter().rect_filled(
        tip.expand(2.).translate(vec2(0., 1.)),
        7.,
        color("shadowFg"),
    );
    ui.painter().rect_filled(tip, 6., color("boxBg"));
    let when = date(v.data.x[k], if hours { Mode::Moment } else { Mode::Full });
    single(
        ui,
        tip.min + vec2(12., 17.),
        w - 20. - if can_zoom { 10. } else { 0. },
        &when,
        semibold(12.),
        color("boxTextFg"),
    );
    if can_zoom {
        let p = tip.right_top() + vec2(-12., 17.);
        ui.painter().add(Shape::line(
            vec![p - vec2(2., 3.), p + vec2(1., 0.), p + vec2(-2., 3.)],
            Stroke::new(1.5, color("windowSubTextFg")),
        ));
    }
    for (i, (label, value, c, currency)) in labels.into_iter().enumerate() {
        let at = tip.min + vec2(12., 38. + 21. * i as f32);
        let number = ui.painter().text(
            pos2(tip.right() - 12., at.y),
            Align2::RIGHT_CENTER,
            value,
            semibold(12.),
            c,
        );
        if let Some(unit) = currency {
            currency_icon(ui, unit, number.left_center() - vec2(9., 1.), 14., c);
        }
        single(
            ui,
            at,
            number.left() - at.x - 6. - if currency.is_some() { 16. } else { 0. },
            label,
            FontId::proportional(12.),
            color("boxTextFg"),
        );
    }
    details.filter(|r| r.clicked()).and_then(|_| {
        if local {
            Some(Detail::Day(k))
        } else {
            token.map(|t| Detail::Remote(t.clone(), v.data.x[k]))
        }
    })
}

fn details_left(bounds: Rect, x: f32, width: f32) -> f32 {
    // ChartWidget::setupDetails falls back to the left edge when neither
    // side of the selected sample can fit both the popup and its shadow.
    let margin = 6.;
    let left = if x - width - margin * 3. >= bounds.left() {
        x - width - 2. * margin
    } else if x + width + 3. * margin > bounds.right() {
        bounds.left() + margin - 1.
    } else {
        x + margin - 1.
    };
    left.floor()
        .clamp(bounds.left(), (bounds.right() - width).max(bounds.left()))
}

// The percentage scale is the space between the two handles at full width.
// The dimmed regions recenter on a click and do not act as resize handles.
struct Track(Rect);
impl Track {
    const SIDE: f32 = 10.;
    fn width(&self) -> f32 {
        self.0.width() - Self::SIDE * 2.
    }
    fn sides(&self, range: Range) -> (f32, f32) {
        (
            self.0.left() + self.width() * range.a,
            self.0.left() + self.width() * range.b + Self::SIDE * 2.,
        )
    }
    fn target(&self, x: f32, range: Range) -> Option<Handle> {
        let (a, b) = self.sides(range);
        if x < a || x > b {
            return None;
        }
        Some(if x <= a + Self::SIDE {
            Handle::Start
        } else if x >= b - Self::SIDE {
            Handle::End
        } else {
            Handle::Move
        })
    }
    fn shift(&self, range: Range, handle: Handle, dx: f32) -> Range {
        range.resize(handle, dx / self.width(), 5. / self.width())
    }
}

fn navigator(ui: &mut egui::Ui, view: &mut View, kind: ChartSubject, r: Rect, pie: bool) {
    if r.width() < 35. {
        return;
    }
    let track = Track(r);
    let now = ui.input(|i| i.time);
    let cursor = ui.input(|i| i.pointer.interact_pos());
    let response = ui.interact(r, ui.make_persistent_id("range"), Sense::click_and_drag());
    if let Some((begin, from, to)) = view.slide {
        let duration = crate::ui::power::interface_duration(ui.ctx(), 0.15);
        let t = if duration <= 0. {
            1.
        } else {
            ((now - begin) as f32 / duration).clamp(0., 1.)
        };
        let progress = 0.5 - 0.5 * (t * std::f32::consts::PI).cos();
        view.range = Range {
            a: egui::lerp(from.a..=to.a, progress),
            b: egui::lerp(from.b..=to.b, progress),
        };
        if t >= 1. {
            view.slide = None;
        }
        ui.ctx().request_repaint();
    } else if let Some(p) = cursor {
        if (response.hovered() || response.dragged())
            && let Some(handle) = view
                .grab
                .map(|g| g.0)
                .or_else(|| track.target(p.x, view.range))
        {
            ui.ctx().set_cursor_icon(match handle {
                Handle::Move => CursorIcon::Grab,
                _ => CursorIcon::ResizeHorizontal,
            });
        }
        if response.drag_started() {
            let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
            view.grab = track
                .target(from.x, view.range)
                .map(|handle| (handle, view.range));
        }
        if response.dragged()
            && let Some((handle, original)) = view.grab
        {
            let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
            view.range = track.shift(original, handle, p.x - from.x);
            view.point = None;
            ui.ctx().request_repaint();
        } else if (response.clicked() || response.secondary_clicked())
            && track.target(p.x, view.range).is_none()
        {
            let (a, b) = track.sides(view.range);
            let to = track.shift(view.range, Handle::Move, p.x - (a + b) * 0.5);
            view.slide = Some((now, view.range, to));
            view.point = None;
            ui.ctx().request_repaint();
        }
    }
    if !response.dragged() {
        view.grab = None;
    }
    if pie {
        stack::bands(ui, view, r.shrink2(vec2(0., 1.)));
    } else {
        Series::new(view, kind, r.shrink2(vec2(0., 1.)), Range::FULL).paint(ui, view, true);
    }
    let active = color("statisticsChartActive");
    let bg = color("statisticsChartInactive");
    let (a, b) = track.sides(view.range);
    let radius = CornerRadius {
        nw: 6,
        sw: 6,
        ne: 0,
        se: 0,
    };
    let end = CornerRadius {
        nw: 0,
        sw: 0,
        ne: 6,
        se: 6,
    };
    for (x0, x1, side, rounding) in [(r.left(), a, a, radius), (b, r.right(), b - 10., end)] {
        ui.painter().rect_filled(
            Rect::from_min_max(pos2(x0, r.top()), pos2(x1, r.bottom())),
            rounding,
            bg,
        );
        ui.painter().rect_filled(
            Rect::from_min_size(pos2(side, r.top()), vec2(10., 42.)),
            rounding,
            active,
        );
        ui.painter().vline(
            side + 5.,
            r.center().y - 5.0..=r.center().y + 5.,
            Stroke::new(2., Color32::WHITE),
        );
    }
    for y in [r.top() + 0.5, r.bottom() - 0.5] {
        ui.painter()
            .hline(a + 5.0..=b - 5., y, Stroke::new(1., active));
    }
}

// st::statisticsChartFlatCheckboxMargins surrounds both the label and
// the painted pill. Adjacent hit areas touch even though the pills don't.
fn filter_layout(ui: &egui::Ui, data: &Chart, mut place: impl FnMut(usize, Rect)) -> f32 {
    if data.lines.len() < 2 {
        return 14.;
    }
    let width = (ui.available_width() - 40.).max(1.);
    let start = ui.cursor().min + vec2(20., 12.);
    let mut origin = start;
    for (i, line) in data.lines.iter().enumerate() {
        let text = ui.painter().layout_no_wrap(
            line.label.clone(),
            FontId::proportional(12.),
            ink(line.color.as_deref(), i),
        );
        let size = (text.size().x.ceil() + 46.).min(width);
        if origin.x > start.x && origin.x + size > start.x + width {
            origin.x = start.x;
            origin.y += 33.;
        }
        place(i, Rect::from_min_size(origin, vec2(size, 33.)));
        origin.x += size;
    }
    origin.y - start.y + 55.
}

fn shake_offset(progress: f32) -> f32 {
    let stops = [0., 4., -4., 4., -4., 4., 0.];
    let step = progress.clamp(0., 1.) * 6.;
    let index = (step as usize).min(stops.len() - 2);
    egui::lerp(stops[index]..=stops[index + 1], step - index as f32).round()
}

fn filters(ui: &mut egui::Ui, v: &mut View) {
    let mut toggle = None;
    let duration = crate::ui::power::interface_duration(ui.ctx(), 0.3);
    let now = ui.input(|input| input.time);
    let height = filter_layout(ui, &v.data, |i, outer| {
        if !ui.is_rect_visible(outer) {
            return;
        }
        let line = &v.data.lines[i];
        let c = ink(line.color.as_deref(), i);
        let id = ui.make_persistent_id(("line", i));
        let shake = id.with("shake");
        let response = ui
            .interact(outer, id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let shift = ui.data_mut(|data| {
            let Some(t) = data.get_temp::<f64>(shake) else {
                return 0.;
            };
            if duration <= 0. || now - t >= f64::from(duration) {
                data.remove::<f64>(shake);
                return 0.;
            }
            shake_offset((now - t) as f32 / duration)
        });
        if ui.data(|data| data.get_temp::<f64>(shake).is_some()) {
            ui.ctx().request_repaint();
        }
        let target = Rect::from_min_max(
            outer.min + vec2(4. + shift, 3.),
            outer.max + vec2(shift - 4., -5.),
        );
        let t = ui
            .ctx()
            .animate_bool_with_time(id.with("on"), v.active[i], duration);
        let check = (t * 2.).min(1.);
        let fg = c.lerp_to_gamma(color("premiumButtonFg"), check);
        ui.painter()
            .rect_filled(target, 13., color("boxBg").lerp_to_gamma(c, check));
        ui.painter()
            .rect_stroke(target, 13., Stroke::new(2., c), StrokeKind::Middle);
        if check > 0. {
            let p = target.left_center() + vec2(16., 0.);
            ui.painter().add(Shape::line(
                vec![p + vec2(-5., 0.), p + vec2(-1., 4.), p + vec2(6., -4.)],
                Stroke::new(2., color("premiumButtonFg").gamma_multiply(check)),
            ));
        }
        let x = egui::lerp(19. ..=27., t);
        single(
            ui,
            target.left_center() + vec2(x, 0.),
            (target.width() - x - 5.).max(1.),
            &line.label,
            FontId::proportional(12.),
            fg,
        );
        if response.clicked() {
            toggle = Some((i, shake));
        }
    });
    if let Some((i, shake)) = toggle {
        if !v.toggle(i) && duration > 0. {
            ui.data_mut(|data| {
                if data.get_temp::<f64>(shake).is_none() {
                    data.insert_temp(shake, now);
                }
            });
        }
        ui.ctx().request_repaint();
    }
    item(ui, height);
}

#[cfg(test)]
mod interaction;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn statistics_filter_cannot_hide_last_line_or_change_original_zoom() {
        let raw = r##"{"columns":[["x",0,1,2,3,4,5],["y0",1,2,3,9,5,6],["y1",1,0,0,0,2,0]],"colors":{"y0":"BLUE#327fe5","y1":"ORANGE#f28c39"},"subchart":{"show":true,"defaultZoom":[2,5]},"names":{"y0":"Просмотры","y1":"Поделились"}}"##;
        let data = Arc::new(Chart::parse(raw, Some("zoom".into())).unwrap());
        let mut p = Panel::new(Kind::Activity, data.clone());
        assert_eq!(p.overview.range.limits(5), (2, 5));
        assert!(p.overview.toggle(1));
        assert!(!p.overview.toggle(0));
        p.zoom(data.clone(), data.x[2]);
        assert_eq!(p.overview.active, [true, false]);
        assert_eq!(p.detail.as_ref().unwrap().1.active, [true, true]);
        assert_eq!(data.lines[0].y[3], 9);
        assert_eq!(data.lines[1].label, "Поделились");
    }
    #[test]
    fn statistics_scrubbing_clamps_left_right_and_preserves_span() {
        let view = Range::FULL.resize(Handle::Start, 0.46, 0.1);
        assert_eq!(view.limits(5), (3, 5));
        let clamped = view.resize(Handle::End, -2., 0.1);
        assert!((clamped.size() - 0.1).abs() < 0.001);
        let moved = view.resize(Handle::Move, -3., 0.1);
        assert_eq!(moved.a, 0.);
        assert!((moved.size() - view.size()).abs() < 0.001);
        assert_eq!(view.resize(Handle::Move, 3., 0.1), view);
    }
    #[test]
    fn navigator_uses_inner_width_and_keeps_outside_clicks_distinct() {
        let track = Track(Rect::from_min_size(pos2(304., 389.), vec2(352., 42.)));
        assert_eq!(track.target(650., Range::FULL), Some(Handle::End));
        let view = track.shift(Range::FULL, Handle::End, 390. - 650.);
        assert_eq!(view.limits(320), (0, 69));
        let (a, b) = track.sides(view);
        assert_eq!(a, 304.);
        assert!((b - 396.).abs() < 0.001);
        assert_eq!(track.target(426., view), None);
        assert_eq!(track.target(380., view), Some(Handle::Move));
        let small = track.shift(view, Handle::Start, 80.);
        assert!((small.size() * track.width() - 5.).abs() < 0.001);
        assert_eq!(details_left(track.0, 435., 228.), 309.);
    }
    #[test]
    fn statistics_reject_mismatched_or_corrupt_columns() {
        for s in [
            r#"{}"#,
            r#"{"columns":[["x",0,1],["y",1]]}"#,
            r#"{"columns":[["x"],["y"]]}"#,
            r#"{"columns":[["x",4,4],["y",9,5]]}"#,
            r#"{"columns":[["x",0],["y",null]]}"#,
        ] {
            assert!(Chart::parse(s, None).is_none(), "{s}");
        }
    }
}
