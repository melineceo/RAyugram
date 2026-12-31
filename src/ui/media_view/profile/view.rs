use super::{Action, Duration, Gallery, Intent, Owner, Phase, RAyugramApp, color, egui};
use crate::ui::{
    assets::{MenuIcon, paint_icon},
    calls::join,
    channel_tools::resource,
    chats, language,
    media_view::{icon_button, paint_picture, text_link},
    theme::semibold,
};
use egui::{Align2, Color32, FontId, Key, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};

pub(super) fn viewport(
    root: &Ui,
    app: &mut RAyugramApp,
    owner: isize,
    g: &mut Gallery,
) -> Option<Intent> {
    let mut out = None;
    #[cfg(windows)]
    if owner != 0 {
        let builder = g.window.builder(root.ctx(), owner);
        root.ctx().show_viewport_immediate(
            egui::ViewportId::from_hash_of("profile-photo-window"),
            builder,
            |ui, class| {
                if ui.input(|i| i.viewport().close_requested()) {
                    out = Some(Intent::Close);
                    return;
                }
                let native = class != egui::ViewportClass::EmbeddedWindow;
                if native {
                    g.window.handle(ui);
                }
                let rect = ui.ctx().content_rect();
                out = draw(ui, app, g, rect);
                if native && g.window.chrome(ui, rect) {
                    out = Some(Intent::Close);
                }
            },
        );
        if g.window.preferences != app.settings.media_view_window {
            app.settings.media_view_window = g.window.preferences;
            app.settings_save_after = Some(std::time::Instant::now() + Duration::from_millis(500));
        }
        return out;
    }
    let area = root.ctx().content_rect();
    let id = egui::Id::unique("profile-viewer-inline");
    egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .fixed_pos(area.min)
                .constrain_to(area),
        )
        .frame(egui::Frame::NONE)
        .backdrop_color(Color32::TRANSPARENT)
        .show(root.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(area.size(), Sense::hover());
            out = draw(ui, app, g, rect);
            if icon_button(
                ui,
                "media-close",
                rect.right_top() + vec2(-22., 16.),
                resource!("mediaview/title_viewer_button_close"),
                "Закрыть",
            )
            .clicked()
            {
                out = Some(Intent::Close);
            }
        });
    out
}

pub(super) fn decision(root: &Ui, app: &RAyugramApp, g: &mut Gallery) -> bool {
    let pending = g.phase == Phase::Saving;
    let failed = g.phase == Phase::Error;
    let modal = join::dialog(root, "remove-own-profile-photo").show(root.ctx(), |ui| {
        let w = 320f32.min(root.max_rect().width() - 20.);
        ui.set_width(w);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if pending {
            let (body, _) = ui.allocate_exact_size(vec2(w, 100.), Sense::hover());
            egui::Spinner::new()
                .paint_at(ui, Rect::from_center_size(body.center(), Vec2::splat(26.)));
            return (false, false);
        }
        let msg = if failed {
            g.failure.as_deref().unwrap_or_default()
        } else {
            "Вы хотите удалить эту фотографию?"
        };
        let fg = color("windowFg");
        let galley = ui
            .painter()
            .layout(msg.into(), FontId::proportional(14.), fg, w - 48.);
        let (body, _) = ui.allocate_exact_size(vec2(w, galley.size().y + 40.), Sense::hover());
        ui.painter().galley(body.min + vec2(24., 22.), galley, fg);
        let (footer, _) = ui.allocate_exact_size(vec2(w, 54.), Sense::hover());
        if failed {
            (
                false,
                crate::ui::channel_settings::modal_footer_button(
                    ui,
                    footer,
                    footer.right() - 10.,
                    "Закрыть",
                    true,
                )
                .0,
            )
        } else {
            join::footer(
                ui,
                footer,
                "Удалить",
                app.worker.is_some()
                    && (g.visiting.is_some() || !app.profile_editor.pending)
                    && g.can_remove(),
            )
        }
    });
    if modal.inner.0 {
        g.write(app, Action::Remove);
    }
    !pending && (modal.inner.1 || modal.should_close())
}

fn choices(
    copy: bool,
    remove: bool,
    promote: bool,
    report: bool,
) -> Vec<(Intent, MenuIcon, &'static str)> {
    let mut rows = vec![];
    if copy {
        rows.push((Intent::Copy, MenuIcon::Copy, "Копировать"));
    }
    if remove {
        rows.push((Intent::Remove, MenuIcon::Delete, "Удалить"));
    }
    rows.push((
        Intent::Download(true),
        MenuIcon::Download,
        "Сохранить как...",
    ));
    if promote {
        rows.push((Intent::Set, MenuIcon::Profile, "Сделать основной"));
    }
    if report {
        rows.push((Intent::Report, MenuIcon::Report, "Пожаловаться"));
    }
    rows
}

fn menu(
    ui: &mut Ui,
    app: &RAyugramApp,
    g: &Gallery,
    anchor: Option<Pos2>,
    result: &mut Option<Intent>,
) -> bool {
    let id = ui.scope_id().with("photo-actions");
    let key = id.with("anchor");
    if let Some(p) = anchor {
        ui.data_mut(|d| d.insert_temp(key, p + vec2(5., 0.)));
        egui::Popup::open_id(ui.ctx(), id);
    }
    let Some(p) = ui.data(|d| d.get_temp::<Pos2>(key)) else {
        return false;
    };
    let visible = egui::Popup::is_id_open(ui.ctx(), id);
    if !visible {
        return false;
    }
    let rows = choices(
        g.current().is_some_and(|e| e.image.is_some()),
        g.can_remove(),
        g.can_promote(),
        g.can_report(),
    );
    let fg = color("groupCallMembersFg");
    let width = rows
        .iter()
        .map(|(_, _, s)| {
            ui.painter()
                .layout_no_wrap(
                    language::text(s).into_owned(),
                    FontId::proportional(13.),
                    fg,
                )
                .size()
                .x
                .ceil()
                + 71.
        })
        .fold(156., f32::max);
    let pos = p.clamp(
        ui.clip_rect().min,
        (ui.clip_rect().max - vec2(width, rows.len() as f32 * 34. + 16.)).max(ui.clip_rect().min),
    );
    egui::Popup::new(id, ui.ctx().clone(), pos, ui.layer_id())
        .open_memory(None)
        .kind(egui::PopupKind::Menu)
        .width(width)
        .frame(
            egui::Frame::new()
                .fill(color("groupCallMenuBg"))
                .corner_radius(6.)
                .inner_margin(egui::Margin::symmetric(0, 8)),
        )
        .show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for (intent, icon, title) in rows {
                let (r, hit) = ui.allocate_exact_size(vec2(width, 34.), Sense::click());
                if hit.hovered() || hit.has_focus() {
                    ui.painter()
                        .rect_filled(r, 0., color("groupCallMenuBgOver"));
                }
                paint_icon(
                    ui.painter(),
                    &app.assets.menu[&icon],
                    Rect::from_center_size(r.left_center() + vec2(27., 0.), Vec2::splat(24.)),
                    color("mediaviewMenuFg"),
                );
                ui.painter().text(
                    r.left_center() + vec2(54., 0.),
                    Align2::LEFT_CENTER,
                    language::text(title),
                    FontId::proportional(13.),
                    fg,
                );
                if hit.clicked() || hit.secondary_clicked() {
                    *result = Some(intent);
                    ui.close();
                }
            }
        });
    true
}

fn metadata(ui: &Ui, app: &RAyugramApp, g: &Gallery, r: Rect, out: &mut Option<Intent>) -> f32 {
    let ink = color("mediaviewControlFg");
    let owner = g.visiting.as_ref().map(|v| v.target.owner);
    let name = match g.visiting.as_deref() {
        Some(v) if v.target.owner == Owner::Bot => v.name.as_str(),
        Some(_) => "",
        None => app
            .profile
            .as_ref()
            .map_or(app.account.name.as_str(), |p| &p.name),
    };
    let header = if g.total > 1 {
        format!("Фотография {} из {}", g.index + 1, g.total)
    } else {
        match owner {
            Some(Owner::Bot) => crate::telegram::settings_security::labels::tr(
                "lng_mediaview_profile_photo",
                "Фото профиля",
            ),
            Some(Owner::Channel) => crate::telegram::settings_security::labels::tr(
                "lng_mediaview_channel_photo",
                "Фото канала",
            ),
            Some(Owner::Group) => crate::telegram::settings_security::labels::tr(
                "lng_mediaview_group_photo",
                "Фото группы",
            ),
            None => "Фотография",
        }
        .into()
    };
    let title = ui.painter().text(
        r.left_bottom() + vec2(14., -47.),
        Align2::LEFT_TOP,
        header,
        semibold(13.),
        ink,
    );
    let mut x = title.right();
    let at = r.left_bottom() + vec2(14., -26.);
    let date_x = if name.is_empty() {
        at.x
    } else {
        let label = chats::ellipsize(ui, name, FontId::proportional(13.), r.width() / 3.);
        let from = text_link(ui, "userpic-name", at, &label, ink, true);
        if from.clicked() {
            *out = Some(Intent::Profile);
        }
        from.rect.right() + 5.
    };
    if let Some(p) = g.current().map(|e| &e.photo)
        && let Some(time) = crate::telegram::clock::local_time(i64::from(p.date))
    {
        let today = chrono::Local::now().date_naive();
        let day = match (today - time.date_naive()).num_days() {
            0 => "сегодня".into(),
            1 => "вчера".into(),
            _ => time.format("%d.%m.%Y").to_string(),
        };
        let prefix = if name.is_empty() { "" } else { "•  " };
        let mut date = format!("{prefix}{day} в {}", time.format("%-H:%M"));
        if p.dc_id > 0 {
            date.push_str(&format!(", DC{}", p.dc_id));
        }
        let p = pos2(date_x, at.y);
        let text = chats::ellipsize(
            ui,
            &date,
            FontId::proportional(13.),
            (r.right() - p.x - 145.).max(0.),
        );
        x = x.max(
            text_link(ui, "userpic-date", p, &text, ink, false)
                .rect
                .right(),
        );
    }
    x - r.left() + 11.
}

// Media::View::GroupThumbs reserves one animation slot on each side.
fn radius(available: f32) -> usize {
    (((available - (160. + 24.) - 2. * 62.) / (2. * 62.)).floor() as usize).max(1)
}
fn thumbnail(center: Pos2, offset: i32, w: f32) -> Rect {
    if offset == 0 {
        return Rect::from_center_size(center, vec2(w, 80.));
    }
    let shift =
        offset.signum() as f32 * (w / 2. + 12. + 3. + 28. + (offset.abs() - 1) as f32 * 62.);
    Rect::from_center_size(center + vec2(shift, 0.), vec2(56., 80.))
}

fn strip(ui: &Ui, g: &mut Gallery, r: Rect, skip: f32, out: &mut Option<Intent>) {
    g.radius = radius(r.width() - skip * 2.);
    if g.items.len() <= 1 {
        return;
    }
    let center = r.center_bottom() - vec2(0., 54.);
    let width = g.current().and_then(|e| e.texture()).map_or(80., |tex| {
        let s = tex.size_vec2();
        (s.x / s.y * 80.).clamp(1., 160.)
    });
    for i in g.index.saturating_sub(g.radius)..(g.index + g.radius + 1).min(g.items.len()) {
        let item = &g.items[i];
        let target = thumbnail(center, i as i32 - g.index as i32, width);
        let id = ui.scope_id().with(("avatar-thumb", item.photo.id));
        let duration = crate::ui::power::interface_duration(ui.ctx(), 0.15);
        let x = ui
            .ctx()
            .animate_value_with_time(id.with("x"), target.center().x, duration);
        let w = ui
            .ctx()
            .animate_value_with_time(id.with("w"), target.width(), duration);
        let area = Rect::from_center_size(pos2(x, center.y), vec2(w, 80.));
        let response = ui.interact(area, id, Sense::click());
        if let Some(texture) = item.texture() {
            let size = texture.size_vec2();
            let scale = (area.width() / size.x).max(area.height() / size.y);
            let uv = Rect::from_center_size(pos2(0.5, 0.5), area.size() / size / scale);
            let alpha = if i == g.index || response.hovered() {
                255
            } else {
                179
            };
            ui.painter()
                .image(texture.id(), area, uv, Color32::from_white_alpha(alpha));
        }
        if i != g.index
            && response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
        {
            *out = Some(Intent::Move(i));
        }
    }
}

fn keys(ui: &Ui, g: &mut Gallery, out: &mut Option<Intent>) {
    ui.input(|i| {
        if i.key_pressed(Key::Escape) {
            *out = Some(Intent::Close);
        } else if i.key_pressed(Key::ArrowLeft) && g.index > 0 {
            *out = Some(Intent::Move(g.index - 1));
        } else if i.key_pressed(Key::ArrowRight) && g.index + 1 < g.items.len() {
            *out = Some(Intent::Move(g.index + 1));
        } else if i.key_pressed(Key::Delete) && g.can_remove() {
            *out = Some(Intent::Remove);
        } else if i.modifiers.command && i.key_pressed(Key::S) {
            *out = Some(Intent::Download(true));
        } else if i.events.iter().any(|e| matches!(e, egui::Event::Copy))
            || i.modifiers.command && i.key_pressed(Key::C)
        {
            *out = Some(Intent::Copy);
        }
        let dy = if i.modifiers.ctrl {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::MouseWheel { delta, .. } => Some(delta.y),
                    _ => None,
                })
                .sum::<f32>()
        } else {
            0.
        };
        if dy > 0. || i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals) {
            g.zoom = (g.zoom + 1).min(6);
        }
        if dy < 0. || i.key_pressed(Key::Minus) {
            g.zoom = (g.zoom - 1).max(-3);
        }
        if i.modifiers.command && i.key_pressed(Key::Num0) {
            g.zoom = 0;
        }
    });
}

fn picture(
    ui: &mut Ui,
    g: &mut Gallery,
    r: Rect,
    preview: Option<&egui::TextureHandle>,
) -> Option<Pos2> {
    #[cfg(windows)]
    if let Some((frames, duration, started)) = g.motion.as_mut() {
        let t = started.elapsed().as_secs_f32() % *duration;
        if frames.update(ui.ctx(), t).is_err() {
            g.motion = None;
            g.clip_error = true;
        } else {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
    }
    let entry = g.current()?;
    let image = entry
        .texture()
        .or(preview.filter(|_| Some(entry.photo.id) == g.active));
    #[cfg(windows)]
    let image = g.motion.as_ref().and_then(|(f, ..)| f.handle()).or(image);
    let Some(tex) = image else {
        return None;
    };
    let size = tex.size_vec2();
    let rotated = if g.rotate % 2 == 0 {
        size
    } else {
        vec2(size.y, size.x)
    };
    let mut scale = (r.width() / rotated.x).min(r.height() / rotated.y);
    if entry.image.is_some() {
        scale = scale.min(1.);
    }
    scale *= 1.25_f32.powi(g.zoom);
    let (tex_id, actual) = (tex.id(), size * scale);
    let travel = ((rotated * scale - r.size()) / 2.).max(Vec2::ZERO);
    g.pan = g.pan.clamp(-travel, travel);
    let display = Rect::from_center_size(r.center() + g.pan, rotated * scale);
    let hit = ui.interact(
        display.intersect(r),
        ui.scope_id().with("profile-picture"),
        Sense::click_and_drag(),
    );
    if hit.dragged() {
        g.pan = (g.pan + hit.drag_delta()).clamp(-travel, travel);
    }
    paint_picture(
        ui,
        r,
        Rect::from_center_size(display.center(), actual),
        tex_id,
        g.rotate,
    );
    hit.secondary_clicked()
        .then(|| hit.interact_pointer_pos().unwrap_or(display.center()))
}

pub(super) fn draw(ui: &mut Ui, app: &RAyugramApp, g: &mut Gallery, r: Rect) -> Option<Intent> {
    let backdrop = ui.interact(r, ui.scope_id().with("profile-backdrop"), Sense::click());
    ui.painter().rect_filled(r, 0., color("mediaviewBg"));
    let mut out = None;
    let id = g.owner_id(app);
    let mut anchor = picture(ui, g, r, app.avatar_for(id));
    if g.current().is_some() {
        let skip = metadata(ui, app, g, r, &mut out);
        strip(ui, g, r, skip, &mut out);
        for (visible, delta, id, label, at) in [
            (
                g.index > 0,
                -1,
                "media-prev",
                "Предыдущий",
                r.left_center() + vec2(44., 0.),
            ),
            (
                g.index + 1 < g.items.len(),
                1,
                "media-next",
                "Следующий",
                r.right_center() - vec2(44., 0.),
            ),
        ] {
            if visible && icon_button(ui, id, at, resource!("mediaview/next"), label).clicked() {
                out = Some(Intent::Move(g.index.saturating_add_signed(delta)));
            }
        }
        if icon_button(
            ui,
            "media-save",
            r.right_bottom() - vec2(115., 27.),
            resource!("mediaview/download"),
            "Скачать",
        )
        .clicked()
        {
            out = Some(Intent::Download(false));
        }
        if icon_button(
            ui,
            "media-rotate",
            r.right_bottom() - vec2(69., 27.),
            resource!("mediaview/rotate"),
            "Повернуть",
        )
        .clicked()
        {
            out = Some(Intent::Rotate);
        }
        let more = icon_button(
            ui,
            "media-more",
            r.right_bottom() - vec2(23., 27.),
            resource!("mediaview/more"),
            "Ещё",
        );
        if more.clicked() {
            anchor = Some(more.rect.left_top());
        }
    }
    let failed = g
        .current()
        .and_then(|e| e.error.as_deref())
        .or(g.failure.as_deref());
    #[cfg(windows)]
    let failed = failed.or(g.clip_error.then_some("Не удалось воспроизвести видео."));
    if let Some(msg) = failed.or_else(|| g.exporter.feedback()) {
        let bg = Rect::from_center_size(
            r.center(),
            vec2(
                (r.width() - 48.).min(480.),
                if failed.is_some() { 82. } else { 50. },
            ),
        );
        ui.painter().rect_filled(bg, 8., color("mediaviewBg"));
        let label = chats::ellipsize(ui, msg, FontId::proportional(14.), bg.width() - 24.);
        ui.painter().text(
            bg.center_top() + vec2(0., 25.),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(14.),
            Color32::WHITE,
        );
        if failed.is_some() {
            let b = Rect::from_center_size(bg.center_bottom() - vec2(0., 23.), vec2(132., 36.));
            let retry = ui
                .interact(b, ui.scope_id().with("retry-photo"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.painter().text(
                b.center(),
                Align2::CENTER_CENTER,
                "Повторить",
                semibold(14.),
                color("windowActiveTextFg"),
            );
            if retry.clicked() {
                out = Some(Intent::Retry);
            }
        }
    } else if g.current().is_none_or(|e| e.image.is_none()) {
        egui::Spinner::new()
            .color(Color32::WHITE)
            .paint_at(ui, Rect::from_center_size(r.center(), Vec2::splat(36.)));
    }
    if !menu(ui, app, g, anchor, &mut out) {
        if backdrop.clicked() {
            out = Some(Intent::Close);
        }
        keys(ui, g, &mut out);
    }
    out
}
