//! The sample uses the default chat theme. Its time and icon stay anchored
//! together, so only the right tail of the incoming reply is visible.
use super::*;

pub(super) struct Preview {
    pub(super) sub: Option<Pos2>,
    index: Option<usize>,
    row: Arc<Effect>,
    point: Pos2,
    pending: Option<Receiver<crate::media::DecodedMedia>>,
    content: Option<assets::MediaContent>,
}

const SIDE: f32 = 224.;
fn geometry(selector: Rect, point: Pos2, screen: Rect, footer: f32) -> Rect {
    let size = vec2(SIDE, SIDE + footer);
    let limit = |at: f32, low: f32, high: f32| at.min(high).max(low);
    let near = selector.min - vec2(0., 4.);
    let far = selector.max + vec2(0., 4.) - size;
    let x = limit((point.x - SIDE / 2.).round(), near.x, far.x);
    let y = limit((point.y - size.y / 2.).round(), near.y, far.y);
    Rect::from_min_size(
        pos2(
            limit(x, screen.left(), screen.right() - size.x),
            limit(y, screen.top(), screen.bottom() - size.y),
        ),
        size,
    )
}

impl Preview {
    pub(super) fn new(app: &App, row: Arc<Effect>, point: Pos2) -> Self {
        let mut result = Self {
            sub: None,
            index: None,
            row,
            point,
            pending: None,
            content: None,
        };
        result.load(app);
        result
    }
    fn load(&mut self, app: &App) {
        let (tx, rx) = oneshot::channel();
        self.pending = Some(rx);
        request(app, Fetch::Preview((*self.row).clone(), tx));
    }
    fn poll(&mut self, ui: &Ui) {
        if let Some(rx) = &mut self.pending {
            match rx.try_recv() {
                Ok(Ok(decoded)) => {
                    self.pending = None;
                    self.content = assets::media_content(ui.ctx(), decoded, self.row.id, 0);
                }
                Ok(Err(_)) | Err(oneshot::error::TryRecvError::Closed) => self.pending = None,
                Err(oneshot::error::TryRecvError::Empty) => {}
            }
        }
    }

    fn sample(&mut self, ui: &mut Ui, app: &mut App, inner: Rect) {
        crate::ui::appearance::paint_wallpaper(
            ui,
            &app.appearance,
            &app.assets.background,
            inner,
            6.,
        );
        let p = ui.painter_at(inner);
        let icon = inner.center() - vec2(SIDE / 3., 0.);
        let time = chrono::Local::now()
            .format(if app.ayu.show_message_seconds {
                "%-H:%M:%S"
            } else {
                "%-H:%M"
            })
            .to_string();
        let date = p.layout_no_wrap(time, FontId::proportional(13.), color("msgInDateFg"));
        let right = icon.x + 11. + date.size().x + 7.;
        let bubble = Rect::from_min_max(
            pos2(inner.left() - 135., icon.y - 65.),
            pos2(right, icon.y + 13.),
        );
        p.rect_filled(
            bubble,
            app.ayu.message_bubble_radius as f32,
            color("msgInBg"),
        );
        let quoted = Rect::from_min_max(
            bubble.min + vec2(11., 7.),
            bubble.right_bottom() - vec2(10., 31.),
        );
        p.rect_filled(
            quoted,
            4.,
            color("msgInReplyBarColor").linear_multiply(0.12),
        );
        p.text(
            quoted.right_bottom() - vec2(9., 19.),
            Align2::RIGHT_CENTER,
            tr("lng_settings_chat_message", "Который час?"),
            FontId::proportional(13.),
            color("historyTextInFg"),
        );
        p.text(
            pos2(icon.x - 44., icon.y - 3.),
            Align2::RIGHT_CENTER,
            tr("lng_settings_chat_message_reply", "Доброе утро"),
            FontId::proportional(13.),
            color("historyTextInFg"),
        );
        p.galley(
            icon + vec2(11., -date.size().y / 2.),
            date,
            color("msgInDateFg"),
        );
        let r = Rect::from_center_size(icon, Vec2::splat(16.));
        if self.pending.is_some() {
            egui::Spinner::new()
                .size(14.)
                .color(color("msgInDateFg"))
                .paint_at(ui, r.shrink(1.));
            return;
        }
        if !self.row.icon.as_ref().is_some_and(|item| {
            app.emoji_panel
                .media
                .paint_grid_preview(ui, item, r, false, Color32::WHITE, 0)
        }) && let Some(glyph) = emoji::find(&self.row.emoji)
        {
            emoji::paint_emoji(&p, glyph.index, r, Color32::WHITE);
        }
        if let Some(media) = &self.content {
            let (texture, delay) = media.frame(power::effective(ui.ctx()).emoji_reactions);
            p.image(
                texture.id(),
                inner,
                Rect::from_min_max(pos2(1., 0.), pos2(0., 1.)),
                Color32::WHITE,
            );
            if let Some(delay) = delay {
                ui.ctx().request_repaint_after(delay);
            }
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        app: &mut App,
        selector: Rect,
        entries: &[Entry],
        close: &mut bool,
    ) -> ResultFrame {
        self.poll(ui);
        let available = !self.row.premium || app.account.premium;
        let mut result = ResultFrame::default();
        let mut pressed = ui.input(|i| {
            i.pointer
                .any_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        let whole = geometry(
            selector,
            self.point,
            ui.ctx().content_rect(),
            if available { 39. } else { 46. },
        );
        let inner = Rect::from_min_size(whole.min, Vec2::splat(SIDE));
        let bottom = Rect::from_min_max(inner.left_bottom(), whole.max);
        let id = ui.scope_id().with(("send-preview", self.row.id));
        let mut body = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(whole));
        if self.sub.is_some() {
            body.disable();
            pressed = None;
        }
        crate::ui::chats::popup_frame()
            .inner_margin(0)
            .show(&mut body, |ui| {
                ui.set_min_size(whole.size());
                self.sample(ui, app, inner);
                if self.pending.is_none() && self.content.is_none() {
                    let again =
                        Rect::from_center_size(inner.center() + vec2(0., 72.), vec2(116., 30.));
                    let retry = button(ui, again, id.with("retry"));
                    ui.painter().rect_filled(
                        again,
                        15.,
                        color(if retry.hovered() {
                            "windowBgOver"
                        } else {
                            "windowBg"
                        }),
                    );
                    text(
                        ui,
                        tr("lng_retry", "Повторить"),
                        again.center(),
                        Align2::CENTER_CENTER,
                        semibold(13.),
                        color("windowActiveTextFg"),
                    );
                    if retry.clicked() {
                        self.load(app);
                    }
                    if pressed.is_some_and(|v| again.contains(v)) {
                        pressed = None;
                    }
                }
                let hit = button(ui, bottom, id.with("send"));
                if available {
                    let label = tr("lng_effect_send", "Отправить с эффектом");
                    text(
                        ui,
                        label,
                        bottom.center(),
                        Align2::CENTER_CENTER,
                        semibold(13.),
                        color("windowActiveTextFg"),
                    );
                    if hit.hovered() {
                        let width = ui
                            .painter()
                            .layout_no_wrap(label.to_owned(), semibold(13.), Color32::WHITE)
                            .size()
                            .x;
                        let start = bottom.center() + vec2(-width / 2., 8.);
                        ui.painter().line_segment(
                            [start, start + vec2(width, 0.)],
                            (1., color("windowActiveTextFg")),
                        );
                    }
                    if hit.clicked() {
                        result.action = Some(Action::Send(Arc::clone(&self.row), None));
                    } else if hit.secondary_clicked() {
                        self.sub = Some(hit.interact_pointer_pos().unwrap_or(bottom.center()));
                        self.index = None;
                        ui.ctx().request_repaint();
                    }
                } else {
                    let link = tr("lng_effect_premium_link", "Telegram Premium");
                    let label = tr(
                        "lng_effect_premium",
                        "Оформите {link}, чтобы добавить этот эффект.",
                    );
                    let font = FontId::proportional(11.);
                    let mut job = egui::text::LayoutJob::default();
                    job.wrap.max_width = bottom.width() - 8.;
                    let (before, after) = label.split_once("{link}").unwrap_or((label, ""));
                    let fg = color("windowSubTextFg");
                    job.append(before, 0., egui::TextFormat::simple(font.clone(), fg));
                    job.append(
                        link,
                        0.,
                        egui::TextFormat::simple(font.clone(), color("windowActiveTextFg")),
                    );
                    job.append(after, 0., egui::TextFormat::simple(font, fg));
                    let galley = ui.painter().layout_job(job);
                    ui.painter().galley(bottom.min + vec2(4., 6.), galley, fg);
                    if hit.clicked() {
                        result.action = Some(Action::Premium);
                    }
                }
            });
        if let Some(at) = self.sub {
            let choices = &entries[..entries
                .iter()
                .take_while(|e| matches!(e.op, Op::Send(_)))
                .count()];
            let menu = bounds_for(ui, choices, at, false, None);
            let mut action = None;
            draw(
                ui,
                app,
                menu,
                choices,
                &mut self.index,
                true,
                true,
                &mut None,
                &mut None,
                &mut action,
            );
            if let Some(Op::Send(choice)) = action {
                result.action = Some(Action::Send(Arc::clone(&self.row), Some(choice)));
            }
            if ui.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer.interact_pos().is_some_and(|v| !menu.contains(v))
            }) {
                self.sub = None;
            }
        } else if let Some(p) = pressed {
            *close = !bottom.contains(p);
            result.outside = !selector.expand(5.).contains(p) && !whole.contains(p);
        }
        result
    }
}

#[test]
fn clip_to_the_source_menu_and_screen() {
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.));
    let area = Rect::from_min_size(pos2(398., 336.), vec2(300., 291.));
    assert_eq!(
        geometry(area, pos2(435., 362.), screen, 39.).min,
        pos2(398., 332.)
    );
    assert_eq!(
        geometry(area, pos2(675., 374.), screen, 39.).min,
        pos2(474., 332.)
    );
    let low = geometry(area, pos2(450., 613.), screen, 39.);
    assert!(screen.contains_rect(low) && low.bottom() <= area.bottom() + 4.);
}
