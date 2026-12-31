//! iv_editor_math_box.cpp, iv_editor_button_box.cpp and iv_editor_session.cpp.
//! The editor owns its dialogs. In particular, closing the parent history
//! cannot redirect a link edit, attachment or scheduled publication.
use super::*;
use crate::{
    telegram::settings_security::labels::tr,
    ui::{
        calls::join, channel_settings::modal_footer_button, chats::field::dialogs as links,
        controls as widgets, scroll,
    },
};
mod generate;

pub(super) enum Dialog {
    Discard,
    Premium(Options),
    Link(links::Link),
    Formula {
        value: String,
        standalone: bool,
        edit: bool,
        entry: Entry,
    },
    Button(ButtonDraft),
    Generate {
        preview: Option<Page>,
        input: generate::Prompt,
    },
}

#[derive(Default)]
pub(super) struct Entry {
    focus: Option<usize>,
    error: Option<usize>,
}
impl Entry {
    fn initial() -> Self {
        Self {
            focus: Some(0),
            error: None,
        }
    }
    fn error(&mut self, n: usize) {
        self.focus = Some(n);
        self.error = Some(n);
    }
    fn field(
        &mut self,
        ui: &mut Ui,
        n: usize,
        at: Pos2,
        width: f32,
        title: &str,
        s: &mut String,
    ) -> bool {
        let id = ui.scope_id().with(("entry", n));
        let r = Rect::from_min_size(at + vec2(0., 10.), vec2(width, 31.));
        // During a radio click the pointer is outside the destination
        // input. Apply its requested focus after egui's click-away pass.
        if !ui.is_sizing_pass() && self.focus == Some(n) && !ui.input(|i| i.pointer.any_click()) {
            self.focus = None;
            ui.memory_mut(|m| m.request_focus(id));
            let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            state.clear_undoer();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::select_all_str(s)));
            state.store(ui.ctx(), id);
        }
        let mut line = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(r)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let hit = egui::TextEdit::singleline(s)
            .id(id)
            .margin(egui::Margin::ZERO)
            .frame(egui::Frame::NONE)
            .font(FontId::proportional(14.))
            .text_color(color("windowFg"))
            .desired_width(width)
            .show(&mut line)
            .response;
        if self.error == Some(n) && hit.changed() {
            self.error = None;
        }
        let focused = hit.has_focus();
        let float = focused || !s.is_empty();
        let ink = if self.error == Some(n) {
            color("boxTextFgError")
        } else if focused {
            color("windowActiveTextFg")
        } else {
            color("windowSubTextFg")
        };
        ui.painter().text(
            if float { at } else { r.left_center() },
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(if float { 13. } else { 14. }),
            ink,
        );
        ui.painter().hline(
            r.x_range(),
            r.bottom(),
            if focused || self.error == Some(n) {
                (2., ink)
            } else {
                (1., color("inputBorderFg"))
            },
        );
        hit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
    }
}

pub(super) fn button_color(i: usize) -> Color32 {
    color(match i {
        1 => "windowActiveTextFg",
        2 => "boxTextFgGood",
        3 => "boxTextFgError",
        _ => "windowFg",
    })
}
fn check(ui: &Ui, center: Pos2, title: &str, value: &mut bool) {
    let r = Rect::from_center_size(center + vec2(125., 0.), vec2(272., 30.));
    let hit = ui
        .interact(r, ui.scope_id().with(title), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.clicked() {
        *value = !*value;
    }
    widgets::check_with_id(
        ui,
        hit.id.with("active"),
        Rect::from_center_size(center, Vec2::splat(22.)),
        *value,
        hit.hovered(),
    );
    ui.painter().text(
        center + vec2(23., 0.),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(14.),
        color("windowFg"),
    );
}
#[derive(Default)]
struct PickUser {
    query: String,
    focus: bool,
    selection: crate::ui::multi_select::Selection,
}
impl PickUser {
    fn show(&mut self, root: &Ui, app: &mut App) -> Option<Option<(i64, String)>> {
        use crate::ui::call_log::{avatar, contacts::search_matches};
        let mut result = None;
        let modal = join::dialog(root, "article-person").show(root.ctx(), |ui| {
            let h = (root.available_height() - 20.).clamp(180., 579.);
            let (r, _) = ui.allocate_exact_size(vec2(364., h), Sense::hover());
            join::heading(
                ui,
                r,
                tr("lng_formatting_button_choose_user", "Выбрать пользователя"),
            );
            let input = Rect::from_min_size(r.min + vec2(0., 48.), vec2(r.width(), 44.));
            let (height, _, changed) =
                self.selection
                    .show(ui, app, input, &[], &mut self.query, &mut self.focus);
            let term = self.query.trim().to_lowercase();
            let view = Rect::from_min_max(input.min + vec2(0., height), r.max - vec2(0., 54.));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(view));
            let mut area =
                scroll::vertical(&child, "article-contacts", false).auto_shrink([false; 2]);
            if changed {
                area = area.vertical_scroll_offset(0.);
            }
            let out = area.show(&mut child, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let mut count = 0;
                for p in &app.directory.peers {
                    let grammers_client::peer::Peer::User(u) = p else {
                        continue;
                    };
                    if !crate::ui::call_log::contacts::eligible(u, app.account.id) {
                        continue;
                    }
                    let Some(id) = p.id().bot_api_dialog_id() else {
                        continue;
                    };
                    let name = u.full_name();
                    let handle = u.username().unwrap_or_default();
                    if !search_matches(&name.to_lowercase(), &handle.to_lowercase(), &term) {
                        continue;
                    }
                    let (row, hit) =
                        ui.allocate_exact_size(vec2(view.width(), 56.), Sense::click());
                    let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if hit.clicked() || count == 0 && ui.input(|i| i.key_pressed(Key::Enter)) {
                        result = Some(Some((id, name.clone())));
                    }
                    count += 1;
                    if !ui.is_rect_visible(row) {
                        continue;
                    }
                    if hit.hovered() {
                        ui.painter().rect_filled(row, 0., color("windowBgOver"));
                    }
                    avatar(ui, app, row.left_center() + vec2(43., 0.), id, &name, 42.);
                    let paint = ui.painter().with_clip_rect(row.shrink(8.));
                    let status = if handle.is_empty() {
                        None
                    } else {
                        Some(format!("@{handle}"))
                    };
                    paint.text(
                        row.min + vec2(76., if status.is_some() { 18. } else { 28. }),
                        Align2::LEFT_CENTER,
                        &name,
                        semibold(13.),
                        color("windowFg"),
                    );
                    if let Some(status) = status {
                        paint.text(
                            row.min + vec2(76., 38.),
                            Align2::LEFT_CENTER,
                            status,
                            FontId::proportional(13.),
                            color("windowSubTextFg"),
                        );
                    }
                }
                if count == 0 {
                    if app.directory.pending.is_some() {
                        ui.put(
                            Rect::from_center_size(view.center(), Vec2::splat(32.)),
                            egui::Spinner::new(),
                        );
                    } else {
                        ui.painter().text(
                            view.center(),
                            Align2::CENTER_CENTER,
                            app.directory
                                .error
                                .as_deref()
                                .unwrap_or(if term.is_empty() {
                                    "Нет контактов"
                                } else {
                                    "Ничего не найдено"
                                }),
                            FontId::proportional(13.),
                            color("windowSubTextFg"),
                        );
                    }
                }
            });
            scroll::overlay(ui, &out, scroll::Kind::Dialogs);
            let bar = Rect::from_min_max(r.left_bottom() - vec2(0., 54.), r.max);
            if modal_footer_button(ui, bar, r.right() - 10., "Отмена", true).0 {
                result = Some(None);
            }
        });
        if modal.should_close() {
            if self.query.is_empty() {
                return Some(None);
            }
            self.query.clear();
            self.focus = true;
        }
        result
    }
}

#[derive(Default)]
pub(super) struct ButtonDraft {
    label: String,
    action: usize,
    color: usize,
    url: String,
    copy: String,
    user: Option<(i64, String)>,
    row: bool,
    edit: bool,
    entry: Entry,
    picker: Option<PickUser>,
}
impl ButtonDraft {
    fn new(label: String, existing: Option<Button>, row: bool) -> Self {
        let mut b = Self {
            label,
            row,
            edit: existing.is_some(),
            entry: Entry::initial(),
            ..Default::default()
        };
        if let Some(value) = existing {
            b.color = value.color;
            match value.dest {
                Destination::Url(s) => b.url = s,
                Destination::Copy(s) => {
                    b.action = 1;
                    b.copy = s;
                }
                Destination::User(id) => {
                    b.action = 2;
                    b.user = Some((id, String::new()));
                }
            }
        }
        b
    }
    fn value(&self) -> Result<(String, Button), usize> {
        let label = self.label.replace(['\r', '\n'], " ").trim().to_string();
        if label.is_empty() {
            return Err(0);
        }
        let dest = match self.action {
            0 => Destination::Url(links::validated_link(&self.url).ok_or(1usize)?),
            1 if !self.copy.trim().is_empty() => Destination::Copy(self.copy.trim().to_owned()),
            2 => Destination::User(self.user.as_ref().ok_or(2usize)?.0),
            _ => return Err(1),
        };
        Ok((
            label,
            Button {
                color: self.color,
                dest,
            },
        ))
    }
    fn pick(&mut self, app: &mut App) {
        crate::ui::directory::refresh_contacts(app);
        self.picker = Some(PickUser {
            focus: true,
            ..Default::default()
        });
    }
    fn show(&mut self, root: &Ui, app: &mut App, doc: &mut Document) -> bool {
        if let Some(picker) = &mut self.picker {
            if let Some(out) = picker.show(root, app) {
                self.picker = None;
                if let Some(u) = out {
                    self.action = 2;
                    self.user = Some(u);
                }
            }
            return false;
        }
        let mut close = false;
        let modal = join::dialog(root, "article-button").show(root.ctx(), |ui| {
            let dy = if self.edit { 42. } else { 0. };
            let (r, _) = ui.allocate_exact_size(vec2(320., 418. - dy), Sense::hover());
            join::heading(
                ui,
                r,
                if self.edit {
                    tr("lng_formatting_button_edit_title", "Изменить кнопку")
                } else {
                    tr("lng_formatting_button_create_title", "Новая кнопка")
                },
            );
            let mut enter = self.entry.field(
                ui,
                0,
                r.min + vec2(22., 64.),
                276.,
                tr("lng_formatting_button_text", "Текст кнопки"),
                &mut self.label,
            );
            if !self.edit {
                check(
                    ui,
                    r.min + vec2(33., 141.),
                    tr("lng_formatting_button_separate_line", "Ряд кнопок"),
                    &mut self.row,
                );
            }
            let at = r.min - vec2(0., dy);
            for (i, label) in ["Серая", "Голубая", "Зелёная", "Красная"]
                .iter()
                .enumerate()
            {
                let rect =
                    Rect::from_center_size(at + vec2(54. + 70. * i as f32, 179.), vec2(62., 27.));
                let hit = ui
                    .interact(
                        rect.expand(3.),
                        ui.scope_id().with(("color", i)),
                        Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if hit.clicked() {
                    self.color = i;
                }
                let ink = button_color(i);
                ui.painter().rect_filled(
                    rect,
                    5.,
                    ink.linear_multiply(if hit.hovered() { 0.22 } else { 0.14 }),
                );
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    *label,
                    semibold(12.),
                    ink,
                );
                if i == self.color {
                    ui.painter().rect_stroke(
                        rect.expand(3.),
                        8.,
                        Stroke::new(2., color("activeLineFg")),
                        egui::StrokeKind::Middle,
                    );
                }
            }
            for (i, label) in ["Ссылка", "Копирование", "Упоминание"].iter().enumerate()
            {
                let c = at + vec2(33., 218. + 32. * i as f32);
                let id = ui.scope_id().with(("dest", i));
                let hit = ui
                    .interact(
                        Rect::from_center_size(c + vec2(126., 0.), vec2(274., 32.)),
                        id,
                        Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if hit.clicked() {
                    if i == 2 {
                        self.pick(app);
                    } else {
                        self.action = i;
                        self.entry.focus = Some(1);
                        self.entry.error = None;
                        ui.ctx().request_repaint();
                    }
                }
                widgets::paint_radio(ui, id, c, self.action == i);
                ui.painter().text(
                    c + vec2(23., 0.),
                    Align2::LEFT_CENTER,
                    *label,
                    FontId::proportional(14.),
                    color("windowFg"),
                );
            }
            if self.action == 2 {
                if let Some((id, name)) = &mut self.user {
                    if name.is_empty() {
                        *name = app
                            .directory
                            .peers
                            .iter()
                            .find(|p| p.id().bot_api_dialog_id() == Some(*id))
                            .and_then(|p| p.name().map(str::to_owned))
                            .or_else(|| {
                                app.chats
                                    .iter()
                                    .find(|c| c.id == *id)
                                    .map(|c| c.title.clone())
                            })
                            .unwrap_or_else(|| id.to_string());
                    }
                    let rr = Rect::from_min_size(at + vec2(0., 300.), vec2(320., 55.));
                    let hit = ui
                        .interact(rr, ui.scope_id().with("user"), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if hit.hovered() {
                        ui.painter().rect_filled(rr, 0., color("windowBgOver"));
                    }
                    crate::ui::call_log::avatar(
                        ui,
                        app,
                        rr.left_center() + vec2(43., 0.),
                        *id,
                        name,
                        42.,
                    );
                    ui.painter().text(
                        rr.left_center() + vec2(76., 0.),
                        Align2::LEFT_CENTER,
                        name.as_str(),
                        semibold(13.),
                        color("windowFg"),
                    );
                    if hit.clicked() {
                        self.pick(app);
                    }
                }
            } else {
                let (title, field) = if self.action == 0 {
                    ("URL-адрес", &mut self.url)
                } else {
                    ("Копируемый текст", &mut self.copy)
                };
                enter |= self
                    .entry
                    .field(ui, 1, at + vec2(22., 312.), 276., title, field);
            }
            let (save, cancel) = join::footer(ui, r, "Сохранить", true);
            if cancel {
                close = true;
            } else if save || enter {
                match self.value() {
                    Ok((label, b)) => {
                        let f = doc.caret.field;
                        if matches!(doc.block().kind, D::Buttons(_)) && self.edit {
                            doc.change();
                            let block = &mut doc.page.blocks[doc.caret.block];
                            if let D::Buttons(values) = &mut block.kind {
                                values[f] = b;
                                block.fields[f] = Field::plain(label);
                            }
                        } else if self.row {
                            doc.add(Block {
                                kind: D::Buttons(vec![b]),
                                fields: vec![Field::plain(label)],
                            });
                        } else {
                            doc.insert(&label, Some(Format::Button(b)));
                        }
                        close = true;
                    }
                    Err(2) => self.pick(app),
                    Err(n) => {
                        self.entry.error(n);
                        ui.ctx().request_repaint();
                    }
                }
            }
        });
        close || modal.should_close()
    }
}

fn active_span(doc: &mut Document, kind: fn(&Format) -> bool) -> Option<Format> {
    let range = &doc.caret.range;
    let found = doc
        .field()
        .spans
        .iter()
        .find(|s| kind(&s.format) && s.range.start <= range.start && s.range.end >= range.end)?
        .clone();
    doc.caret.range = found.range;
    Some(found.format)
}
fn save_math(doc: &mut Document, value: &str, standalone: bool) -> bool {
    let value = value.trim().replace(['\r', '\n'], " ");
    if value.is_empty() {
        return false;
    }
    if matches!(doc.block().kind, D::Math) {
        doc.change();
        let mut field = Field::plain(value);
        if !standalone {
            doc.page.blocks[doc.caret.block].kind = D::Text;
            field.format(0..field.len(), Format::Math, true);
        }
        let n = field.len();
        *doc.field_mut() = field;
        doc.move_to(doc.caret.block, 0, n);
    } else if standalone {
        if !doc.caret.range.is_empty() {
            doc.insert("", None);
        }
        doc.add(Block {
            kind: D::Math,
            fields: vec![Field::plain(value)],
        });
    } else {
        doc.insert(&value, Some(Format::Math));
    }
    true
}
fn equation(
    root: &Ui,
    doc: &mut Document,
    value: &mut String,
    standalone: &mut bool,
    edit: bool,
    entry: &mut Entry,
) -> bool {
    let mut close = false;
    let modal = join::dialog(root, "article-math").show(root.ctx(), |ui| {
        let can_split = matches!(
            doc.block().kind,
            D::Text | D::Heading(_) | D::Footer | D::Math | D::Quote { .. }
        );
        let diff = if can_split { 0. } else { 42. };
        let (r, _) = ui.allocate_exact_size(vec2(320., 325. - diff), Sense::hover());
        join::heading(
            ui,
            r,
            if edit {
                tr("lng_formatting_math_edit_title", "Изменить формулу")
            } else {
                tr("lng_formatting_math_create_title", "Новая формула")
            },
        );
        let enter = entry.field(ui, 0, r.min + vec2(22., 65.), 276., "LaTeX", value);
        if can_split {
            check(
                ui,
                r.min + vec2(33., 139.),
                tr("lng_formatting_math_separate_line", "На отдельной строке"),
                standalone,
            );
        }
        let at = r.min - vec2(0., diff);
        ui.painter().text(
            at + vec2(22., 174.),
            Align2::LEFT_CENTER,
            tr("lng_formatting_math_result_label", "Вид в тексте"),
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
        let rect = Rect::from_min_size(at + vec2(22., 189.), vec2(276., 72.));
        ui.painter().rect_filled(rect, 8., color("windowBgOver"));
        let (sample, tint) = if value.trim().is_empty() {
            ("x^n+y^n=z^n", color("windowSubTextFg"))
        } else {
            (value.as_str(), color("windowFg"))
        };
        math::draw(ui, rect.shrink(10.), sample, tint);
        let (save, cancel) = join::footer(ui, r, "Сохранить", true);
        if cancel {
            close = true;
        } else if save || enter {
            close = save_math(doc, value, can_split && *standalone);
            if !close {
                entry.error(0);
                ui.ctx().request_repaint();
            }
        }
    });
    close || modal.should_close()
}

impl Editor {
    pub(super) fn link(&mut self) {
        let existing = match active_span(&mut self.doc, |f| matches!(f, Format::Link(_))) {
            Some(Format::Link(url)) => Some(url),
            _ => None,
        };
        self.dialog = Some(Dialog::Link(links::Link::new(
            self.doc.selected().into(),
            existing,
        )));
    }
    pub(super) fn formula(&mut self) {
        let display = matches!(self.doc.block().kind, D::Math);
        let edit = display || active_span(&mut self.doc, |f| *f == Format::Math).is_some();
        let value = if display {
            self.doc.field().text.clone()
        } else {
            self.doc.selected().to_string()
        };
        let standalone = display || self.doc.block().empty();
        self.dialog = Some(Dialog::Formula {
            value,
            standalone,
            edit,
            entry: Entry::initial(),
        });
    }
    pub(super) fn button(&mut self) {
        let (label, button, row) = if let D::Buttons(items) = &self.doc.block().kind {
            (
                self.doc.field().text.clone(),
                items.get(self.doc.caret.field).cloned(),
                true,
            )
        } else {
            let button = match active_span(&mut self.doc, |f| matches!(f, Format::Button(_))) {
                Some(Format::Button(b)) => Some(b),
                _ => None,
            };
            (self.doc.selected().to_owned(), button, false)
        };
        self.dialog = Some(Dialog::Button(ButtonDraft::new(label, button, row)));
    }
    pub(super) fn generate(&mut self) {
        self.dialog = Some(Dialog::Generate {
            input: generate::Prompt::new(),
            preview: None,
        });
    }
    pub(super) fn dialogs(&mut self, ui: &Ui, app: &mut App) {
        if let Some(mut when) = self.when.take() {
            match when.show(ui, app) {
                schedule::Decision::Stay => self.when = Some(when),
                schedule::Decision::Cancel => self.doc.focus = true,
                schedule::Decision::Send(opts) => self.submit(app, opts, false),
            }
            return;
        }
        if let Some(mut map) = self.map.take() {
            match geo::show(ui, app, &mut map) {
                geo::Outcome::Open => self.map = Some(map),
                geo::Outcome::Close => self.doc.focus = true,
                geo::Outcome::Pick(point, address) => self.doc.add(Block {
                    kind: D::Map(point),
                    fields: vec![Field::plain(address.unwrap_or_default())],
                }),
            }
            return;
        }
        let Some(mut d) = self.dialog.take() else {
            return;
        };
        let done = match &mut d {
            Dialog::Discard => {
                let mut cancel = false;
                let modal=join::dialog(ui,"article-discard").show(ui.ctx(),|ui|{
                    let(r,_)=ui.allocate_exact_size(vec2(320.,156.),Sense::hover());
                    let message=tr("lng_iv_editor_discard_draft_sure","Вы уверены, что хотите удалить это сообщение? Это действие нельзя отменить.");
                    let galley=ui.painter().layout(message.to_owned(),FontId::proportional(14.),color("windowFg"),272.);
                    ui.painter().galley(r.min+vec2(24.,19.),galley,color("windowFg"));
                    let bar=Rect::from_min_max(r.left_bottom()-vec2(0.,54.),r.max);
                    let (yes,left)=crate::ui::channel_settings::footer_response(ui,bar,r.right()-10.,tr("lng_record_lock_discard","Удалить"),true,true);
                    cancel=modal_footer_button(ui,bar,left-6.,"Отмена",true).0;
                    if yes.clicked(){self.source.clear_unchanged(app);self.end=Some(End::Discard);cancel=true;}
                });
                cancel || modal.should_close()
            }
            Dialog::Premium(opts) => {
                let mut cancel = false;
                let modal=join::dialog(ui,"article-premium").show(ui.ctx(),|ui|{
                    let(r,_)=ui.allocate_exact_size(vec2(364.,243.),Sense::hover());
                    join::heading(ui,r,tr("lng_article_premium_choice_title","Убрать форматирование"));
                    let desc=tr("lng_article_premium_choice_about","В сообщении используется расширенное форматирование, для которого требуется {link}.").replace("{link}","Telegram Premium");
                    let galley=ui.painter().layout(desc,FontId::proportional(14.),color("windowFg"),316.);
                    ui.painter().galley(r.min+vec2(24.,50.),galley,color("windowFg"));
                    let plain=if self.source.edit.is_none(){tr("lng_article_premium_choice_plain","Отправить без форматирования")}
                        else{tr("lng_article_premium_choice_plain_save","Сохранить без форматирования")};
                    for (i,text) in [tr("lng_posts_subscribe","Оформить подписку"),plain,"Отмена"].into_iter().enumerate(){
                        let bar=Rect::from_min_size(r.min+vec2(0.,111.+42.*i as f32),vec2(364.,42.));
                        if modal_footer_button(ui,bar,r.right()-10.,text,true).0{
                            cancel=true;
                            if i==1{self.submit(app,*opts,true);}
                            else if i==0{
                                app.open_settings(crate::ui::SettingsPage::Premium);
                                ui.ctx().send_viewport_cmd_to(egui::ViewportId::ROOT,egui::ViewportCommand::Focus);
                            }
                        }
                    }
                });
                cancel || modal.should_close()
            }
            Dialog::Link(link) => match link.show(ui) {
                links::Decision::Pending => false,
                links::Decision::Apply(
                    Some(text),
                    crate::text::entities::EntityKind::TextUrl { url },
                ) => {
                    self.doc.insert(&text, Some(Format::Link(url)));
                    true
                }
                _ => true,
            },
            Dialog::Formula {
                value,
                standalone,
                edit,
                entry,
            } => equation(ui, &mut self.doc, value, standalone, *edit, entry),
            Dialog::Button(b) => b.show(ui, app, &mut self.doc),
            Dialog::Generate { preview, input } => input.show(ui, app, self, preview),
        };
        if done {
            if matches!(self.pending, Some((Pending::Generate, _))) {
                self.pending = None;
            }
            self.doc.focus = true;
        } else {
            self.dialog = Some(d);
        }
    }
}
