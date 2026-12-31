use super::*;
use crate::telegram::name_color::OptionColor;
use crate::ui::{ayu_settings, chats, language::text, peer_info, power, profile_badges, widgets};

pub(in crate::ui) fn palette(option: &OptionColor, profile: bool) -> Vec<Color32> {
    if !profile && let Some(key) = BASIC.get(option.id as usize) {
        return vec![color(key)];
    }
    option.colors(is_dark()).iter().copied().map(rgb).collect()
}

pub(in crate::ui) fn name_palette(c: &Catalog, value: &Current) -> Vec<Color32> {
    if let Some(g) = value.gift.as_ref() {
        let colors = g.colors(is_dark());
        if !colors.is_empty() {
            return colors.iter().copied().take(3).map(rgb).collect();
        }
    }
    let id = value.color.unwrap_or(c.default_name);
    if let Some(v) = c.name.iter().find(|o| o.id == id) {
        let colors = palette(v, false);
        if !colors.is_empty() {
            return colors;
        }
    }
    vec![color(BASIC[id as usize % BASIC.len()])]
}

pub(in crate::ui) fn indicator(ui: &Ui, app: &App, center: Pos2, fallback: Color32) {
    let Some(c) = app.name_color.catalog.as_ref() else {
        return;
    };
    let name = name_palette(c, &c.current_name);
    let r = Rect::from_center_size(center, Vec2::splat(20.));
    paint_swatch(ui.painter(), r, &name);
    if name.len() > 1 {
        ui.painter().circle_filled(center, 3., Color32::WHITE);
    }
    let p = &c.current_profile;
    let gift = p.gift.as_ref();
    let profile = gift
        .and_then(|g| g.light.first())
        .map(|v| vec![rgb(*v)])
        .or_else(|| {
            c.profile
                .iter()
                .find(|o| Some(o.id) == p.color)
                .map(|v| palette(v, true))
        });
    if let Some(colors) = profile {
        let r = r.translate(vec2(-16., 0.));
        ui.painter().circle_filled(r.center(), 11., color("boxBg"));
        paint_swatch(ui.painter(), r, &colors);
        if let Some(g) = gift
            && !app.ayu.hide_premium_statuses
        {
            app.emoji_panel.media.paint_inline_preview(
                ui,
                g.model,
                r.shrink(2.),
                power::effective(ui.ctx()).emoji_chat,
                fallback,
            );
        }
    }
}

pub(super) fn draw(ui: &mut Ui, app: &App, c: &Catalog, d: &Draft, tab: Tab) {
    if tab == Tab::Profile {
        cover(ui, app, c, d)
    } else {
        message(ui, app, c, d)
    }
}

fn avatar(ui: &mut Ui, app: &App, c: &Catalog, r: Rect) {
    widgets::avatar(
        ui,
        r,
        app.avatars.get(&app.account.id),
        app.display_text(&c.name_preview),
        app.account.id,
    );
}

fn cover(ui: &mut Ui, app: &App, c: &Catalog, d: &Draft) {
    let r = space(ui, 184.);
    if !ui.is_rect_visible(r) {
        return;
    }
    let p = &d.value;
    let gift = p.gift.as_ref();
    let colors = gift
        .map(|g| g.light.as_slice())
        .or_else(|| {
            c.profile
                .iter()
                .find(|o| Some(o.id) == p.color)
                .map(|o| o.background(is_dark()))
        })
        .unwrap_or_default();
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(r));
    inner.set_clip_rect(r.intersect(ui.clip_rect()));
    let ui = &mut inner;
    let edge = colors.get(1).or_else(|| colors.first()).copied().map(rgb);
    let center = r.center_top() + vec2(0., 64.);
    if let Some(bg) = edge {
        peer_info::gradient(ui, r, rgb(colors[0]), bg);
    } else {
        ui.painter().rect_filled(r, 0., color("windowBgOver"));
    }
    if !app.ayu.streamer_mode
        && let Some(id) = gift.map(|g| g.pattern).or(p.background_emoji)
        && let Some(pattern) = app.emoji_panel.media.background_frame(id)
    {
        let fg = gift
            .and_then(|g| g.light.get(2))
            .and_then(|&p| edge.map(|e| peer_info::pattern_ink(rgb(p), e)))
            .unwrap_or(Color32::from_black_alpha(65));
        for (delta, side) in peer_info::cover_pattern_points() {
            let rect = Rect::from_center_size(center + delta, Vec2::splat(side));
            let alpha =
                (1. - delta.length() / 160.).max(0.) * (1. - ((delta.y - 48.) / 56.).clamp(0., 1.));
            paint_icon(ui.painter(), pattern, rect, fg.gamma_multiply(0.5 * alpha));
        }
    }
    let photo = Rect::from_center_size(center, Vec2::splat(80.));
    avatar(ui, app, c, photo);
    if !app.ayu.disable_stories && !app.ayu.streamer_mode {
        // The color editor shows a sample story outline even without a live story.
        let ring = crate::media::stories::StoryCounts {
            total: 1,
            unread: 1,
            live: false,
        };
        peer_info::profile_outline(
            ui,
            photo,
            ring,
            edge.filter(|_| d.selected.is_some() || gift.is_none()),
        );
    }
    let fg = if edge.is_some() {
        Color32::WHITE
    } else {
        color("windowBoldFg")
    };
    let sub = gift
        .and_then(|g| g.light.get(3))
        .copied()
        .map(rgb)
        .unwrap_or_else(|| {
            if edge.is_some() {
                Color32::from_white_alpha(205)
            } else {
                color("windowSubTextFg")
            }
        });
    let doc = gift.map(|g| g.model).or_else(|| {
        app.profile
            .as_ref()?
            .emoji_status
            .filter(|(s, _)| s.collectible.is_none())?;
        ayu_settings::profile_status(app)
    });
    let badge = profile_badges::current(app);
    let show_status = (c.premium || doc.is_some()) && !app.ayu.hide_premium_statuses;
    let extra = if show_status { 22. } else { 0. } + if badge.is_some() { 22. } else { 0. };
    let (title, width) = appearance::elided_text(
        ui,
        app.display_text(&c.name_preview),
        semibold(14.),
        fg,
        r.width() - 34. - extra,
    );
    let name = center + vec2(-(width + extra) * 0.5, 60.);
    ui.painter()
        .text(name, Align2::LEFT_CENTER, title, semibold(14.), fg);
    let mut target = Rect::from_center_size(name + vec2(width + 12., 0.), Vec2::splat(20.));
    if show_status {
        if let Some(doc) = doc {
            app.emoji_panel.media.paint_inline_preview(
                ui,
                doc,
                target,
                power::effective(ui.ctx()).emoji_chat,
                fg,
            );
        } else {
            let icon =
                assets::load_adaptive_mask(ui.ctx(), "cover-premium", resource!("profile_premium"));
            paint_icon(
                ui.painter(),
                &icon,
                target.shrink(1.),
                if edge.is_some() {
                    fg
                } else {
                    color("profileVerifiedCheckBg")
                },
            );
        }
        target = target.translate(vec2(22., 0.));
    }
    if let Some(badge) = badge {
        profile_badges::draw(ui, app, &badge, target, sub);
    }
    if let Some((status, _)) = app
        .profile
        .as_ref()
        .and_then(|p| crate::telegram::profile::presence_text(&p.presence, chrono::Local::now()))
    {
        ui.painter().text(
            center + vec2(0., 80.),
            Align2::CENTER_CENTER,
            status,
            FontId::proportional(13.),
            sub,
        );
    }
}

fn message(ui: &mut Ui, app: &App, c: &Catalog, d: &Draft) {
    let colors = name_palette(c, &d.value);
    let accent = d
        .value
        .collectible
        .and_then(|value| match value {
            PeerNameColor::Collectible { light, dark } => Some(rgb(if is_dark() {
                dark.unwrap_or(light)
            } else {
                light
            })),
            _ => None,
        })
        .unwrap_or(colors[0]);
    let size = ui.available_width();
    let body = color("historyTextInFg");
    let width = (size - 90.).max(40.);
    let g = ui.painter().layout(
        text("Выбранным цветом выделяются Ваше имя и ответы на Ваши сообщения.").into_owned(),
        FontId::proportional(13.),
        body,
        width,
    );
    let r = space(ui, (94. + g.size().y).max(130.));
    if !ui.is_rect_visible(r) {
        return;
    }
    appearance::paint_wallpaper(ui, &app.appearance, &app.assets.background, r, 0.);
    let b = Rect::from_min_max(r.min + vec2(56., 8.), r.max - vec2(17., 8.));
    avatar(
        ui,
        app,
        c,
        Rect::from_center_size(b.left_bottom() + vec2(-25., -16.), Vec2::splat(32.)),
    );
    let p = ui.painter_at(r);
    p.rect_filled(b, 16., color("msgInBg"));
    let (name, _) = appearance::elided_text(
        ui,
        app.display_text(&c.name_preview),
        semibold(13.),
        accent,
        width,
    );
    p.text(
        b.min + vec2(11., 16.),
        Align2::LEFT_CENTER,
        &name,
        semibold(13.),
        accent,
    );
    let q = Rect::from_min_size(b.min + vec2(11., 28.), vec2((b.width() - 22.).max(5.), 40.));
    let qp = p.with_clip_rect(q);
    chats::paint_quote_style(
        &qp,
        app,
        q,
        accent,
        false,
        &colors,
        d.value.background_emoji,
    );
    qp.text(
        q.min + vec2(10., 11.),
        Align2::LEFT_CENTER,
        name,
        semibold(13.),
        accent,
    );
    qp.text(
        q.min + vec2(10., 29.),
        Align2::LEFT_CENTER,
        text("Ваше исходное сообщение"),
        FontId::proportional(13.),
        body,
    );
    p.galley(b.min + vec2(11., 72.), g, body);
    p.text(
        b.max - vec2(9., 10.),
        Align2::RIGHT_CENTER,
        chrono::Local::now().format("%-H:%M").to_string(),
        FontId::proportional(12.),
        color("msgInDateFg"),
    );
}
