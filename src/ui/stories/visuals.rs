use super::*;
#[derive(Copy, Clone, Debug, Hash)]
pub(super) enum Symbol {
    Next,
    Previous,
    Play,
    Pause,
    Volume,
    Low,
    Mute,
    Like,
    Liked,
    Send,
    Emoji,
    Close,
    Attach,
    Share,
    Download,
    Record,
}
pub(super) fn control(
    ui: &egui::Ui,
    center: Pos2,
    area: Vec2,
    symbol: Symbol,
    description: &str,
) -> bool {
    macro_rules! png {
        ($name:literal) => {
            include_bytes!(concat!(
                "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $name,
                "@2x.png"
            ))
            .as_slice()
        };
    }
    let (name, bytes) = match symbol {
        Symbol::Next | Symbol::Previous => ("stories-next", png!("stories/next")),
        Symbol::Play => ("stories-play", png!("player/player_play")),
        Symbol::Pause => ("stories-pause", png!("player/player_pause")),
        Symbol::Low => ("stories-volume-low", png!("player/player_volume_small")),
        Symbol::Volume => ("stories-volume", png!("player/player_volume_on")),
        Symbol::Mute => ("stories-volume-off", png!("player/player_volume_off")),
        Symbol::Like => ("stories-like", png!("chat/input_like")),
        Symbol::Liked => ("stories-liked", png!("chat/input_liked")),
        Symbol::Send => ("stories-send", png!("chat/input_send")),
        Symbol::Emoji => ("stories-emoji", png!("chat/input_smile_face")),
        Symbol::Close => (
            "stories-dismiss",
            png!("mediaview/title_viewer_button_close"),
        ),
        Symbol::Record => ("stories-record", png!("chat/input_record")),
        Symbol::Attach => ("stories-attach", png!("chat/input_attach")),
        Symbol::Download => ("stories-download", png!("mediaview/download")),
        Symbol::Share => ("stories-share", png!("mediaview/viewer_share")),
    };
    let id = egui::Id::unique(("story-native-icon", name));
    let texture = ui
        .ctx()
        .data(|d| d.get_temp::<egui::TextureHandle>(id))
        .unwrap_or_else(|| {
            let t = crate::ui::assets::load_mask(ui.ctx(), name, bytes);
            ui.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
            t
        });
    let area = Rect::from_center_size(center, area);
    let response = ui
        .interact(
            area,
            ui.scope_id().with(("story-button", symbol)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, description));
    let nav = matches!(symbol, Symbol::Next | Symbol::Previous);
    let hover = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        response.hovered(),
        crate::ui::power::interface_duration(ui.ctx(), 0.15),
    );
    if response.hovered() && !nav && !matches!(symbol, Symbol::Mute | Symbol::Volume | Symbol::Low)
    {
        ui.painter().circle_filled(
            center,
            area.height().min(area.width()).min(40.) / 2.,
            Color32::from_white_alpha(30),
        );
    }
    let mut uv = Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.));
    if matches!(symbol, Symbol::Previous) {
        std::mem::swap(&mut uv.min.x, &mut uv.max.x);
    }
    let tint = match symbol {
        Symbol::Liked => Color32::from_rgb(240, 73, 91),
        Symbol::Next | Symbol::Previous => {
            Color32::from_white_alpha(((0.3 + 0.4 * hover) * 255.).round() as u8)
        }
        Symbol::Download | Symbol::Share => {
            Color32::from_white_alpha(((0.6 + 0.4 * hover) * 255.).round() as u8)
        }
        Symbol::Like | Symbol::Emoji | Symbol::Attach | Symbol::Record => {
            super::super::theme::color("groupCallMemberInactiveIcon")
        }
        _ => Color32::WHITE,
    };
    ui.painter().image(
        texture.id(),
        Rect::from_center_size(center, texture.size_vec2() / 2.),
        uv,
        tint,
    );
    if matches!(symbol, Symbol::Emoji) {
        ui.painter().circle_stroke(
            center,
            texture.size_vec2().x / 8.,
            egui::Stroke::new(1.5, tint),
        );
    }
    if nav {
        navigate_pressed(ui, &response)
    } else {
        response.clicked()
    }
}

// AyuGram moves on mouse press. A release over a newly loaded story must
// not skip another item. Also handle a complete click in a single frame.
fn navigate_pressed(ui: &egui::Ui, response: &egui::Response) -> bool {
    ui.input(|i| i.pointer.primary_pressed())
        && (response.is_pointer_button_down_on() || response.clicked())
}

pub(super) fn avatar(ui: &egui::Ui, app: &RAyugramApp, id: i64, title: &str, rect: Rect) {
    if let Some(texture) = app.avatars.get(&id) {
        egui::Image::new(texture)
            .corner_radius(egui::CornerRadius::same((rect.width() / 2.).ceil() as u8))
            .paint_at(ui, rect);
    } else {
        app.request_avatar(id);
        if let Some(texture) =
            crate::ui::avatar::cached_fallback_texture(ui.ctx(), id, app.ayu.avatar_corners)
        {
            egui::Image::new(&texture)
                .corner_radius(egui::CornerRadius::same((rect.width() / 2.).ceil() as u8))
                .paint_at(ui, rect);
        }
        crate::ui::avatar::paint_letter(ui.painter(), rect, title, Color32::WHITE);
    }
}

pub(super) fn relative_date(when: i32, now: i64) -> String {
    let d = (now - i64::from(when)).max(0);
    fn form(n: i64, one: &str, few: &str, many: &str) -> String {
        let text = if (11..=14).contains(&(n % 100)) {
            many
        } else {
            match n % 10 {
                1 => one,
                2..=4 => few,
                _ => many,
            }
        };
        format!("{n} {text} назад")
    }
    match d {
        0..=59 => "только что".into(),
        60..=3599 => form(d / 60, "минуту", "минуты", "минут"),
        3600..=43199 => form(d / 3600, "час", "часа", "часов"),
        _ => {
            let Some(date) = chrono::DateTime::from_timestamp(i64::from(when), 0)
                .map(|d| d.with_timezone(&chrono::Local))
            else {
                return String::new();
            };
            let today = chrono::DateTime::from_timestamp(now, 0)
                .map(|d| d.with_timezone(&chrono::Local).date_naive());
            if Some(date.date_naive()) == today {
                format!("сегодня в {}", date.format("%H:%M"))
            } else if date.date_naive().succ_opt() == today {
                format!("вчера в {}", date.format("%H:%M"))
            } else {
                date.format("%d.%m.%Y в %H:%M").to_string()
            }
        }
    }
}

pub(super) fn ensure_cover(ui: &egui::Ui, app: &mut RAyugramApp, key: (i64, i32)) {
    let (peer, story) = key;
    let item = app.story_view.covers.get(&key);
    if item.is_none() || matches!(item,Some(Cover::Failed(t)) if t.elapsed()>Duration::from_secs(5))
    {
        let target = target(app, key);
        app.story_view
            .covers
            .insert(key, Cover::Pending(target.token));
        app.send(Command::StoryCover(target));
    }
    if let Some(Cover::Image(image)) = app.story_view.covers.get(&key) {
        let texture = ui.ctx().load_texture(
            format!("story-cover-{peer}-{story}"),
            image.clone(),
            egui::TextureOptions::LINEAR,
        );
        app.story_view.covers.insert(key, Cover::Ready(texture));
    }
}

pub(super) fn siblings(ui: &egui::Ui, app: &mut RAyugramApp, l: Layout) -> Option<usize> {
    let mut jump = None;
    let mut wanted = Vec::with_capacity(2);
    if let Some(rects) = l.siblings {
        for (side, rect) in rects.into_iter().enumerate() {
            let view = &app.story_view;
            let current = view.queue[view.index].0;
            let previous = side == 0;
            let peer = if previous {
                view.queue[..view.index]
                    .iter()
                    .rev()
                    .find(|k| k.0 != current)
            } else {
                view.queue[view.index + 1..].iter().find(|k| k.0 != current)
            }
            .map(|k| k.0);
            let Some(peer) = peer else { continue };
            let Some(source) = app.stories.iter().find(|e| e.chat_id == peer) else {
                continue;
            };
            let title = if source.is_self {
                "Моя история".to_string()
            } else {
                source.title.clone()
            };
            let Some(index) = view.sources.landing(&view.queue, source) else {
                continue;
            };
            let key = view.queue[index];
            wanted.push(key);
            ensure_cover(ui, app, key);
            let response = ui
                .interact(
                    rect,
                    egui::Id::unique(("story-sibling", peer)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &title));
            let t = ui.ctx().animate_bool_with_time(
                response.id.with("over"),
                response.hovered(),
                crate::ui::power::interface_duration(ui.ctx(), 0.15),
            );
            let box_rect = Rect::from_center_size(rect.center(), rect.size() * (1. + 0.05 * t));
            ui.painter().rect_filled(box_rect, 8., Color32::BLACK);
            if let Some(Cover::Ready(texture)) = app.story_view.covers.get(&key) {
                egui::Image::new(texture)
                    .uv(layout::cover_uv(texture.size_vec2(), box_rect.size()))
                    .corner_radius(8.)
                    .paint_at(ui, box_rect);
            }
            ui.painter().rect_filled(
                box_rect,
                8.,
                Color32::from_black_alpha(((0.5 - 0.1 * t) * 255.) as u8),
            );
            let side = (rect.width() * 0.3).round();
            let inner = side * 1.6;
            let pic = Rect::from_min_size(
                egui::pos2(rect.center().x - side / 2., rect.center().y - inner / 2.),
                Vec2::splat(side),
            );
            let avatar_name = if peer == app.account.id {
                &app.account.name
            } else {
                &title
            };
            avatar(ui, app, peer, avatar_name, pic);
            let font = (17. * l.card.height() / 960.).floor().max(13.);
            let color = Color32::from_white_alpha(((0.8 + 0.2 * t) * 255.) as u8);
            let mut job = egui::text::LayoutJob::simple_singleline(
                title,
                crate::ui::theme::semibold(font),
                color,
            );
            let visible = rect.intersect(ui.clip_rect());
            job.wrap.max_width = (visible.width() - 2. * font).max(1.);
            job.wrap.max_rows = 1;
            let galley = ui.painter().layout_job(job);
            let left = visible.left() + font;
            let right = (visible.right() - font - galley.size().x).max(left);
            let x = (rect.center().x - galley.size().x / 2.).clamp(left, right);
            ui.painter().galley(
                egui::pos2(x.floor(), rect.center().y + inner / 2. - galley.size().y),
                galley,
                color,
            );
            if navigate_pressed(ui, &response) {
                jump = Some(index);
            }
        }
    }
    let active = app.story_view.queue[app.story_view.index];
    app.story_view
        .covers
        .retain(|k, _| *k == active || wanted.contains(k));
    jump
}
