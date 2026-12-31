//! Layout of the self-user EditPeerColorBox. The header and apply bar
//! stay fixed while the examples and gift grid share the scroll viewport.
use super::*;
use crate::ui::language::text;

pub(super) enum Action {
    Wait,
    Close,
    Retry,
    Apply(Change),
    Premium,
    Topup(i64),
}

fn header(ui: &mut Ui) -> bool {
    heading(ui, "Предпросмотр цвета")
}

pub(in crate::ui) fn heading(ui: &mut Ui, title: &str) -> bool {
    let r = space(ui, 48.);
    join::heading(ui, r, &text(title));
    let area = Rect::from_center_size(r.right_center() - vec2(24., 0.), Vec2::splat(48.));
    let x = hit(ui, area, "close");
    let icon =
        assets::load_adaptive_mask(ui.ctx(), "appearance-close", resource!("info/info_close"));
    paint_icon(
        ui.painter(),
        &icon,
        area.shrink(12.),
        color(if x.hovered() {
            "menuIconFgOver"
        } else {
            "menuIconFg"
        }),
    );
    x.clicked()
}

fn switch(ui: &mut Ui, tab: &mut Tab) {
    let r = space(ui, 54.);
    let pill = Rect::from_center_size(r.center() - vec2(0., 3.), vec2(154., 36.));
    ui.painter().rect_stroke(
        pill,
        18.,
        (1., color("windowBgOver")),
        egui::StrokeKind::Inside,
    );
    for (i, (which, offset, width, title)) in [
        (Tab::Profile, -30., 86., "Профиль"),
        (Tab::Name, 46., 52., "Имя"),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = Rect::from_center_size(pill.center() + vec2(offset, 0.), vec2(width, 28.));
        let resp = hit(ui, rect, ("switch", i));
        if resp.clicked() {
            *tab = which;
        }
        let selected = *tab == which;
        if selected || resp.hovered() {
            ui.painter().rect_filled(
                rect,
                14.,
                color("windowBgOver").gamma_multiply(if selected { 1. } else { 0.6 }),
            );
        }
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            text(title),
            semibold(13.),
            color(if selected {
                "windowActiveTextFg"
            } else {
                "windowSubTextFg"
            }),
        );
    }
}

fn palette(ui: &mut Ui, c: &Catalog, tab: Tab, d: &mut Draft) {
    let selected = d.value.color.filter(|_| d.value.gift.is_none());
    if let Some(id) = color_grid(ui, c, tab, selected) {
        d.choose_color(tab, Some(id));
    }
}

pub(in crate::ui) fn color_grid(
    ui: &mut Ui,
    c: &Catalog,
    tab: Tab,
    mut current: Option<i32>,
) -> Option<i32> {
    let mut selection = None;
    let profile = tab == Tab::Profile;
    let (options, columns, size, selected) = if profile {
        (&c.profile, 8usize, 30., c.current_profile.color)
    } else {
        (&c.name, 7usize, 36., c.current_name.color)
    };
    let list = options
        .iter()
        .filter(|v| !v.hidden || selected == Some(v.id))
        .collect::<Vec<_>>();
    let rows = list.len().div_ceil(columns);
    if rows == 0 {
        return None;
    }
    let r = space(ui, 26. + rows as f32 * (size + 13.) - 13.);
    let step = (r.width() - 34. + 13.) / columns as f32;
    let side = (step - 13.).min(size).max(10.);
    let base = r.center_top() + vec2(-step * (columns - 1) as f32 / 2., 13. + size / 2.);
    for (i, v) in list.into_iter().enumerate() {
        let point = base
            + vec2(
                (i % columns) as f32 * step,
                (i / columns) as f32 * (size + 13.),
            );
        let rect = Rect::from_center_size(point, Vec2::splat(side));
        let choose = hit(ui, rect.expand(4.), ("swatch", profile, v.id));
        if choose.clicked() {
            current = Some(v.id);
            selection = current;
        }
        let colors = sample::palette(v, profile);
        paint_swatch(ui.painter(), rect, &colors);
        if Some(v.id) == current
            || choose.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Tab))
        {
            ui.painter()
                .circle_stroke(point, side * 0.5 - 3., (2., color("boxBg")));
        }
    }
    selection
}

fn divider(ui: &mut Ui, h: f32, caption: &str, link: bool) -> bool {
    let r = space(ui, h);
    appearance::paint_divider(ui, r);
    let fg = color("windowSubTextFg");
    let label = ui.painter().layout(
        text(caption).into_owned(),
        FontId::proportional(13.),
        fg,
        (r.width() - 44.).max(1.),
    );
    ui.painter_at(r.shrink2(vec2(0., 1.)))
        .galley(r.min + vec2(22., 9.), label, fg);
    if !link {
        return false;
    }
    let link_rect = ui.painter().text(
        r.left_bottom() + vec2(22., -24.),
        Align2::LEFT_CENTER,
        text("Изменить ›"),
        FontId::proportional(13.),
        color("windowActiveTextFg"),
    );
    let resp = hit(ui, link_rect.expand(2.), "switch-name");
    if resp.hovered() {
        ui.painter().hline(
            link_rect.x_range(),
            link_rect.bottom(),
            (1., color("windowActiveTextFg")),
        );
    }
    resp.clicked()
}

fn emoji_row(ui: &mut Ui, app: &App, d: &Draft) -> Option<Pos2> {
    let r = space(ui, 48.);
    let button = hit(ui, r, "pattern");
    if button.hovered() {
        ui.painter().rect_filled(r, 0., color("windowBgOver"));
    }
    let fg = color("lightButtonFg");
    let icon = assets::load_adaptive_mask(
        ui.ctx(),
        "name-pattern",
        resource!("settings/premium/features/feature_color_names"),
    );
    paint_icon(
        ui.painter(),
        &icon,
        Rect::from_center_size(r.left_center() + vec2(32., 0.), Vec2::splat(24.)),
        fg,
    );
    ui.painter().text(
        r.left_center() + vec2(60., 0.),
        Align2::LEFT_CENTER,
        text("Фоновый эмодзи"),
        FontId::proportional(14.),
        fg,
    );
    if let Some(id) = d.value.background_emoji {
        let rect = Rect::from_center_size(r.right_center() - vec2(30., 0.), Vec2::splat(22.));
        app.emoji_panel.media.paint_inline_preview(
            ui,
            id,
            rect,
            crate::ui::power::effective(ui.ctx()).emoji_panel,
            fg,
        );
    } else {
        ui.painter().text(
            r.right_center() - vec2(20., 0.),
            Align2::RIGHT_CENTER,
            text("Нет"),
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
    }
    button
        .clicked()
        .then_some(pos2(r.right() + 17., r.center().y - 19.))
}

fn content(ui: &mut Ui, app: &mut App, c: &Catalog, editor: &mut Editor) {
    let tab = editor.tab;
    let d = if tab == Tab::Name {
        &mut editor.name
    } else {
        &mut editor.profile
    };
    let mut change_tab = false;
    sample::draw(ui, app, c, d, tab);
    palette(ui, c, tab, d);
    if tab == Tab::Name {
        divider(
            ui,
            73.,
            "В этот цвет будет окрашено Ваше имя, а также отправленные Вами ссылки и цитаты Ваших сообщений в ответах.",
            false,
        );
    }
    if tab == Tab::Profile || d.value.gift.is_none() {
        if let Some(anchor) = emoji_row(ui, app, d) {
            editor.picker = Some(anchor);
        }
    }
    if tab == Tab::Profile {
        if d.reset {
            let r = space(ui, 44.);
            let reset = hit(ui, r, "reset-cover");
            if reset.hovered() {
                ui.painter().rect_filled(r, 0., color("windowBgOver"));
            }
            ui.painter().text(
                r.left_center() + vec2(22., 0.),
                Align2::LEFT_CENTER,
                text("Сбросить цвет профиля"),
                FontId::proportional(14.),
                color("lightButtonFg"),
            );
            if reset.clicked() {
                d.choose_color(tab, None);
            }
        }
        change_tab = divider(
            ui,
            78.,
            "Вы можете изменить цвет своего имени и оформление ответов на Ваши сообщения.",
            true,
        );
    } else {
        divider(
            ui,
            55.,
            "Вы можете выделить ответы на Ваши сообщения с помощью эмодзи на фоне.",
            false,
        );
    }
    editor.gifts.show(ui, app, tab, d);
    if change_tab {
        editor.tab = Tab::Name;
    }
}

pub(in crate::ui) fn primary(ui: &mut Ui, label: &str, locked: bool, enabled: bool) -> bool {
    let r = space(ui, 66.).shrink2(vec2(22., 12.));
    let button = hit(ui, r, "apply-style");
    let fg = color("activeButtonFg");
    let bg = color(if button.hovered() && enabled {
        "activeButtonBgOver"
    } else {
        "activeButtonBg"
    });
    ui.painter()
        .rect_filled(r, 4., if enabled { bg } else { bg.gamma_multiply(0.65) });
    if !enabled {
        egui::Spinner::new()
            .color(fg)
            .paint_at(ui, Rect::from_center_size(r.center(), Vec2::splat(20.)));
        return false;
    }
    let text_area = ui.painter().text(
        r.center() + vec2(if locked { 9. } else { 0. }, 0.),
        Align2::CENTER_CENTER,
        text(label),
        semibold(13.),
        fg,
    );
    if locked {
        let icon = assets::load_adaptive_mask(
            ui.ctx(),
            "style-premium-lock",
            resource!("emoji/premium_lock"),
        );
        paint_icon(
            ui.painter(),
            &icon,
            Rect::from_center_size(text_area.left_center() - vec2(12., 0.), Vec2::splat(18.)),
            fg,
        );
    }
    button.clicked()
}

fn alert(ui: &mut Ui, error: &str) {
    let fg = color("boxTextFgError");
    let g = ui.painter().layout(
        error.to_owned(),
        FontId::proportional(13.),
        fg,
        (ui.available_width() - 44.).max(5.),
    );
    let r = space(ui, g.size().y + 10.);
    ui.painter().galley(r.min + vec2(22., 5.), g, fg);
}

pub(super) fn show(root: &Ui, app: &mut App, state: &mut Selector) -> Action {
    let mut action = Action::Wait;
    let area = crate::ui::window::body_rect(root);
    let nested = state
        .editor
        .as_ref()
        .is_some_and(|e| e.picker.is_some() || e.gifts.confirming());
    let modal = join::dialog(root, "account-color-choice").show(root.ctx(), |ui| {
        ui.set_width(364f32.min((area.width() - 20.).max(1.)));
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if state.pending || nested {
            ui.disable();
        }
        if header(ui) {
            action = Action::Close;
        }
        let (Some(editor), Some(c)) = (&mut state.editor, &state.catalog) else {
            if let Some(error) = state.error.as_deref() {
                alert(ui, error);
                if primary(ui, "Повторить", false, true) {
                    action = Action::Retry;
                }
            } else {
                let r = space(ui, 120.);
                egui::Spinner::new()
                    .paint_at(ui, Rect::from_center_size(r.center(), Vec2::splat(28.)));
            }
            return;
        };
        switch(ui, &mut editor.tab);
        let max = (area.height() - 22. - 48. - 54. - 66.).max(30.);
        egui::ScrollArea::vertical()
            .id_salt(("account-style-scroll", editor.tab == Tab::Profile))
            .auto_shrink([false, true])
            .min_scrolled_height(max)
            .max_height(max)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                content(ui, app, c, editor);
                if let Some(error) = state.error.as_deref() {
                    alert(ui, error);
                }
            });
        let tab = editor.tab;
        let active = editor.active();
        let listing = active.selected.as_ref().and_then(|g| g.listing.clone());
        let title = if let Some(offer) = &listing {
            format!("КУПИТЬ ЗА ⭐ {}", offer.stars)
        } else if tab == Tab::Profile && active.value.gift.is_some() {
            "НОСИТЬ".to_owned()
        } else {
            "ПРИМЕНИТЬ СТИЛЬ".to_owned()
        };
        if primary(ui, &title, !c.premium, !state.pending) {
            if !c.premium {
                action = Action::Premium;
            } else if let Some(offer) = listing {
                editor.gifts.quote(app, offer);
            } else {
                action = editor.change(c).map_or(Action::Close, Action::Apply);
            }
        }
    });
    if !nested && !state.pending && modal.should_close() {
        return Action::Close;
    }
    if let (Some(editor), Some(c)) = (&mut state.editor, &state.catalog) {
        if let Some(anchor) = editor.picker {
            if let Some(selection) = picker::show(root, app, anchor) {
                let tab = editor.tab;
                if let picker::Selection::Emoji(id) = selection {
                    editor.active().choose_emoji(c, tab, id);
                }
                editor.picker = None;
            }
        }
        if let Some(buy) = editor.gifts.checkout(root, app) {
            match buy {
                gallery::Result::Applied => {
                    action = editor.change(c).map_or(Action::Close, Action::Apply)
                }
                gallery::Result::Topup(stars) => action = Action::Topup(stars),
                gallery::Result::Done => action = Action::Close,
            }
        }
    }
    action
}
