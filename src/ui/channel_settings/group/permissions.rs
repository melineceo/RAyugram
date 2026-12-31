//! Shared by default group permissions and exceptions for one participant.
use super::*;
use crate::telegram::group_admin::permissions::{Bans, MEDIA, OTHER, Rule};
use egui::{CursorIcon, pos2, vec2};

fn label(rule: Rule) -> &'static str {
    match rule {
        Rule::Text => "Отправка сообщений",
        Rule::Photos => "Фотографий",
        Rule::Videos => "Видео",
        Rule::Round => "Видеосообщений",
        Rule::Music => "Музыки",
        Rule::Voice => "Голосовых сообщений",
        Rule::Files => "Файлов",
        Rule::Stickers => "Стикеров и GIF",
        Rule::Links => "Предпросмотр для ссылок",
        Rule::Polls => "Создание опросов",
        Rule::Reactions => "Реакций",
        Rule::Invite => "Добавление участников",
        Rule::Topics => "Создание тем",
        Rule::Pin => "Закрепление сообщений",
        Rule::Tag => "Изменение своего тега",
        Rule::Info => "Изменение профиля группы",
    }
}
fn row(ui: &mut egui::Ui, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover())
        .0
}
fn hit(ui: &egui::Ui, r: Rect, id: egui::Id, enabled: bool, personal: bool) -> egui::Response {
    let response = ui.interact(r, id, Sense::click());
    if enabled {
        if response.hovered() || response.is_pointer_button_down_on() {
            ui.painter().rect_filled(r, 0., color("windowBgOver"));
        }
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response.on_hover_text(if personal {
            "Это действие запрещено для всех участников группы."
        } else {
            "Вы не можете изменить это разрешение."
        })
    }
}
fn toggle(ui: &egui::Ui, hit: &egui::Response, allowed: bool) {
    let rect = Rect::from_center_size(hit.rect.right_center() - vec2(36., 0.), vec2(32., 18.));
    controls::paint_toggle(
        ui,
        hit.id,
        rect,
        allowed,
        color("windowBgActive"),
        color("attentionButtonFg"),
    );
}
pub(in crate::ui) fn header(ui: &mut egui::Ui, text: &str) {
    let rect = row(ui, 35.);
    ui.painter().text(
        rect.min + vec2(22., 17.),
        Align2::LEFT_CENTER,
        text,
        semibold(14.),
        color("windowActiveTextFg"),
    );
}

pub(in crate::ui) fn arrow(ui: &egui::Ui, id: egui::Id, center: egui::Pos2, expanded: bool) {
    let icon = assets::load_adaptive_mask(
        ui.ctx(),
        "rights-expand",
        channel_tools::resource!("info/edit/expand_arrow_small"),
    );
    let progress = ui.ctx().animate_bool_with_time(
        id,
        expanded,
        crate::ui::power::interface_duration(ui.ctx(), 0.18),
    );
    let mut mesh = egui::Mesh::with_texture(icon.id());
    mesh.add_rect_with_uv(
        Rect::from_center_size(center, Vec2::splat(24.)),
        Rect::from_min_max(egui::Pos2::ZERO, pos2(1., 1.)),
        color("windowBoldFg"),
    );
    mesh.rotate(
        egui::emath::Rot2::from_angle(progress * std::f32::consts::PI),
        center,
    );
    ui.painter().add(egui::Shape::mesh(mesh));
}

pub(in crate::ui) fn show(
    ui: &mut egui::Ui,
    bans: &mut Bans,
    locks: Bans,
    forum: bool,
    personal: bool,
    show_media: &mut bool,
) {
    ui.spacing_mut().item_spacing.y = 0.;
    header(
        ui,
        if personal {
            "Возможности участника:"
        } else {
            "Возможности участников:"
        },
    );
    let key = ui.scope_id().with(("edit-permissions", personal));
    for rule in [Rule::Text].into_iter().chain(OTHER) {
        if rule == Rule::Topics && !forum {
            continue;
        }
        let enabled = locks.allowed(rule);
        let rect = row(ui, 36.);
        let response = hit(ui, rect, key.with(rule as u8), enabled, personal);
        if enabled && response.clicked() {
            bans.allow(rule, !bans.allowed(rule), locks);
        }
        ui.painter().text(
            rect.left_center() + vec2(22., 0.),
            Align2::LEFT_CENTER,
            label(rule),
            FontId::proportional(14.),
            color("windowFg"),
        );
        toggle(ui, &response, bans.allowed(rule) && enabled);
        if rule != Rule::Text {
            continue;
        }

        let rect = row(ui, 36.);
        let (summary, track) = rect.split_left_right_at_x(rect.right() - 70.);
        let expand = hit(ui, summary, key.with("details"), true, personal);
        if expand.clicked() {
            *show_media = !*show_media;
        }
        let enabled = MEDIA.iter().any(|&r| locks.allowed(r));
        let master = hit(ui, track, key.with("all"), enabled, personal);
        if enabled && master.clicked() {
            let allow = bans.media_count() == 0;
            for item in MEDIA {
                bans.allow(item, allow, locks);
            }
        }
        let count = bans.media_count();
        toggle(ui, &master, count > 0);
        let painter = ui.painter_at(summary);
        painter.vline(
            track.left() - 0.5,
            rect.center().y - 10. ..=rect.center().y + 10.,
            egui::Stroke::new(1., color("windowBgOver")),
        );
        let name = painter.text(
            rect.left_center() + vec2(22., 0.),
            Align2::LEFT_CENTER,
            "Отправка медиафайлов",
            FontId::proportional(13.),
            color("windowFg"),
        );
        let total = painter.text(
            name.right_center() + vec2(6., 0.),
            Align2::LEFT_CENTER,
            format!("{count}/10"),
            semibold(12.),
            color("windowFg"),
        );
        arrow(
            ui,
            key.with("arrow"),
            total.right_center() + vec2(17., 0.),
            *show_media,
        );
        if !*show_media {
            continue;
        }
        for item in MEDIA {
            let rect = row(ui, 38.);
            let enabled = locks.allowed(item);
            let check = hit(ui, rect, key.with(item as u8), enabled, personal);
            if enabled && check.clicked() {
                bans.allow(item, !bans.allowed(item), locks);
            }
            controls::check_with_id(
                ui,
                check.id,
                Rect::from_center_size(rect.left_center() + vec2(33., 0.), Vec2::splat(22.)),
                bans.allowed(item),
                enabled && check.hovered(),
            );
            ui.painter().text(
                rect.left_center() + vec2(59., 0.),
                Align2::LEFT_CENTER,
                label(item),
                FontId::proportional(14.),
                color("windowFg"),
            );
        }
    }
    ui.add_space(6.);
}

pub(super) fn slowmode(ui: &mut egui::Ui, seconds: &mut i32) {
    const STEPS: [i32; 8] = [0, 5, 10, 30, 60, 300, 900, 3600];
    let mut step = STEPS.iter().position(|v| v == seconds).unwrap_or(0);
    ui.add_space(6.);
    header(ui, "Медленный режим");
    egui::Frame::new()
        .inner_margin(egui::Margin { left:22, right:20, top:0, bottom:0 })
        .show(ui, |ui| {
            ui.add_space(5.);
            if super::step_slider(
                ui,
                &mut step,
                &["Нет", "5с", "10с", "30с", "1м", "5м", "15м", "1ч"],
            ) {
                *seconds = STEPS[step];
            }
            ui.add_space(16.);
        });
    let interval = [
        "этот период",
        "5 секунд",
        "10 секунд",
        "30 секунд",
        "1 минуту",
        "5 минут",
        "15 минут",
        "1 час",
    ][step];
    super::hint(
        ui,
        &format!("Участники не смогут отправить больше одного сообщения за {interval}."),
    );
}
