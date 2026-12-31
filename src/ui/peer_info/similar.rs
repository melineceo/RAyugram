//! Info::SimilarPeers. The recommendation list is part of the profile stack.
use super::*;
use crate::{
    telegram::{
        extras::Recommendations,
        settings_security::labels::{counted, tr},
    },
    ui::{chats, peer_list_badges::Badges, settings_store, theme::semibold},
};

pub(super) fn list(app: &RAyugramApp, id: i64) -> Option<&Recommendations> {
    if app.ayu.hide_similar_channels {
        return None;
    }
    app.extras.similar.get(&id).filter(|r| !r.peers.is_empty())
}

fn premium(app: &RAyugramApp) -> bool {
    app.ayu.local_premium || settings_store::is_premium(app)
}

pub(super) fn can_buy(app: &RAyugramApp) -> bool {
    app.store_settings
        .premium
        .as_ref()
        .is_none_or(|promo| !promo.purchase_blocked)
}

pub(super) fn count(app: &RAyugramApp, id: i64) -> i32 {
    let Some(data) = list(app, id) else { return 0 };
    let more = if premium(app) || can_buy(app) {
        data.more.max(0)
    } else {
        0
    };
    (data.peers.len() as i32).saturating_add(more)
}

pub(super) fn locked(app: &RAyugramApp, id: i64) -> bool {
    list(app, id).is_some_and(|data| data.more > 0) && !premium(app) && can_buy(app)
}

pub(super) fn page(ui: &mut egui::Ui, app: &RAyugramApp, id: i64, actions: &mut Vec<Action>) {
    let Some(data) = list(app, id) else {
        actions.push(Action::Back);
        return;
    };
    ui.add_space(2.);
    for peer in &data.peers {
        let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 58.), Sense::click());
        if !ui.is_rect_visible(r) {
            continue;
        }
        let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
        if hit.hovered() {
            ui.painter().rect_filled(r, 0., color("windowBgOver"));
        }
        chats::paint_search_avatar(ui, app, peer, r.left_center() + vec2(41., 0.), 46.);
        let title = app.display_text(app.chat_display_title(peer));
        Badges::for_peer(app, peer.id, Some(peer), None).paint(
            ui,
            app,
            title,
            Rect::from_min_max(r.min + vec2(78., 10.), r.max - vec2(18., 30.)),
            color("windowFg"),
            hit.hovered(),
        );
        let status = if let Some(n) = peer.members_count.filter(|n| *n > 1) {
            count_text(n, ["подписчик", "подписчика", "подписчиков"])
        } else {
            chats::peer_list_status(peer).0
        };
        ui.painter_at(r).text(
            r.min + vec2(78., 40.),
            Align2::LEFT_CENTER,
            status,
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
        if hit.clicked() {
            actions.push(Action::OpenSimilar(peer.id));
        }
    }
    if locked(app, id) {
        unlock(ui, app, actions);
    } else {
        ui.add_space(2.);
    }
}

fn unlock(ui: &mut egui::Ui, app: &RAyugramApp, actions: &mut Vec<Action>) {
    let limit = app
        .store_settings
        .premium
        .as_ref()
        .and_then(|p| p.limits.get("recommended_channels_limit_premium"))
        .copied()
        .filter(|n| *n > 0)
        .unwrap_or(100);
    let width = ui.available_width();
    let (strip, _) = ui.allocate_exact_size(vec2(width, 68.), Sense::hover());
    let fade = Rect::from_min_max(strip.min - vec2(0., 58.), strip.right_top());
    if ui.is_rect_visible(fade) {
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(fade.left_top(), Color32::TRANSPARENT);
        mesh.colored_vertex(fade.right_top(), Color32::TRANSPARENT);
        mesh.colored_vertex(fade.left_bottom(), color("windowBg"));
        mesh.colored_vertex(fade.right_bottom(), color("windowBg"));
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 3, 2);
        ui.painter().add(mesh);
    }
    let button = strip.shrink(12.);
    let hit = ui
        .interact(
            button,
            ui.scope_id().with("premium-similar"),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let bg = if hit.hovered() {
        "activeButtonBgOver"
    } else {
        "activeButtonBg"
    };
    ui.painter().rect_filled(button, 4., color(bg));
    let caption = ui.painter().text(
        button.center() + vec2(10., 0.),
        Align2::CENTER_CENTER,
        tr("lng_similar_channels_show_more", "Показать больше каналов").to_uppercase(),
        semibold(13.),
        color("activeButtonFg"),
    );
    let texture = assets::load_adaptive_mask(
        ui.ctx(),
        "similar-channels-lock",
        resource!("emoji/premium_lock"),
    );
    crate::ui::paint_icon(
        ui.painter(),
        &texture,
        Rect::from_center_size(caption.left_center() - vec2(10., 0.), Vec2::splat(20.)),
        color("premiumButtonFg"),
    );
    let label = counted(
        "lng_similar_channels_premium_all",
        limit as usize,
        [
            "Оформите подписку {link}, чтобы видеть до {count} похожего канала.",
            "Оформите подписку {link}, чтобы видеть до {count} похожих каналов.",
            "Оформите подписку {link}, чтобы видеть до {count} похожих каналов.",
        ],
    )
    .replace("**", "");
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = (width - 24.).max(1.);
    job.halign = egui::Align::Center;
    let fg = color("windowSubTextFg");
    let (before, after) = label.split_once("{link}").unwrap_or((&label, ""));
    for (value, font, shade) in [
        (before, FontId::proportional(13.), fg),
        (
            tr("lng_similar_channels_premium_all_link", "Telegram Premium"),
            semibold(13.),
            color("windowActiveTextFg"),
        ),
        (after, FontId::proportional(13.), fg),
    ] {
        job.append(value, 0., egui::TextFormat::simple(font, shade));
    }
    let galley = ui.painter().layout_job(job);
    let (about, _) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
    let origin = about.center_top();
    let premium_link = ui.input(|i| i.pointer.hover_pos()).is_some_and(|pos| {
        let index = galley.cursor_from_pos(pos - origin).index.0;
        about.contains(pos)
            && (before.chars().count()
                ..galley
                    .job
                    .text
                    .chars()
                    .count()
                    .saturating_sub(after.chars().count()))
                .contains(&index)
    });
    ui.painter().galley(origin, galley, fg);
    let info = ui.interact(about, ui.scope_id().with("similar-info"), Sense::click());
    let open_link = premium_link && info.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
    if hit.clicked() || open_link {
        actions.push(Action::SimilarPremium);
    }
    ui.add_space(12.);
}
