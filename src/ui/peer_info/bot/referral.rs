use super::*;
use crate::telegram::{peer_info::bot::Referral, settings_security::labels::counted};
use crate::ui::{
    channel_settings::group::visibility::space, settings_store::business::header, theme::semibold,
};

fn duration(months: Option<i32>) -> String {
    match months {
        Some(m) if m >= 12 => counted(
            "lng_star_ref_one_about_for_years",
            (m / 12) as usize,
            [
                "в течение **{count} года**",
                "в течение **{count} лет**",
                "в течение **{count} лет**",
            ],
        ),
        Some(m) if m > 0 => counted(
            "lng_star_ref_one_about_for_months",
            m as usize,
            [
                "в течение **{count} месяца**",
                "в течение **{count} месяцев**",
                "в течение **{count} месяцев**",
            ],
        ),
        _ => tr("lng_star_ref_one_about_for_forever", "**бессрочно**").into(),
    }
}

fn append(job: &mut egui::text::LayoutJob, text: &str, bold: bool) {
    job.append(
        text,
        0.,
        egui::TextFormat {
            font_id: if bold {
                semibold(13.)
            } else {
                FontId::proportional(13.)
            },
            line_height: Some(18.),
            color: color("windowFg"),
            ..Default::default()
        },
    );
}

// Mark only template-supplied entities as rich text. Bot names are data,
// even if they happen to contain braces or markdown delimiters.
fn about(
    template: &str,
    name: &str,
    commission: i32,
    months: Option<i32>,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let mut text = template;
    while let Some(start) = text.find('{') {
        let Some(end) = text[start..].find('}').map(|n| n + start) else {
            break;
        };
        append(&mut job, &text[..start], false);
        match &text[start..=end] {
            "{app}" => append(&mut job, name, true),
            "{amount}" => append(&mut job, &percent(commission), true),
            "{duration}" => {
                for (i, part) in duration(months).split("**").enumerate() {
                    append(&mut job, part, i % 2 != 0);
                }
            }
            other => append(&mut job, other, false),
        }
        text = &text[end + 1..];
    }
    append(&mut job, text, false);
    job
}

pub(super) fn description(
    ui: &mut egui::Ui,
    name: &str,
    commission: i32,
    months: Option<i32>,
    channel: Option<bool>,
) {
    let text = match channel {
        None => tr(
            "lng_star_ref_one_about",
            "Вы будете получать {amount} дохода {app} от каждого пользователя, привлечённого Вами, {duration}.",
        ),
        Some(true) => tr(
            "lng_star_ref_link_about_channel",
            "Поделитесь этой ссылкой с подписчиками и получайте {amount} от их трат в {app} {duration}.",
        ),
        Some(false) => tr(
            "lng_star_ref_link_about_user",
            "Поделитесь этой ссылкой с друзьями и получайте {amount} от их трат в {app} {duration}.",
        ),
    };
    let mut job = about(text, name, commission, months);
    job.wrap.max_width = ui.available_width();
    job.halign = egui::Align::Center;
    let g = ui.painter().layout_job(job);
    let area = space(ui, g.size().y);
    ui.painter().galley(area.center_top(), g, color("windowFg"));
}

fn icon(ui: &egui::Ui, area: Rect, users: u32, animation: &mut header::State) {
    let circle = area.center_top() + vec2(0., 64.);
    ui.painter()
        .circle_filled(circle, 32., color("windowBgActive"));
    header::paint_tinted(
        ui,
        animation,
        header::Art::StarReferral,
        Rect::from_center_size(circle, Vec2::splat(48.)),
        color("windowFgActive"),
    );
    if users > 0 {
        let fg = color("historyPeerUserpicFg");
        let n = ui
            .painter()
            .layout_no_wrap(crate::model::compact_count(users), semibold(10.), fg);
        let r = Rect::from_center_size(area.center_top() + vec2(0., 95.), n.size() + vec2(19., 1.));
        ui.painter()
            .rect_filled(r, r.height() / 2., color("historyPeer2UserpicBg2"));
        mask(
            ui,
            "ref-subscribers",
            resource!("chat/mini_subscribers"),
            r.left_center() + vec2(9., 0.),
            14.,
            fg,
        );
        ui.painter().galley(r.min + vec2(16., 0.), n, fg);
    }
}

fn hint(link: &Referral, bot: &str) -> String {
    let message = if link.participants == 0 {
        tr(
            "lng_star_ref_link_copy_none",
            "По этой ссылке ещё никто не открывал {app}.",
        )
        .to_owned()
    } else {
        counted(
            "lng_star_ref_link_copy_users",
            link.participants as usize,
            [
                "По этой ссылке {app} открыл {count} пользователь.",
                "По этой ссылке {app} открыли {count} пользователя.",
                "По этой ссылке {app} открыли {count} пользователей.",
            ],
        )
    };
    message.replace("{app}", bot)
}

fn copy_button(ui: &mut egui::Ui) -> bool {
    let hit = ui
        .allocate_response(vec2(ui.available_width(), 42.), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let fg = color("activeButtonFg");
    ui.painter().rect_filled(
        hit.rect,
        4,
        color(if hit.hovered() {
            "activeButtonBgOver"
        } else {
            "activeButtonBg"
        }),
    );
    let text = tr("lng_star_ref_link_copy", "Скопировать ссылку");
    let g = ui
        .painter()
        .layout_no_wrap(text.to_owned(), semibold(13.), fg);
    let pos = hit.rect.center() - g.size() / 2. + vec2(14., 0.);
    mask(
        ui,
        "ref-link-copy",
        resource!("info/edit/links_copy"),
        pos + vec2(-17., g.size().y / 2.),
        24.,
        fg,
    );
    ui.painter().galley(pos, g, fg);
    hit.clicked()
}

pub(super) fn linked(
    ui: &mut egui::Ui,
    rect: Rect,
    s: &mut State,
    bot_title: &str,
    id: i64,
    name: &str,
    app: &RAyugramApp,
    close: &mut bool,
) {
    let Some(link) = s.referral.clone() else {
        return;
    };
    icon(ui, rect, link.participants, &mut s.referral_art);
    inset(ui, 0, |ui| {
        let r = space(ui, 25.);
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            tr("lng_star_ref_link_title", "Реферальная ссылка"),
            semibold(16.),
            color("windowBoldFg"),
        );
        ui.add_space(11.);
        description(ui, bot_title, link.commission, link.months, Some(id < 0));
        ui.add_space(18.);
        recipient_menu(ui, app, s, 0, id, name, &mut None);
        ui.add_space(12.);
        let hit = ui
            .allocate_response(vec2(ui.available_width(), 35.), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let preview = link
            .url
            .strip_prefix("https://")
            .or_else(|| link.url.strip_prefix("http://"))
            .unwrap_or(&link.url);
        let font = FontId::proportional(13.);
        let display = crate::ui::chats::ellipsize(
            ui,
            preview,
            font.clone(),
            (hit.rect.width() - 32.).max(1.),
        );
        ui.painter()
            .rect_filled(hit.rect, 17., color("windowBgOver"));
        ui.painter().text(
            hit.rect.center(),
            Align2::CENTER_CENTER,
            display,
            font,
            color("windowFg"),
        );
        ui.add_space(6. + 11.);
        let button = copy_button(ui);
        if button || hit.clicked() {
            ui.ctx().copy_text(link.url.clone());
            s.copied_referral = true;
            *close |= button;
        }
        let mut job = egui::text::LayoutJob::simple(
            hint(&link, bot_title),
            FontId::proportional(13.),
            color("windowSubTextFg"),
            ui.available_width(),
        );
        job.halign = egui::Align::Center;
        let g = ui.painter().layout_job(job);
        let r = space(ui, 54.);
        ui.painter().galley(
            r.center() - vec2(0., g.size().y / 2.),
            g,
            color("windowSubTextFg"),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn linked_terms_preserve_literal_bot_names_and_full_years() {
        let result = about("{app} {amount} {duration}", "**{amount}**", 250, Some(36));
        assert_eq!(&result.text, "**{amount}** 25% в течение 3 лет");
        assert_eq!(duration(Some(1)), "в течение **1 месяца**");
    }
    #[test]
    fn connected_program_uses_private_count_instead_of_current_offer() {
        let mut link = Referral {
            url: "https://t.me/example_bot".into(),
            participants: 0,
            commission: 250,
            months: None,
        };
        assert!(hint(&link, "Test").contains("никто"));
        link.participants = 23;
        assert!(hint(&link, "Test").contains("23 пользователя"));
    }
}
