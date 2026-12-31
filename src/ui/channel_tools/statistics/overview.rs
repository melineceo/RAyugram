//! Additional rows in the peer overview (info_statistics_inner_widget.cpp).
use super::*;
use crate::telegram::channel_tools::statistics::overview::{Member, ValuePair};

pub(super) fn field(broadcast: bool, n: usize) -> &'static str {
    match (broadcast, n) {
        (true, 0) => tr("lng_stats_overview_member_count", "Подписчики"),
        (true, 1) => tr(
            "lng_stats_overview_enabled_notifications",
            "Уведомления включены",
        ),
        (true, 2) => tr("lng_stats_overview_mean_view_count", "Просмотры постов"),
        (true, 3) => tr(
            "lng_stats_overview_mean_story_view_count",
            "Просмотры историй",
        ),
        (true, 4) => tr("lng_stats_overview_mean_share_count", "Пересылка постов"),
        (true, 5) => tr(
            "lng_stats_overview_mean_story_share_count",
            "Пересылка историй",
        ),
        (true, 6) => tr(
            "lng_stats_overview_mean_reactions_count",
            "Реакции на посты",
        ),
        (true, 7) => tr(
            "lng_stats_overview_mean_story_reactions_count",
            "Реакции на истории",
        ),
        (false, 0) => tr("lng_manage_peer_members", "Участники"),
        (false, 1) => tr("lng_stats_overview_messages", "Сообщения"),
        (false, 2) => tr(
            "lng_stats_overview_group_mean_view_count",
            "Читают сообщения",
        ),
        (false, 3) => tr(
            "lng_stats_overview_group_mean_post_count",
            "Пишут сообщения",
        ),
        _ => "",
    }
}

fn period(ui: &egui::Ui, r: Rect, caption: &str, d: &Overview) {
    heading(ui, r.min + vec2(22., 24.), caption);
    let date = |x: i32| graph::day(i64::from(x) * 1000);
    single(
        ui,
        r.min + vec2(22., 43.),
        r.width() - 38.,
        &format!("{} — {}", date(d.period.0), date(d.period.1)),
        FontId::proportional(11.),
        color("windowSubTextFg"),
    );
}
fn difference(v: ValuePair) -> Option<String> {
    let delta = v.current - v.previous;
    if delta == 0. || v.previous == 0. {
        return None;
    }
    let pct = (delta * 100. / v.previous).abs();
    let precision = usize::from(pct.fract() != 0.);
    let sign = if delta < 0. { '−' } else { '+' };
    let n = if delta.abs() > 1_000_000. {
        crate::model::compact_count(delta.abs() as u32)
    } else {
        delta.abs().to_string()
    };
    Some(format!("{sign}{n} ({pct:.precision$}%)"))
}

pub(super) fn summary(ui: &mut egui::Ui, d: &Overview) {
    let r = item(ui, if d.broadcast { 261. } else { 165. });
    period(ui, r, tr("lng_stats_overview_title", "Общая"), d);
    let w = (r.width() - 12.) * 0.5;
    let mut visible = 0usize;
    for (i, &v) in d.values.iter().enumerate() {
        if d.broadcast && i == 6 && v.current == 0. && v.previous == 0. {
            continue;
        }
        let origin = r.min
            + vec2(
                22. + (visible % 2) as f32 * w,
                [78., 128., 174., 224.][visible / 2],
            );
        visible += 1;
        let n = if d.broadcast && i == 1 {
            format!("{}%", (100. * v.current).round() / 100.)
        } else {
            crate::model::compact_count(v.current as u32)
        };
        let value = ui.painter().text(
            origin,
            Align2::LEFT_CENTER,
            n,
            FontId::proportional(14.),
            color("windowFg"),
        );
        if let Some(detail) = difference(v) {
            single(
                ui,
                value.right_center() + vec2(4., 1.),
                (w - value.width() - 20.).max(0.),
                &detail,
                FontId::proportional(11.),
                color(if v.current < v.previous {
                    "attentionButtonFg"
                } else {
                    "settingsIconBg2"
                }),
            );
        }
        single(
            ui,
            origin + vec2(0., 19.),
            w - 14.,
            field(d.broadcast, i),
            FontId::proportional(11.),
            color("windowSubTextFg"),
        );
    }
}

pub(super) fn preview_for(channel: &Preview, r: &Recent) -> Preview {
    Preview {
        id: r.id,
        chat: channel.chat,
        name: channel.name.clone(),
        title: r.title.clone(),
        trophy: r.trophy,
        date: Local
            .timestamp_opt(r.date, 0)
            .single()
            .map(|t| t.format("%d.%m.%Y в %-H:%M").to_string())
            .unwrap_or_default(),
    }
}

fn recent(
    ui: &mut egui::Ui,
    app: &mut App,
    p: &Preview,
    index: usize,
    row: &Recent,
    action: &mut Action,
    cache: &mut super::super::preview::View,
) {
    let r = item(ui, 56.);
    ui.add_space(6.);
    if !ui.is_rect_visible(r) {
        return;
    }
    let click = ui
        .interact(
            r,
            ui.make_persistent_id(("recent", row.story, row.id)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if click.hovered() || click.is_pointer_button_down_on() {
        ui.painter().rect_filled(r, 0., color("contactsBgOver"));
    }
    let post = preview_for(p, row);
    let photo = Rect::from_min_size(r.min + vec2(22., 7.), Vec2::splat(42.));
    thumbnail(
        ui,
        app,
        cache,
        &post,
        row.story,
        photo,
        row.thumbnail.as_deref(),
    );
    let title_fg = color("windowFg");
    let muted = color("windowSubTextFg");
    let mut start = r.min + vec2(80., 18.);
    if post.trophy && !app.ayu.streamer_mode {
        start.x += chats::giveaway::mini(ui, start - vec2(0., 8.), title_fg);
    }
    let right = r.right() - 24.;
    let views = counted(
        "lng_stats_recent_messages_views",
        row.views.max(0) as usize,
        [
            "{count} просмотр",
            "{count} просмотра",
            "{count} просмотров",
        ],
    );
    let count = ui.painter().text(
        pos2(right, start.y),
        Align2::RIGHT_CENTER,
        views,
        FontId::proportional(13.),
        title_fg,
    );
    single(
        ui,
        start,
        (count.left() - start.x - 10.).max(1.),
        app.display_text(&post.title).as_ref(),
        semibold(13.),
        title_fg,
    );
    let mut x = right;
    for (n, key, bytes) in [
        (
            row.shares,
            "stats-share",
            resource!("statistics/mini_stats_share"),
        ),
        (
            row.reactions,
            "stats-like",
            resource!("statistics/mini_stats_like"),
        ),
    ] {
        if n <= 0 {
            continue;
        }
        let number = ui.painter().text(
            pos2(x, r.top() + 40.),
            Align2::RIGHT_CENTER,
            n,
            FontId::proportional(13.),
            muted,
        );
        let icon = assets::load_adaptive_mask(ui.ctx(), key, bytes);
        assets::paint_icon(
            ui.painter(),
            &icon,
            Rect::from_center_size(number.left_center() - vec2(8., 0.), Vec2::splat(14.)),
            muted,
        );
        x = number.left() - 20.;
    }
    single(
        ui,
        r.min + vec2(80., 40.),
        (x - r.left() - 86.).max(1.),
        &post.date,
        FontId::proportional(13.),
        muted,
    );
    if click.clicked() {
        *action = Action::Recent(index);
    }
    if !row.story
        && menu(
            &click,
            tr("lng_context_to_msg", "Перейти к сообщению"),
            "stats-jump",
            resource!("menu/show_in_chat"),
        )
    {
        *action = Action::Jump(post.id);
    }
}

fn status(user: &Member, list: usize) -> String {
    let items = match list {
        0 => vec![
            (
                "lng_stats_member_messages",
                [
                    "{count} сообщение",
                    "{count} сообщения",
                    "{count} сообщений",
                ],
            ),
            (
                "lng_stats_member_characters",
                [
                    "{count} символ в сообщении",
                    "{count} символа в сообщении",
                    "{count} символов в сообщении",
                ],
            ),
        ],
        1 => vec![
            (
                "lng_stats_member_deletions",
                ["{count} удаление", "{count} удаления", "{count} удалений"],
            ),
            (
                "lng_stats_member_bans",
                [
                    "{count} блокировка",
                    "{count} блокировки",
                    "{count} блокировок",
                ],
            ),
            (
                "lng_stats_member_restrictions",
                [
                    "{count} ограничение",
                    "{count} ограничения",
                    "{count} ограничений",
                ],
            ),
        ],
        _ => vec![(
            "lng_stats_member_invitations",
            [
                "{count} приглашение",
                "{count} приглашения",
                "{count} приглашений",
            ],
        )],
    };
    items
        .into_iter()
        .zip(user.counts)
        .filter(|(_, n)| *n > 0)
        .map(|((key, forms), n)| counted(key, n as usize, forms))
        .collect::<Vec<_>>()
        .join(", ")
}
fn more(ui: &mut egui::Ui, index: usize, action: &mut Action) {
    let r = item(ui, 40.);
    let hit = ui
        .interact(
            r,
            ui.make_persistent_id(("show-more", index)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.hovered() {
        ui.painter().rect_filled(r, 0., color("windowBgOver"));
    }
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        tr("lng_stories_show_more", "Показать ещё"),
        semibold(13.),
        color("windowActiveTextFg"),
    );
    if hit.clicked() {
        *action = Action::Expand(index);
    }
}
pub(super) fn lists(
    ui: &mut egui::Ui,
    app: &mut App,
    p: &Preview,
    d: &Overview,
    limits: [usize; 3],
    action: &mut Action,
    cache: &mut super::super::preview::View,
) {
    if !d.recent.is_empty() {
        divider(ui);
        let title = item(ui, 65.);
        period(
            ui,
            title,
            tr("lng_stats_recent_messages_title", "Недавние посты"),
            d,
        );
        for (i, row) in d.recent.iter().take(limits[0]).enumerate() {
            recent(ui, app, p, i, row, action, cache);
        }
        if d.recent.len() > limits[0] {
            more(ui, 0, action);
        }
    }
    let titles = [
        tr("lng_stats_members_title", "Активные участники"),
        tr("lng_stats_admins_title", "Активные администраторы"),
        tr("lng_stats_inviters_title", "Приглашения"),
    ];
    for (index, list) in d.tops.iter().enumerate() {
        if list.is_empty() {
            continue;
        }
        divider(ui);
        let h = item(ui, 44.);
        heading(ui, h.min + vec2(22., 24.), titles[index]);
        for member in list.iter().take(limits[index]) {
            let r = item(ui, 56.);
            if !ui.is_rect_visible(r) {
                continue;
            }
            let response = ui
                .interact(
                    r,
                    ui.make_persistent_id(("member", index, member.user)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.hovered() {
                ui.painter().rect_filled(r, 0., color("contactsBgOver"));
            }
            if !app.ayu.streamer_mode {
                app.request_avatar(member.user);
                widgets::avatar(
                    ui,
                    Rect::from_min_size(r.min + vec2(16., 7.), Vec2::splat(42.)),
                    app.avatar_for(member.user),
                    &member.name,
                    member.user,
                );
            }
            single(
                ui,
                r.min + vec2(74., 18.),
                r.width() - 90.,
                app.display_text(&member.name).as_ref(),
                semibold(13.),
                color("contactsNameFg"),
            );
            single(
                ui,
                r.min + vec2(74., 39.),
                r.width() - 90.,
                &status(member, index),
                FontId::proportional(13.),
                color("contactsStatusFg"),
            );
            if response.clicked() {
                *action = Action::Profile(member.user);
            }
        }
        if limits[index] < list.len() {
            more(ui, index, action);
        }
    }
    ui.add_space(12.);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn change_excludes_zero_baselines_and_preserves_the_sign() {
        let delta = |current, previous| difference(ValuePair { current, previous });
        assert_eq!(delta(58., 38.).as_deref(), Some("+20 (52.6%)"));
        assert_eq!(delta(34., 37.).as_deref(), Some("−3 (8.1%)"));
        assert_eq!(delta(0., 2.).as_deref(), Some("−2 (100%)"));
        assert_eq!(delta(8., 0.), None);
        assert_eq!(delta(0., 0.), None);
    }
}
