//! boxes/create_ai_box.cpp. The result is a rich page, never the prompt
//! itself. The user must explicitly insert it before it becomes a draft.
use super::*;
use crate::ui::translation::languages::LANGUAGES;

#[derive(Default)]
pub(in crate::ui::article) struct Prompt {
    value: String,
    focus: bool,
    emojify: bool,
    language: Option<String>,
    info: bool,
    language_search: Option<String>,
}
impl Prompt {
    pub(super) fn new() -> Self {
        Self {
            focus: true,
            ..Default::default()
        }
    }
    fn generate(&self, editor: &mut Editor, app: &mut App) {
        editor.request(
            app,
            Pending::Generate,
            article::Operation::Generate {
                prompt: self.value.clone(),
                emojify: self.emojify,
                language: self.language.clone(),
            },
        );
    }
    pub(super) fn show(
        &mut self,
        root: &Ui,
        app: &mut App,
        editor: &mut Editor,
        result: &mut Option<Page>,
    ) -> bool {
        if self.info {
            if about(root) {
                self.info = false;
            }
            return false;
        }
        if let Some(query) = &mut self.language_search {
            if let Some(choice) = language(root, query) {
                self.language_search = None;
                if let Some(lang) = choice {
                    self.language = Some(lang);
                    self.generate(editor, app);
                }
            }
            return false;
        }
        let pending = editor.pending.is_some();
        let mut close = false;
        let modal = join::dialog(root, "article-create-ai")
            .frame(
                egui::Frame::NONE
                    .fill(color("boxDividerBg"))
                    .corner_radius(6.),
            )
            .show(root.ctx(), |ui| {
                let max = app.article_limits.prompt;
                let len = self.value.encode_utf16().count();
                let rows = ui
                    .painter()
                    .layout(
                        self.value.clone(),
                        FontId::proportional(14.),
                        color("windowFg"),
                        300.,
                    )
                    .rows
                    .len()
                    .clamp(1, 4);
                let extra = 19. * (rows - 1) as f32;
                let height = if result.is_some() {
                    (root.available_height() - 24.).clamp(320., 548.)
                } else {
                    157. + extra
                };
                let (r, _) = ui.allocate_exact_size(vec2(364., height), Sense::hover());
                join::heading(ui, r, tr("lng_ai_compose_create_title", "Генерация текста"));
                for (index, x) in [300., 340.].iter().enumerate() {
                    let c = r.min + vec2(*x, 24.);
                    let h = ui
                        .interact(
                            Rect::from_center_size(c, Vec2::splat(40.)),
                            ui.scope_id().with(("ai-info", index)),
                            Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let ink = color(if h.hovered() {
                        "menuIconFgOver"
                    } else {
                        "menuIconFg"
                    });
                    if index == 1 {
                        controls::icon(ui, "close", c, ink);
                        if h.clicked() {
                            close = true;
                        }
                    } else {
                        ui.painter().circle_stroke(c, 8.5, (1.4, ink));
                        ui.painter()
                            .text(c, Align2::CENTER_CENTER, "i", semibold(12.), ink);
                        if h.clicked() {
                            self.info = true;
                        }
                    }
                }
                let field = Rect::from_min_size(r.min + vec2(16., 48.), vec2(332., 43. + extra));
                ui.painter().rect_filled(field, 22., color("boxBg"));
                let field_r = field.shrink2(vec2(16., 11.));
                let mut sub = ui.new_child(egui::UiBuilder::new().max_rect(field_r));
                sub.set_clip_rect(field);
                let send_key = ui.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift);
                let id = sub.scope_id().with("prompt");
                if self.focus && !ui.is_sizing_pass() {
                    ui.memory_mut(|m| m.request_focus(id));
                    self.focus = false;
                }
                let enter = send_key && ui.memory(|m| m.has_focus(id));
                if enter {
                    ui.input_mut(|i| {
                        i.events.retain(|ev| {
                            !matches!(
                                ev,
                                egui::Event::Key {
                                    key: Key::Enter,
                                    ..
                                }
                            )
                        })
                    });
                }
                let hit = egui::TextEdit::multiline(&mut self.value)
                    .id(id)
                    .desired_rows(rows)
                    .desired_width(300.)
                    .hint_text(tr(
                        "lng_ai_compose_create_placeholder",
                        "Генерация текста, формул, таблиц…",
                    ))
                    .font(FontId::proportional(14.))
                    .text_color(color("windowFg"))
                    .margin(egui::Margin::ZERO)
                    .frame(egui::Frame::NONE)
                    .show(&mut sub)
                    .response;
                if hit.changed() {
                    *result = None;
                    if matches!(editor.pending, Some((Pending::Generate, _))) {
                        editor.pending = None;
                    }
                    ui.ctx().request_repaint();
                }
                if len + 64 > max {
                    ui.painter().text(
                        field.right_bottom() - vec2(7., 4.),
                        Align2::RIGHT_BOTTOM,
                        (max as i64 - len as i64).to_string(),
                        FontId::proportional(11.),
                        color(if len > max {
                            "boxTextFgError"
                        } else {
                            "windowSubTextFg"
                        }),
                    );
                }
                if let Some(page) = result.as_ref() {
                    let card = Rect::from_min_max(
                        field.left_bottom() + vec2(0., 12.),
                        r.max - vec2(16., 66.),
                    );
                    ui.painter().rect_filled(card, 22., color("boxBg"));
                    let area =
                        Rect::from_min_max(card.min + vec2(12., 14.), card.max - vec2(16., 51.));
                    let mut content = ui.new_child(egui::UiBuilder::new().max_rect(area));
                    content.set_clip_rect(area.intersect(ui.clip_rect()));
                    let output = scroll::vertical(&content, "ai-response", false)
                        .auto_shrink([false; 2])
                        .show(&mut content, |ui| {
                            for b in &page.blocks {
                                for (f, v) in b.fields.iter().enumerate() {
                                    if matches!(b.kind, D::Math) {
                                        let rr = ui
                                            .allocate_exact_size(
                                                vec2(area.width(), 60.),
                                                Sense::hover(),
                                            )
                                            .0;
                                        math::draw(ui, rr, &v.text, color("windowFg"));
                                    } else {
                                        let g = body::layout(
                                            ui,
                                            v,
                                            &b.kind,
                                            f,
                                            area.width(),
                                            egui::Align::Min,
                                        );
                                        let rr = ui
                                            .allocate_exact_size(
                                                vec2(area.width(), g.size().y),
                                                Sense::hover(),
                                            )
                                            .0;
                                        ui.painter().galley(rr.min, g, color("windowFg"));
                                    }
                                }
                            }
                        });
                    scroll::overlay(ui, &output, scroll::Kind::Dialogs);
                    let bar = Rect::from_min_max(card.left_bottom() - vec2(0., 45.), card.max);
                    let lang = self
                        .language
                        .as_deref()
                        .and_then(|code| LANGUAGES.iter().find(|l| l.0 == code))
                        .map_or("Язык", |l| l.2);
                    if modal_footer_button(ui, bar, card.left() + 138., lang, !pending).0 {
                        self.language_search = Some(String::new());
                    }
                    let mut em = self.emojify;
                    let mut checks = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(Rect::from_min_max(bar.min + vec2(180., 0.), bar.max)),
                    );
                    if pending {
                        checks.disable();
                    }
                    let c = bar.right_center() - vec2(118., 0.);
                    let hit = checks.interact(
                        Rect::from_center_size(c + vec2(50., 0.), vec2(128., 32.)),
                        checks.scope_id().with("emoji"),
                        Sense::click(),
                    );
                    if hit.clicked() {
                        em = !em;
                    }
                    widgets::check_with_id(
                        &checks,
                        hit.id.with("check"),
                        Rect::from_center_size(c, Vec2::splat(22.)),
                        em,
                        hit.hovered(),
                    );
                    checks.painter().text(
                        c + vec2(19., 0.),
                        Align2::LEFT_CENTER,
                        "Эмодзи",
                        FontId::proportional(14.),
                        color("windowSubTextFg"),
                    );
                    if em != self.emojify {
                        self.emojify = em;
                        self.generate(editor, app);
                    }
                }
                let submit =
                    Rect::from_min_max(r.left_bottom() + vec2(16., -54.), r.max - vec2(16., 12.));
                let enabled = editor.pending.is_none()
                    && !self.value.trim().is_empty()
                    && self.value.encode_utf16().count() <= max;
                let mut response = ui.interact(
                    submit,
                    ui.scope_id().with("ai-submit"),
                    if enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                if enabled {
                    response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                }
                let ink = color(if enabled && response.hovered() {
                    "activeButtonBgOver"
                } else {
                    "activeButtonBg"
                });
                ui.painter().rect_filled(
                    submit,
                    21.,
                    if enabled {
                        ink
                    } else {
                        ink.linear_multiply(0.55)
                    },
                );
                if pending {
                    ui.put(
                        Rect::from_center_size(submit.center(), Vec2::splat(25.)),
                        egui::Spinner::new(),
                    );
                } else {
                    let title = if result.is_some() {
                        tr("lng_ai_compose_add_to_page", "Добавить на страницу")
                    } else {
                        tr("lng_ai_compose_generate", "Сгенерировать")
                    };
                    ui.painter().text(
                        submit.center(),
                        Align2::CENTER_CENTER,
                        title,
                        semibold(14.),
                        color("activeButtonFg"),
                    );
                }
                if enabled && (enter || response.clicked()) {
                    if let Some(mut page) = result.take() {
                        let doc = &mut editor.doc;
                        doc.change();
                        let mut at = doc.caret.block;
                        if doc.block().empty() {
                            doc.page.blocks.remove(at);
                        } else {
                            at += 1;
                        }
                        doc.page.blocks.splice(at..at, page.blocks.drain(..));
                        doc.move_to(at, 0, 0);
                        close = true;
                    } else {
                        self.generate(editor, app);
                    }
                }
            });
        close || modal.should_close()
    }
}
fn language(root: &Ui, query: &mut String) -> Option<Option<String>> {
    let mut selected = None;
    let modal = join::dialog(root, "article-language").show(root.ctx(), |ui| {
        let (r, _) = ui.allocate_exact_size(
            vec2(364., (root.available_height() - 24.).clamp(200., 560.)),
            Sense::hover(),
        );
        join::heading(ui, r, "Языки");
        let top = r.min + vec2(23., 48.);
        let edit = ui.put(
            Rect::from_min_size(top, vec2(318., 34.)),
            egui::TextEdit::singleline(query).hint_text("Поиск"),
        );
        let term = query.trim().to_lowercase();
        let view = Rect::from_min_max(r.min + vec2(0., 92.), r.max - vec2(0., 54.));
        let mut sub = ui.new_child(egui::UiBuilder::new().max_rect(view));
        let mut sc = scroll::vertical(&sub, "article-languages", false);
        if edit.changed() {
            sc = sc.vertical_scroll_offset(0.);
        }
        let out = sc.show(&mut sub, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for &(id, name, native) in LANGUAGES {
                if !name.contains(&term)
                    && !native.to_lowercase().contains(&term)
                    && !id.contains(&term)
                {
                    continue;
                }
                let (row, h) = ui.allocate_exact_size(vec2(364., 48.), Sense::click());
                if h.hovered() {
                    ui.painter().rect_filled(row, 0., color("windowBgOver"));
                }
                ui.painter().text(
                    row.min + vec2(22., 14.),
                    Align2::LEFT_CENTER,
                    native,
                    semibold(13.),
                    color("windowFg"),
                );
                ui.painter().text(
                    row.min + vec2(22., 33.),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::proportional(13.),
                    color("windowSubTextFg"),
                );
                if h.clicked() {
                    selected = Some(Some(id.into()));
                }
            }
        });
        scroll::overlay(ui, &out, scroll::Kind::Dialogs);
        let bar = Rect::from_min_max(r.left_bottom() - vec2(0., 54.), r.max);
        if modal_footer_button(ui, bar, r.right() - 10., "Отмена", true).0 {
            selected = Some(None);
        }
    });
    if modal.should_close() {
        Some(None)
    } else {
        selected
    }
}
fn about(root: &Ui) -> bool {
    let mut close = false;
    let modal=join::dialog(root,"article-cocoon").show(root.ctx(),|ui|{
        let(r,_)=ui.allocate_exact_size(vec2(364.,(root.available_height()-20.).clamp(200.,520.)),Sense::hover());
        join::heading(ui,r,"Cocoon");
        let view=Rect::from_min_max(r.min+vec2(22.,54.),r.max-vec2(22.,56.));
        let mut inner=ui.new_child(egui::UiBuilder::new().max_rect(view));
        scroll::vertical(&inner,"cocoon-about",false).show(&mut inner,|ui|{
            let text=|s:String|egui::RichText::new(s.replace("**","")).color(color("windowFg")).size(14.);
            let subtitle=tr("lng_translate_cocoon_subtitle","Cocoon ({text}) обрабатывает запросы к ИИ.").replace("{text}",
                tr("lng_translate_cocoon_explain","Confidential Compute Open Network"));
            ui.label(text(subtitle));
            for (title,body) in [
                (tr("lng_translate_cocoon_private_title","Конфиденциальность"),tr("lng_translate_cocoon_private_text","Данные, обрабатываемые в {mention}, недоступны третьим лицам.")),
                (tr("lng_translate_cocoon_efficient_title","Эффективность"),tr("lng_translate_cocoon_efficient_text","Благодаря Cocoon затраты Telegram на переводы сократились в 6 раз.")),
                (tr("lng_translate_cocoon_everyone_title","Доступность"),tr("lng_translate_cocoon_everyone_text","Любой разработчик может использовать Cocoon для функций ИИ. Подробнее на {domain}.")),
            ]{
                ui.add_space(10.);
                ui.label(egui::RichText::new(title).font(semibold(14.)).color(color("windowFg")));
                ui.label(text(body.replace("{mention}","@cocoon").replace("{domain}","cocoon.org")));
            }
            ui.hyperlink_to("cocoon.org","https://cocoon.org/");
            ui.hyperlink_to("t.me/cocoon?direct","https://t.me/cocoon?direct");
        });
        let bar=Rect::from_min_max(r.left_bottom()-vec2(0.,54.),r.max);
        close=modal_footer_button(ui,bar,r.right()-10.,tr("lng_translate_cocoon_done","Понятно"),true).0;
    });
    close || modal.should_close()
}
