use super::{Align2, CardToken, FontId, Rect, Sense, color, egui, vec2};
use crate::telegram::{
    countries::CallingCode,
    store_settings::card::{Error, Input, Provider, Token},
};
use std::sync::mpsc;

#[derive(Default)]
pub(super) struct Form {
    input: Input,
    focus: bool,
    pub save: bool,
    pending: Option<mpsc::Receiver<Result<Token, Error>>>,
    error: Option<Error>,
}

impl Form {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn submit(&mut self, ctx: &egui::Context, provider: &Provider) {
        if self.busy() {
            return;
        }
        if let Err(e) = provider.validate(&self.input, Provider::now()) {
            self.error = Some(e);
            return;
        }
        self.error = None;
        let (tx, rx) = mpsc::channel();
        let input = std::mem::take(&mut self.input);
        let provider = provider.clone();
        let ctx = ctx.clone();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| Error::Network)
                .and_then(|rt| rt.block_on(provider.tokenize(input)));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    pub fn poll(&mut self) -> Option<CardToken> {
        let result = match self.pending.as_ref()?.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err(Error::Network),
        };
        self.pending = None;
        match result {
            Ok(t) => Some(CardToken {
                title: t.title,
                data: t.data,
            }),
            Err(e) => {
                self.error = Some(e);
                self.focus = false;
                None
            }
        }
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        p: &Provider,
        countries: &[CallingCode],
        height: f32,
    ) {
        egui::ScrollArea::vertical()
            .max_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(28, 0))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.add_enabled_ui(!self.busy(), |ui| {
                            let width = ui.available_width();
                            let mut changed = field(
                                ui,
                                &mut self.input.number,
                                Error::Number,
                                "Номер карты",
                                width,
                                self.error,
                                !self.focus,
                            );
                            self.focus = true;
                            ui.allocate_ui_with_layout(
                                vec2(width, 58.),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    let half = (width - 34.) / 2.;
                                    changed |= field(
                                        ui,
                                        &mut self.input.date,
                                        Error::Date,
                                        "ММ / ГГ",
                                        half,
                                        self.error,
                                        false,
                                    );
                                    ui.add_space(34.);
                                    changed |= field(
                                        ui,
                                        &mut self.input.cvc,
                                        Error::Cvc,
                                        "CVC",
                                        half,
                                        self.error,
                                        false,
                                    );
                                },
                            );
                            if p.name {
                                changed |= field(
                                    ui,
                                    &mut self.input.name,
                                    Error::Name,
                                    "Имя владельца карты",
                                    width,
                                    self.error,
                                    false,
                                );
                            }
                            if p.country {
                                ui.add_space(10.);
                                let current = countries
                                    .iter()
                                    .find(|c| c.iso == self.input.country)
                                    .map_or("Страна", |c| c.name.as_str());
                                egui::ComboBox::from_id_salt("billing-country")
                                    .width(width)
                                    .selected_text(current)
                                    .show_ui(ui, |ui| {
                                        for c in countries.iter().filter(|c| c.iso.len() == 2) {
                                            changed |= ui
                                                .selectable_value(
                                                    &mut self.input.country,
                                                    c.iso.clone(),
                                                    &c.name,
                                                )
                                                .changed();
                                        }
                                    });
                            }
                            if p.zip {
                                changed |= field(
                                    ui,
                                    &mut self.input.zip,
                                    Error::Zip,
                                    "Почтовый индекс",
                                    width,
                                    self.error,
                                    false,
                                );
                            }
                            if changed {
                                self.error = None
                            }
                            if p.save {
                                ui.add_space(18.);
                                let (rect, response) =
                                    ui.allocate_exact_size(vec2(width, 22.), Sense::click());
                                let response =
                                    response.on_hover_cursor(egui::CursorIcon::PointingHand);
                                if response.clicked() {
                                    self.save = !self.save;
                                }
                                crate::ui::controls::check(
                                    ui,
                                    Rect::from_min_size(rect.min, vec2(22., 22.)),
                                    self.save,
                                    response.hovered(),
                                );
                                ui.painter().text(
                                    rect.left_center() + vec2(32., 0.),
                                    Align2::LEFT_CENTER,
                                    "Сохранить информацию на будущее",
                                    FontId::proportional(13.),
                                    color("windowFg"),
                                );
                            }
                            if let Some(e) = self.error {
                                ui.add_space(14.);
                                ui.colored_label(color("attentionButtonFg"), e.text());
                            }
                        });
                    });
            });
    }
}

fn display(s: &str, kind: Error) -> String {
    match kind {
        Error::Date if s.len() > 2 => format!("{} / {}", &s[..2], &s[2..]),
        Error::Number => s.chars().enumerate().fold(String::new(), |mut a, (i, c)| {
            if i > 0 && i % 4 == 0 {
                a.push(' ')
            }
            a.push(c);
            a
        }),
        _ => s.to_owned(),
    }
}
fn field(
    ui: &mut egui::Ui,
    value: &mut String,
    kind: Error,
    label: &str,
    width: f32,
    error: Option<Error>,
    focus: bool,
) -> bool {
    use zeroize::Zeroizing;
    let (r, _) = ui.allocate_exact_size(vec2(width, 58.), Sense::hover());
    let id = ui.make_persistent_id(("new-card", label));
    let active = focus || ui.memory(|m| m.has_focus(id));
    let fg = color(if error == Some(kind) {
        "attentionButtonFg"
    } else if active {
        "windowActiveTextFg"
    } else {
        "windowSubTextFg"
    });
    if active || !value.is_empty() {
        ui.painter().text(
            r.min + vec2(0., 16.),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.),
            fg,
        );
    }
    let rect = Rect::from_min_size(r.min + vec2(0., 26.), vec2(width, 26.));
    let mut text = Zeroizing::new(display(value, kind));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.spacing_mut().interact_size.y = 22.;
    let mut output = egui::TextEdit::singleline(&mut *text)
        .id(id)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .font(FontId::proportional(14.))
        .password(kind == Error::Cvc)
        .char_limit(128)
        .hint_text(if active { "" } else { label })
        .desired_width(width)
        .show(&mut child);
    if focus {
        output.response.request_focus();
    }
    if output.response.changed() {
        use zeroize::Zeroize;
        value.zeroize();
        if matches!(kind, Error::Number | Error::Date | Error::Cvc) {
            // Validate the entire entry. Never silently turn an overlong paste into another card.
            value.extend(text.chars().filter(char::is_ascii_digit));
            if let Some(cursor) = output.cursor_range
                && cursor.primary.index == egui::text::CCursor::new(text.chars().count()).index
            {
                let end = if kind == Error::Number {
                    value.len() + value.len().saturating_sub(1) / 4
                } else if kind == Error::Date && value.len() > 2 {
                    value.len() + 3
                } else {
                    value.len()
                };
                output
                    .state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::one(
                        egui::text::CCursor::new(end),
                    )));
            }
        } else {
            value.push_str(&text);
        }
    }
    // Never keep card details in egui's undo buffers across frames or checkouts.
    output.state.clear_undoer();
    output.state.store(ui.ctx(), id);
    ui.painter().hline(
        r.x_range(),
        r.bottom() - 4.,
        egui::Stroke::new(
            if active { 2. } else { 1. },
            if active || error == Some(kind) {
                fg
            } else {
                color("boxDividerBg")
            },
        ),
    );
    output.response.changed()
}
