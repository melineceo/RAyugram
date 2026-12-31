use super::*;

// QAbstractSlider limits one line-wheel input to one page. Keep egui's
// smoothing ratio until the tail of that wheel input has been consumed.
fn wheel_factor(body: &Ui, rect: Rect) -> f32 {
    let id = body.scope_id().with("effects-wheel");
    let event = body.input(|i| {
        i.events.iter().rev().find_map(|e| {
            if let egui::Event::MouseWheel {
                unit,
                delta,
                modifiers,
                ..
            } = e
                && delta.y != 0.
                && delta.x == 0.
                && !modifiers.any()
            {
                Some((*unit, delta.y.abs()))
            } else {
                None
            }
        })
    });
    if let Some((unit, delta)) = event {
        let ratio = if unit == egui::MouseWheelUnit::Line {
            let page = rect.height().max(1.);
            let px = crate::ui::scroll::wheel_step(page) * delta;
            if px > page { page / px } else { 1. }
        } else {
            1.
        };
        body.data_mut(|d| d.insert_temp(id, ratio));
        ratio
    } else {
        body.data(|d| d.get_temp::<f32>(id).unwrap_or(1.))
    }
}

pub(super) fn matches(search: &EmojiSearch, effect: &Effect) -> bool {
    !search.active()
        || emoji::find(&effect.emoji).is_some_and(|i| {
            search
                .plain_matches
                .contains(&emoji::keywords::base(i.index))
        })
}

fn cell(
    ui: &mut Ui,
    app: &mut App,
    row: &Arc<Effect>,
    area: Rect,
    animated: bool,
    strip: bool,
) -> Pick {
    if !ui.is_rect_visible(area) {
        return None;
    }
    let sticker = row.around.is_none();
    let key = ui.scope_id().with(("effect", row.id));
    let hit = button(ui, area, key);
    let center = area.center();
    let zoom = ui.ctx().animate_bool_with_time(
        key.with("zoom"),
        hit.hovered(),
        power::interface_duration(ui.ctx(), 0.12),
    );
    if hit.hovered() && !strip {
        ui.painter()
            .rect_filled(area.shrink(1.), 6., color("windowBgOver"));
    }
    let side = if sticker {
        40.
    } else if strip {
        24. + zoom * 6.
    } else {
        24.
    };
    let rect = Rect::from_center_size(center, Vec2::splat(side));
    // Plain emoji can be shown immediately while the animated document
    // downloads. Only the sticker tiles need Telegram's vector outline.
    let loaded = if sticker {
        app.emoji_panel.media.paint_grid_preview(
            ui,
            &row.sticker,
            rect,
            animated && hit.hovered(),
            Color32::WHITE,
            Library::STICKER_RADIUS,
        )
    } else {
        app.emoji_panel.media.paint_preview(
            ui,
            &row.sticker,
            rect,
            animated && hit.hovered(),
            Color32::WHITE,
        )
    };
    if (sticker || !loaded)
        && let Some(code) = emoji::find(&row.emoji)
    {
        let at = if sticker {
            center + vec2(13., 12.)
        } else {
            center
        };
        emoji::paint_emoji(
            ui.painter(),
            code.index,
            Rect::from_center_size(at, Vec2::splat(if sticker { 18. } else { 22. })),
            Color32::WHITE,
        );
    }
    if row.premium && !app.account.premium && !app.ayu.local_premium {
        let at = rect.left_bottom() + vec2(3., -3.);
        ui.painter().circle_filled(at, 6., color("windowBgOver"));
        let lock = assets::load_adaptive_mask(
            ui.ctx(),
            "effect-premium-lock",
            resource!("chat/mini_lock"),
        );
        assets::paint_icon(
            ui.painter(),
            &lock,
            Rect::from_center_size(at, lock.size_vec2()),
            color("premiumButtonFg"),
        );
    }
    (hit.clicked() || hit.secondary_clicked()).then(|| (Arc::clone(row), center))
}

impl Panel {
    pub(super) fn strip(&mut self, ui: &mut Ui, app: &mut App, r: Rect, cols: usize) -> Pick {
        ui.painter().rect_filled(r, 20., color("windowBg"));
        text(
            ui,
            tr("lng_effect_add_title", "Добавить анимированный эффект"),
            r.center_top() + vec2(0., 10.),
            Align2::CENTER_CENTER,
            FontId::proportional(11.),
            color("windowSubTextFg"),
        );
        let x = r.center().x - CELL * cols as f32 / 2.;
        let slot = |n: usize| {
            Rect::from_min_size(pos2(x + CELL * n as f32, r.top() + 24.), Vec2::splat(CELL))
        };
        let expand = self.regular.len() > cols || !self.stickers.is_empty();
        let count = cols.saturating_sub(usize::from(expand));
        let animated = power::effective(ui.ctx()).emoji_reactions && self.preview.is_none();
        let mut chosen = None;
        for (n, row) in self.regular.iter().take(count).enumerate() {
            if let Some(pick) = cell(ui, app, row, slot(n), animated, true) {
                chosen = Some(pick);
            }
        }
        if expand {
            let s = slot(count);
            let hit = button(ui, s, ui.scope_id().with("more-effects"));
            icon(
                ui,
                s.center(),
                "reaction-expand-round",
                resource!("chat/reactions_round_big"),
                color(if hit.hovered() {
                    "windowBgOver"
                } else {
                    "windowBgRipple"
                }),
            );
            icon(
                ui,
                s.center(),
                "reaction-expand-arrow",
                resource!("chat/reactions_expand_panel"),
                color("windowSubTextFg"),
            );
            if hit.clicked() || hit.secondary_clicked() {
                self.opened = Some(Instant::now());
                ui.ctx().request_repaint();
            }
        }
        chosen
    }

    fn update_filter(&mut self, app: &App) {
        let panel = &app.emoji_panel;
        self.revision = panel.dictionary_generation;
        if let Some(group) = self.search.group.and_then(|n| panel.groups.get(n)) {
            // Categories are explicit sets, not the truncated keyword suggestions.
            self.search.plain_matches = group
                .emoticons
                .iter()
                .filter_map(|e| emoji::find(e).map(|v| emoji::keywords::base(v.index)))
                .collect();
        } else {
            self.search.group = None;
            self.search
                .refresh_plain_results(&panel.words, &panel.groups);
        }
    }

    pub(super) fn grid(&mut self, ui: &mut Ui, app: &mut App, rect: Rect, layout: Layout) -> Pick {
        let mut visible = rect;
        if let Some(opened) = self.opened {
            let elapsed = opened.elapsed();
            let duration = power::interface_duration(ui.ctx(), 0.300);
            let t = if duration > 0. {
                (elapsed.as_secs_f32() / duration).min(1.)
            } else {
                1.
            };
            if t < 1. {
                let trim = (rect.height() - 60.).max(0.) * (1. - t).powi(3);
                if layout.above {
                    visible.min.y += trim;
                } else {
                    visible.max.y -= trim;
                }
                ui.ctx().request_repaint_after(Duration::from_millis(16));
            }
        }
        ui.painter().rect_filled(visible, 8., color("windowBg"));
        let mut body = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("effects-grid")
                .max_rect(rect),
        );
        body.shrink_clip_rect(visible);
        body.spacing_mut().item_spacing = Vec2::ZERO;
        let mut pick = None;
        let animated = power::effective(ui.ctx()).emoji_reactions && self.preview.is_none();
        use crate::ui::scroll;
        let mut scroll =
            scroll::vertical(&body, ("items", self.opened), false).auto_shrink([false, false]);
        let factor = wheel_factor(&body, rect);
        scroll = scroll.wheel_scroll_multiplier(vec2(1., factor));
        if self.preview.is_some() {
            scroll = scroll.scroll_source(egui::scroll_area::ScrollSource::NONE);
        }
        let output = scroll.show(&mut body, |ui| {
            let min = ui.next_widget_position();
            let area = Rect::from_min_size(min, rect.size());
            let panel = &mut app.emoji_panel;
            let mut search_area = area;
            let changed = avatar::search_field(
                ui,
                &mut self.search,
                &panel.groups,
                &mut panel.media,
                &mut search_area,
                "send-effects-filter",
                vec2(8., 10.),
            );
            if changed || self.revision != panel.dictionary_generation {
                self.update_filter(app);
            }
            let columns = layout.columns;
            let x = area.center().x - (columns as f32) * CELL / 2.;
            let mut y = min.y + 50.;
            let mut count = 0;
            for row in self.regular.iter().filter(|row| matches(&self.search, row)) {
                let r = Rect::from_min_size(
                    pos2(
                        x + CELL * (count % columns) as f32,
                        y + CELL * (count / columns) as f32,
                    ),
                    Vec2::splat(CELL),
                );
                count += 1;
                if let Some(clicked) = cell(ui, app, row, r, animated, false) {
                    pick = Some(clicked);
                }
            }
            y += count.div_ceil(columns) as f32 * CELL;
            let active = self
                .stickers
                .iter()
                .filter(|row| matches(&self.search, row));
            if active.clone().next().is_some() {
                let width = (area.width() - 22.).max(1.);
                let columns = ((width / 48.).floor() as usize).max(1);
                let side = (width / columns as f32).floor().max(1.);
                let x = area.center().x - side * columns as f32 / 2.;
                text(
                    ui,
                    tr("lng_effect_stickers_title", "Эффекты стикеров"),
                    pos2(x + 2., y + 26.),
                    Align2::LEFT_CENTER,
                    FontId::proportional(13.),
                    color("windowSubTextFg"),
                );
                y += 40.;
                let mut n = 0;
                for row in active {
                    let r = Rect::from_min_size(
                        pos2(
                            x + side * (n % columns) as f32,
                            y + side * (n / columns) as f32,
                        ),
                        Vec2::splat(side),
                    );
                    n += 1;
                    if let Some(clicked) = cell(ui, app, row, r, animated, false) {
                        pick = Some(clicked);
                    }
                }
                y += n.div_ceil(columns) as f32 * side;
            } else if count == 0 {
                text(
                    ui,
                    tr("lng_effect_none", "Эффекты не найдены."),
                    area.center(),
                    Align2::CENTER_CENTER,
                    FontId::proportional(13.),
                    color("windowSubTextFg"),
                );
            }
            ui.expand_to_include_rect(Rect::from_min_size(min, vec2(area.width(), y - min.y + 8.)));
        });
        if self.preview.is_none() {
            scroll::overlay(&body, &output, scroll::Kind::Emoji);
        }
        pick
    }
}
