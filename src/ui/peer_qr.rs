//! Settings / profile QR and the share action in the proxy list.
//! ui/boxes/peer_qr_box.cpp uses one picker, including for custom links.
//! Before sign-in, boxes/connection_box.cpp uses a plain quartile-ECC tile.
use super::{
    appearance,
    calls::join,
    channel_settings::modal_footer_button,
    scroll,
    settings_privacy::security::form,
    theme::{color, semibold},
    widgets,
};
use crate::{
    app::{RAyugramApp as App, Screen},
    telegram::{Command, settings_security::labels::tr},
};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, TextureHandle, Vec2, pos2, vec2};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

mod render;

pub(super) fn login_image(payload: &str) -> Option<egui::ColorImage> {
    render::login(payload)
}
use render::{Content, MARGIN, PHOTO, Photo, SIDE, Share, WIDTH};

type Palette = [[u8; 3]; 4];

fn premium() -> Palette {
    [
        "premiumButtonBg1",
        "premiumButtonBg1",
        "premiumButtonBg2",
        "premiumButtonBg3",
    ]
    .map(|key| {
        let c = color(key);
        [c.r(), c.g(), c.b()]
    })
}

struct PeerPhoto {
    content: Photo,
    label: &'static str,
}

pub(crate) struct Code {
    peer: Option<PeerPhoto>,
    folder_invite: bool,
    content: Content,
    simple: Option<(TextureHandle, egui::ColorImage)>,
    palettes: Option<oneshot::Receiver<Vec<Palette>>>,
    tiles: Vec<(Palette, TextureHandle)>,
    chosen: usize,
    from: Palette,
    since: Instant,
    preview: Option<Preview>,
    bg: Option<(TextureHandle, u64)>,
    quality: usize,
    changed_quality: bool,
    font: usize,
    photo: bool,
    transparent: bool,
    pending: Option<oneshot::Receiver<egui::ColorImage>>,
    notice: Option<Instant>,
}
struct Preview {
    base: Color32,
    font: usize,
    matrix: TextureHandle,
    text: Option<TextureHandle>,
}

fn texture(ctx: &egui::Context, im: egui::ColorImage) -> TextureHandle {
    ctx.load_texture("share-qr", im, egui::TextureOptions::LINEAR)
}

pub(super) fn profile(app: &mut App) {
    if app.ayu.streamer_mode {
        return;
    }
    let Some(name) = app.account.username.as_deref() else {
        return;
    };
    let name = name.trim_start_matches('@');
    if !name.is_empty() {
        open(app, &format!("https://t.me/{name}"), format!("@{name}"));
    }
}

pub(super) fn peer(app: &mut App, chat: &crate::model::Chat, link: &str) {
    open_peer(app,chat,link,false);
}

/// Ui::FillPeerQrBox with a custom link uses the original URL without
/// displaying it as a username and starts with the owner photo off.
pub(super) fn peer_link(app: &mut App, chat: &crate::model::Chat, link: &str) {
    open_peer(app,chat,link,true);
}

fn open_peer(app:&mut App,chat:&crate::model::Chat,link:&str,custom:bool) {
    use crate::model::ChatKind;
    let Some(name) = link.strip_prefix("https://t.me/") else { return };
    if app.ayu.streamer_mode || app.screen != Screen::Main || name.is_empty()
        || !open(app, link, if custom {String::new()} else {format!("@{name}")})
    {
        return;
    }
    let id = chat.id;
    let owner = PeerPhoto {
        content: Photo {
            id,
            image: None,
            name: app.chat_display_title(chat).to_owned(),
        },
        label: match chat.kind {
            ChatKind::Private | ChatKind::Saved => tr("lng_mediaview_profile_photo", "Фото профиля"),
            ChatKind::Channel if chat.broadcast => tr("lng_mediaview_channel_photo", "Фото канала"),
            _ => tr("lng_mediaview_group_photo", "Фото группы"),
        },
    };
    if let Some(code) = &mut app.peer_qr {
        code.peer = Some(owner);
    }
    // A cached texture suffices on screen. The exported image needs the
    // original pixels, which we retain only for the lifetime of this editor.
    if app.avatar_for(id).is_some() {
        app.send(Command::LoadAvatar { chat_id: id });
    } else {
        app.request_avatar(id);
    }
}

pub(super) fn invitation(app:&mut App, chat:&crate::model::Chat, link:&str) {
    open_peer(app,chat,link,true);
    if let Some(qr)=app.peer_qr.as_mut(){qr.folder_invite=true;}
}

pub(super) fn folder_invite(app:&mut App, link:&str)->bool {
    if !open(app,link,String::new()) {return false}
    if let Some(qr)=app.peer_qr.as_mut(){qr.folder_invite=true;}
    true
}

pub(super) fn proxy(app: &mut App, link: &str) -> bool {
    open(app, link, String::new())
}

fn open(app: &mut App, link: &str, label: String) -> bool {
    let signed = app.screen == Screen::Main;
    let Some(content) = Content::new(link, label, !signed) else {
        return false;
    };
    let simple = (!signed).then(|| {
        let image = render::color_image(&render::simple(&content));
        (texture(&app.context, image.clone()), image)
    });
    let palettes = if signed && app.qr_palettes.is_empty() {
        let (tx, rx) = oneshot::channel();
        app.send(Command::QrThemes(tx));
        Some(rx)
    } else {
        None
    };
    app.peer_qr = Some(Code {
        peer: None,
        folder_invite:false,
        font: content.font_index(),
        photo: !content.label.is_empty(),
        content,
        simple,
        palettes,
        tiles: Vec::new(),
        chosen: 0,
        from: premium(),
        since: Instant::now(),
        preview: None,
        bg: None,
        quality: 0,
        changed_quality: false,
        transparent: false,
        pending: None,
        notice: None,
    });
    true
}

pub(crate) fn overlay(root: &egui::Ui, app: &mut App) {
    let Some(mut code) = app.peer_qr.take() else {
        return;
    };
    if app.ayu.streamer_mode && (code.peer.is_some() || !code.content.label.is_empty()) {
        return;
    }
    let dismiss = if code.simple.is_some() {
        code.simple_box(root)
    } else {
        code.poll(root, app);
        code.box_ui(root, app)
    };
    if dismiss {
        return;
    }
    if let Some(start) = code.notice {
        let duration = Duration::from_millis(1800).saturating_sub(start.elapsed());
        if !duration.is_zero() {
            let text = tr(
                "lng_group_invite_qr_copied",
                "QR-код скопирован в буфер обмена.",
            );
            let painter = root.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::unique("qr-toast"),
            ));
            let g = painter.layout(text.into(), FontId::proportional(13.), Color32::WHITE, 360.);
            let at = super::window::body_rect(root).center();
            painter.rect_filled(
                Rect::from_center_size(at, g.size() + vec2(36., 24.)),
                8.,
                Color32::from_black_alpha(200),
            );
            painter.galley(at - g.size() * 0.5, g, Color32::WHITE);
            root.ctx().request_repaint_after(duration);
        } else {
            code.notice = None;
        }
    }
    app.peer_qr = Some(code);
}

impl Code {
    fn title(&self) -> &'static str {
        if self.folder_invite { return tr("lng_group_invite_qr_title","QR-код ссылки"); }
        if self.peer.is_none() && self.content.label.is_empty() {
            tr(
                "lng_proxy_edit_share_qr_box_title",
                "Поделиться прокси с помощью QR-кода",
            )
        } else {
            tr("lng_group_invite_context_qr", "Получить QR-код")
        }
    }
    fn simple_box(&mut self, root: &egui::Ui) -> bool {
        let title = self.title();
        let Some((tile, im)) = &self.simple else {
            return true;
        };
        let answer = join::dialog(root, "proxy-qr-tile").show(root.ctx(), |ui| {
            ui.set_width(364.);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let header = row(ui, 48.);
            join::heading(ui, header, title);
            let body = row(ui, tile.size_vec2().y + 48.);
            appearance::paint_divider(ui, body);
            let bounds = Rect::from_center_size(body.center(), tile.size_vec2());
            egui::Image::new(tile).paint_at(ui, bounds);
            let hit = ui
                .interact(bounds, ui.scope_id().with("tile"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.add_space(13.);
            let footer = row(ui, 54.);
            let done = modal_footer_button(ui, footer, footer.right() - 10., "Готово", true).0;
            let copy = modal_footer_button(ui, footer, footer.left() + 115., "Копировать", true).0;
            if copy || hit.clicked() {
                root.ctx().copy_image(im.clone());
                self.notice = Some(Instant::now());
            }
            done
        });
        answer.inner || answer.should_close()
    }
    fn poll(&mut self, root: &egui::Ui, app: &mut App) {
        use oneshot::error::TryRecvError;
        if let Some(rx) = &mut self.palettes {
            match rx.try_recv() {
                Ok(colors) => {
                    app.qr_palettes = colors;
                    self.palettes = None;
                }
                Err(TryRecvError::Closed) => self.palettes = None,
                Err(TryRecvError::Empty) => {
                    root.ctx().request_repaint_after(Duration::from_millis(50))
                }
            }
        }
        if let Some(rx) = &mut self.pending {
            match rx.try_recv() {
                Ok(image) => {
                    self.pending = None;
                    root.ctx().copy_image(image);
                    self.notice = Some(Instant::now());
                }
                Err(TryRecvError::Closed) => self.pending = None,
                Err(TryRecvError::Empty) => {
                    root.ctx().request_repaint_after(Duration::from_millis(30))
                }
            }
        }
        if self.tiles.is_empty() || self.tiles.len() != app.qr_palettes.len().max(1) {
            self.chosen = self.chosen.min(app.qr_palettes.len().saturating_sub(1));
            self.tiles = std::iter::once(premium())
                .chain(app.qr_palettes.iter().copied().skip(1))
                .map(|p| {
                    (
                        p,
                        texture(root.ctx(), render::tile(&p, color("premiumButtonFg"))),
                    )
                })
                .collect();
        }
    }
    fn palette(&self) -> Palette {
        let to = self.tiles[self.chosen].0;
        let t = (self.since.elapsed().as_secs_f32() / 0.300).min(1.);
        std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                (f32::from(self.from[i][j]) * (1. - t) + f32::from(to[i][j]) * t).round() as u8
            })
        })
    }
    pub(crate) fn receive_avatar(&mut self, source: i64, image: &image::RgbaImage) {
        if let Some(owner) = self.peer.as_mut().filter(|p| p.content.id == source) {
            owner.content.image = Some(std::sync::Arc::new(image.clone()));
        }
    }

    fn selected_photo(&self, app: &App) -> Option<Photo> {
        if !self.photo {
            return None;
        }
        if let Some(owner) = &self.peer {
            return Some(owner.content.clone());
        }
        let id = app.account.id;
        Some(Photo {
            image: app.profile_bitmap.as_ref()
                .filter(|(key, _)| *key == id && app.avatar_for(id).is_some())
                .map(|(_, image)| image.clone()),
            id,
            name: app.account.name.clone(),
        })
    }

    fn copy(&mut self, ctx: &egui::Context, app: &App) {
        if self.pending.is_some() {
            return;
        }
        let photo = self.selected_photo(app);
        let work = Share {
            content: self.content.clone(),
            palette: self.palette(),
            phase: phase(ctx),
            photo,
            transparent: self.transparent,
            quality: self.quality,
            font: self.font,
        };
        let (tx, rx) = oneshot::channel();
        let ctx = ctx.clone();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(render::color_image(&work.render()));
            ctx.request_repaint();
        });
    }
}
fn phase(ctx: &egui::Context) -> f32 {
    if super::power::effective(ctx).interface {
        (ctx.input(|i| i.time).rem_euclid(10.) * 0.8) as f32
    } else { 0. }
}
fn row(ui: &mut egui::Ui, height: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover())
        .0
}

impl Code {
    fn box_ui(&mut self, root: &egui::Ui, app: &mut App) -> bool {
        let body = super::window::body_rect(root);
        let width = (body.width() - 20.).clamp(1., 390.);
        let height = (body.height() - 20. - 48. - 76.).max(1.);
        let modal = join::dialog(root, "peer-qr").show(root.ctx(), |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let header = row(ui, 48.);
            join::heading(ui, header, self.title());
            let close = form::close_button(ui, header);
            let area = scroll::vertical(ui, ("qr-editor", &self.content.label), false)
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(width);
                    self.preview(ui, app);
                    self.choose_theme(ui);
                    let divider = row(ui, 8.);
                    appearance::paint_divider(ui, divider);
                    self.options(ui);
                });
            scroll::overlay(ui, &area, scroll::Kind::Dialogs);
            let footer = row(ui, 76.);
            if area.content_size.y > area.inner_rect.height() {
                ui.painter()
                    .hline(footer.x_range(), footer.top(), (1., color("shadowFg")));
            }
            let button = Rect::from_min_size(
                footer.min + vec2(22., 12.),
                vec2((width - 44.).max(1.), 42.),
            );
            let pending = self.pending.is_some();
            let response = ui.interact(
                button,
                ui.scope_id().with("qr-copy"),
                if pending {
                    Sense::hover()
                } else {
                    Sense::click()
                },
            );
            ui.painter().rect_filled(
                button,
                4.,
                color(if response.hovered() && !pending {
                    "activeButtonBgOver"
                } else {
                    "activeButtonBg"
                }),
            );
            if pending {
                ui.place(
                    Rect::from_center_size(button.center(), Vec2::splat(18.)),
                    egui::Spinner::new().color(color("activeButtonFg")),
                );
            } else {
                ui.painter().text(
                    button.center(),
                    Align2::CENTER_CENTER,
                    "Копировать",
                    semibold(13.),
                    color("activeButtonFg"),
                );
                if response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    self.copy(root.ctx(), app);
                }
            }
            close
        });
        modal.inner || modal.should_close()
    }

    fn preview(&mut self, ui: &mut egui::Ui, app: &App) {
        let base = if self.transparent {
            color("boxDividerBg")
        } else {
            Color32::WHITE
        };
        let ctx = ui.ctx().clone();
        if self
            .preview
            .as_ref()
            .is_none_or(|p| p.base != base || p.font != self.font)
        {
            let matrix = match self.preview.as_ref().filter(|p| p.base == base) {
                Some(p) => p.matrix.clone(),
                None => texture(
                    &ctx,
                    render::foreground(&render::preview(&self.content), base),
                ),
            };
            let text = (!self.content.label.is_empty()).then(|| {
                let label = render::caption(&self.content, self.font, SIDE + MARGIN, 1);
                texture(&ctx, render::foreground(&label, base))
            });
            self.preview = Some(Preview {
                base,
                font: self.font,
                matrix,
                text,
            });
        }
        let p = self.preview.as_ref().unwrap();
        let text = p.text.as_ref().map_or(0, |t| t.size()[1] as u32);
        let (top, bottom) = render::margins(self.photo, text, 1);
        let offset = if self.photo { PHOTO / 2 } else { 0 };
        let card_h = (top + bottom + SIDE) as f32;
        let scale = (ui.available_width() / WIDTH as f32).min(1.);
        let about=self.folder_invite.then(||{
            let mut job=egui::text::LayoutJob::simple(
                tr("lng_group_invite_qr_about","Пользователи смогут вступить в группу, считав этот код камерой телефона.").into(),
                FontId::proportional(13.),color("windowSubTextFg"),WIDTH as f32*scale);
            job.halign=egui::Align::Center;
            ui.painter().layout_job(job)
        });
        let extra=about.as_ref().map_or(0.,|g|g.size().y);
        let r = row(ui, (card_h + offset as f32 + 48.) * scale + extra);
        if !ui.is_rect_visible(r) {
            return;
        }
        appearance::paint_divider(ui, r);
        if let Some(about)=about{
            ui.painter().galley(r.center_bottom()-vec2(0.,extra+8.),about,color("windowSubTextFg"));
        }
        let photo_top = r.top() + 24. * scale;
        let card = Rect::from_min_size(
            pos2(
                r.center().x - WIDTH as f32 * scale * 0.5,
                photo_top + offset as f32 * scale,
            ),
            vec2(WIDTH as f32, card_h) * scale,
        );
        if !self.transparent {
            ui.painter().rect_filled(card, 12., base);
        }
        let bg = self.palette();
        let animated = super::power::effective(&ctx).interface;
        let tick = if animated { 1 + (ctx.input(|i| i.time) * 30.) as u64 } else { 0 };
        if self.bg.as_ref().is_none_or(|(_, last)| *last != tick) {
            let image = render::color_image(&render::gradient(&bg, phase(&ctx)));
            match &mut self.bg {
                Some((handle, last)) => {
                    handle.set(image, egui::TextureOptions::LINEAR);
                    *last = tick;
                }
                None => self.bg = Some((texture(&ctx, image), tick)),
            }
        }
        if animated { ctx.request_repaint_after(Duration::from_millis(33)); }
        let ink = &self.bg.as_ref().unwrap().0;
        let code = Rect::from_min_size(
            card.min + vec2(MARGIN as f32, top as f32) * scale,
            Vec2::splat(SIDE as f32 * scale),
        );
        egui::Image::new(ink).paint_at(ui, code);
        egui::Image::new(&p.matrix).paint_at(ui, code);
        if let Some(label) = &p.text {
            let rect = Rect::from_min_size(
                code.left_bottom() + vec2(-(MARGIN as f32) / 2., 6.) * scale,
                label.size_vec2() * scale,
            );
            let uv = Rect::from_min_max(
                pos2(0., (1. - text as f32 / SIDE as f32).max(0.)),
                pos2(1., 1.),
            );
            egui::Image::new(ink).uv(uv).paint_at(ui, rect);
            egui::Image::new(label).paint_at(ui, rect);
        }
        if self.photo {
            let rect = Rect::from_center_size(
                pos2(card.center().x, card.top()),
                Vec2::splat(PHOTO as f32 * scale),
            );
            let (id, name) = match &self.peer {
                Some(owner) => (owner.content.id, owner.content.name.as_str()),
                None => (app.account.id, app.account.name.as_str()),
            };
            app.request_avatar(id);
            widgets::avatar(ui, rect, app.avatar_for(id), name, id);
        }
    }

    fn choose_theme(&mut self, ui: &mut egui::Ui) {
        let rows = self.tiles.len().div_ceil(4);
        let r = row(ui, 58. + 86. * rows as f32);
        subtitle(
            ui,
            r,
            23.,
            tr("lng_userpic_builder_color_subtitle", "Выберите фон"),
        );
        
        let spacing = ((r.width() - 48. - 320.) / 5.).floor();
        for i in 0..self.tiles.len() {
            let left = 24. + spacing + (i % 4) as f32 * (80. + spacing);
            let rect = Rect::from_min_size(
                r.min + vec2(left, 47. + (i / 4) as f32 * 86.),
                Vec2::splat(80.),
            );
            let hit = ui
                .interact(rect, ui.scope_id().with(("qr-theme", i)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if hit.clicked() {
                self.from = self.palette();
                self.chosen = i;
                self.since = Instant::now();
                if !super::power::effective(ui.ctx()).interface {
                    self.from = self.tiles[i].0;
                    self.bg = None;
                }
                ui.ctx().request_repaint();
            }
            let square = rect.shrink(5.);
            egui::Image::new(&self.tiles[i].1)
                .corner_radius(6.)
                .paint_at(ui, square);
            
            if self.chosen == i {
                ui.painter().rect_stroke(
                    rect.shrink(2.),
                    10.,
                    (2., color("activeLineFg")),
                    egui::StrokeKind::Middle,
                );
            }
        }
    }

    fn options(&mut self, ui: &mut egui::Ui) {
        let r = row(ui, 96.);
        subtitle(ui, r, 23., tr("lng_qr_box_quality", "Качество"));
        let names = [
            tr("lng_qr_box_quality1", "Обычное"),
            tr("lng_qr_box_quality2", "Высокое"),
            tr("lng_qr_box_quality3", "Очень высокое"),
        ];
        let labels = [
            (r.left() + 24., Align2::LEFT_CENTER),
            (r.center().x, Align2::CENTER_CENTER),
            (r.right() - 24., Align2::RIGHT_CENTER),
        ];
        self.changed_quality |= slider(ui, r, 77., "qr-quality", 3, &mut self.quality);
        for (i, (x, anchor)) in labels.into_iter().enumerate() {
            // Invite links have no font slider, so PeerQrBox's initial
            // colorize(0) runs when the dialog first becomes visible.
            let fg = if !self.content.label.is_empty() && !self.changed_quality {
                "windowFg"
            } else if i == self.quality {
                "windowActiveTextFg"
            } else {
                "windowSubTextFg"
            };
            ui.painter().text(
                pos2(x, r.top() + 57.),
                anchor,
                names[i],
                FontId::proportional(13.),
                color(fg),
            );
        }
        if !self.content.label.is_empty() {
            let r = row(ui, 68.);
            subtitle(ui, r, 17., tr("lng_qr_box_font_size", "Размер текста"));
            slider(ui, r, 48., "qr-font", 15, &mut self.font);
        }
        if self.peer.is_some() || !self.content.label.is_empty() {
            let label = self.peer.as_ref().map_or_else(
                || tr("lng_mediaview_profile_photo", "Фото профиля"), |p| p.label,
            );
            appearance::toggle_row(ui, label, &mut self.photo, true);
        }
        appearance::toggle_row(
            ui,
            tr("lng_qr_box_transparent_background", "Прозрачный фон"),
            &mut self.transparent,
            true,
        );
        ui.add_space(12.);
    }
}
fn subtitle(ui: &egui::Ui, r: Rect, y: f32, label: &str) {
    ui.painter().text(
        r.min + vec2(22., y),
        Align2::LEFT_CENTER,
        label,
        semibold(14.),
        color("windowActiveTextFg"),
    );
}
fn slider(
    ui: &mut egui::Ui,
    r: Rect,
    offset: f32,
    id: &'static str,
    steps: usize,
    value: &mut usize,
) -> bool {
    let y = r.top() + offset;
    let start = r.left() + 31.;
    let width = (r.width() - 62.).max(1.);
    let step = width / (steps - 1) as f32;
    let rect = Rect::from_center_size(pos2(r.center().x, y), vec2(width + 14., 16.));
    let hit = ui
        .interact(rect, ui.scope_id().with(id), Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let was = *value;
    if (hit.clicked() || hit.dragged() || hit.is_pointer_button_down_on())
        && let Some(pos) = hit.interact_pointer_pos()
    {
        *value = (((pos.x - start) / step).round() as usize).min(steps - 1);
        ui.ctx().request_repaint();
    }
    let end = start + *value as f32 * step;
    let on = color("windowBgActive");
    let off = color("sliderBgInactive");
    ui.painter().hline(start..=start + width, y, (3., off));
    if *value != 0 {
        ui.painter().hline(start..=end, y, (3., on));
    }
    for i in 0..steps {
        let pos = pos2((start + step * i as f32).round(), y);
        let size = if i == *value { 5. } else { 3.5 };
        ui.painter().circle_filled(pos, size + 2., color("boxBg"));
        ui.painter()
            .circle_filled(pos, size, if i <= *value { on } else { off });
    }
    *value != was
}

#[cfg(test)]
mod peer_tests {
    use super::*;

    #[test]
    fn peer_qr_exports_the_target_photo_and_never_another_accounts_bitmap() {
        let ctx = egui::Context::default();
        let mut app = App::isolated(&ctx);
        app.screen = Screen::Main;
        app.account.id = 7;
        let mut target = crate::app::test_dialog(-1_000_000_000_245);
        target.kind = crate::model::ChatKind::Channel;
        target.title = "Channel".to_owned();
        target.broadcast = true;
        let other = image::RgbaImage::from_pixel(3, 3, image::Rgba([50, 60, 70, 255]));
        let avatar = image::RgbaImage::from_pixel(2, 2, image::Rgba([5, 10, 20, 255]));
        app.profile_bitmap = Some((7, std::sync::Arc::new(other.clone())));
        peer(&mut app, &target, "https://t.me/channel");
        let mut code = app.peer_qr.take().unwrap();
        assert_eq!(code.peer.as_ref().unwrap().label, "Фото канала");
        code.receive_avatar(7, &other);
        let photo = code.selected_photo(&app).unwrap();
        assert_eq!((photo.id, photo.name), (target.id, target.title.clone()));
        assert!(photo.image.is_none());
        code.receive_avatar(target.id, &avatar);
        code.receive_avatar(7, &other);
        assert_eq!(code.selected_photo(&app).unwrap().image.as_deref(), Some(&avatar));
        assert_eq!(app.profile_bitmap.as_ref().unwrap().1.as_ref(), &other);
        code.photo = false;
        assert!(code.selected_photo(&app).is_none());
        peer_link(&mut app, &target, "https://t.me/channel?direct");
        let mut link = app.peer_qr.take().unwrap();
        assert!(link.content.label.is_empty() && !link.photo);
        assert_eq!(link.title(), "Получить QR-код");
        assert!(link.selected_photo(&app).is_none());
        link.photo=true;
        assert_eq!(link.selected_photo(&app).unwrap().id,target.id);
        app.ayu.streamer_mode = true;
        peer_link(&mut app, &target, "https://t.me/channel?direct");
        assert!(app.peer_qr.is_none());
        peer(&mut app, &target, "https://t.me/channel");
        assert!(app.peer_qr.is_none());
    }
}
