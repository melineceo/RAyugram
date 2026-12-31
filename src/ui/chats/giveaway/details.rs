//! boxes/gift_premium_box.cpp::GiveawayInfoBox
use super::*;
use crate::ui::channel_settings::modal_footer_button;
use grammers_tl_types::{
    enums::payments::GiveawayInfo as Info, types::payments::GiveawayInfo as Live,
};
pub(super) enum Origin {
    Post(Option<i64>, Info),
    Prize(data::Prize, Option<String>),
}
pub(super) struct Dialog {
    pub key: Key,
    pub origin: Origin,
    pub gift: Option<data::Gift>,
    pub error: Option<String>,
}
pub(super) struct Body {
    title: &'static str,
    pub(super) summary: Option<(String, bool)>,
    pub(super) text: String,
    pub(super) refund: Option<&'static str>,
}

fn date_only(date: i32) -> String {
    let Some(t) = crate::telegram::clock::local_time(date.into()) else {
        return String::new();
    };
    crate::model::full_day(t, t.year())
}
fn winner_text(n: i64, group: bool, many: bool, new: bool, channel: &str, start: i32) -> String {
    let key = match (new, group, many) {
        (true, _, true) => "lng_prizes_winners_new_of_many",
        (true, _, false) => "lng_prizes_winners_new_of_one",
        (_, true, true) => "lng_prizes_winners_all_of_many_group",
        (_, true, false) => "lng_prizes_winners_all_of_one_group",
        (_, false, true) => "lng_prizes_winners_all_of_many",
        (_, false, false) => "lng_prizes_winners_all_of_one",
    };
    let peer = if new {
        "пользователя"
    } else if group {
        "участника"
    } else {
        "подписчика"
    };
    let peers = if new {
        "пользователей"
    } else if group {
        "участников"
    } else {
        "подписчиков"
    };
    let rest = if many {
        " и ещё нескольких групп и каналов"
    } else {
        ""
    };
    let start_time = if new { " после {start_date}" } else { "" };
    let single = format!("{{count}} случайного {peer} {{channel}}{rest}{start_time}");
    let plural = format!("{{count}} случайных {peers} {{channel}}{rest}{start_time}");
    number(key, n, &single, &plural, &plural)
        .replace("{start_date}", &format!("**{}**", compact_date(start)))
        .replace("{channel}", channel)
}

fn participation(
    app: &App,
    r: &Live,
    many: bool,
    group: bool,
    channel: &str,
    date: &str,
) -> Option<String> {
    if r.preparing_results {
        return None;
    }
    if let Some(id) = r.admin_disallowed_chat_id.and_then(data::channel_id) {
        let administrator = peer(app, id);
        let template = if administrator.map_or(group, |v| v.kind == ChatKind::Group) {
            tr(
                "lng_prizes_how_no_admin_group",
                "Вы не можете участвовать в этом розыгрыше, поскольку являетесь администратором участвующей группы ({channel}).",
            )
        } else {
            tr(
                "lng_prizes_how_no_admin",
                "Вы не можете участвовать в этом розыгрыше, поскольку являетесь администратором участвующего канала ({channel}).",
            )
        };
        let name = administrator.map(|p| format!("**{}**", literal(app.chat_display_title(p))));
        return Some(template.replace("{channel}", name.as_deref().unwrap_or(channel)));
    }
    if let Some(time) = r.joined_too_early_date {
        let template = if group {
            tr(
                "lng_prizes_how_no_joined_group",
                "Вы не можете участвовать в этом розыгрыше, так как вступили в группу {date}, до начала розыгрыша.",
            )
        } else {
            tr(
                "lng_prizes_how_no_joined",
                "Вы не можете участвовать в этом розыгрыше, так как подписались на канал {date}, до начала розыгрыша.",
            )
        };
        return Some(template.replace("{date}", &format!("**{}**", compact_date(time))));
    }
    if r.disallowed_country.as_ref().is_some_and(|v| !v.is_empty()) {
        return Some(tr("lng_prizes_how_no_country","Вы не можете участвовать в этом розыгрыше, поскольку Ваша страна не входит в список стран розыгрыша.").into());
    }
    let text = match (r.participating, many) {
        (true, true) => tr(
            "lng_prizes_how_yes_joined_many",
            "Вы участвуете в этом розыгрыше, так как подписаны на {channel} и другие указанные группы и каналы.",
        ),
        (true, false) => tr(
            "lng_prizes_how_yes_joined_one",
            "Вы участвуете в этом розыгрыше, так как подписаны на {channel}.",
        ),
        (false, true) => tr(
            "lng_prizes_how_participate_many",
            "Для участия подпишитесь на {channel} и другие указанные группы и каналы до {date}.",
        ),
        (false, false) => tr(
            "lng_prizes_how_participate_one",
            "Для участия подпишитесь на {channel} до {date}.",
        ),
    };
    Some(text.replace("{date}", date).replace("{channel}", channel))
}

pub(super) fn body(app: &App, g: &Giveaway, chat: i64, info: &Info) -> Body {
    let origin = g.channels.first().copied().unwrap_or(chat);
    let first = peer(app, origin).or_else(|| peer(app, chat));
    let name = first.map(|c| app.chat_display_title(c)).unwrap_or("канал");
    let channel = format!("**{}**", literal(name));
    let group = first.is_some_and(|c| c.kind == ChatKind::Group);
    let many = g.channels.len() > 1 || g.results.as_ref().is_some_and(|r| r.additional_peers > 0);
    let quantity = i64::from(g.quantity) + g.results.as_ref().map_or(0, |v| i64::from(v.unclaimed));
    let (live, ended, start) = match info {
        Info::Info(v) => (Some(v), None, v.start_date),
        Info::Results(v) => (None, Some(v), v.start_date),
    };
    let title = if ended.is_some() {
        tr("lng_prizes_end_title", "Розыгрыш завершён")
    } else {
        tr("lng_prizes_how_title", "О розыгрыше")
    };
    let num = ended
        .filter(|r| r.winners_count > 0)
        .map_or(quantity, |r| r.winners_count.into());
    let summary = ended.and_then(|r| {
        if r.gift_code_slug.as_ref().is_some_and(|v| !v.is_empty()) {
            Some((
                tr(
                    "lng_prizes_you_won",
                    "Вы выиграли приз в этом розыгрыше {cup}",
                )
                .replace("{cup}", "🏆"),
                true,
            ))
        } else if let Some(value) = r.stars_prize.filter(|v| *v > 0) {
            Some((
                tr(
                    "lng_prizes_you_won_credits",
                    "Вы выиграли {amount} в этом розыгрыше {cup}",
                )
                .replace("{cup}", "🏆")
                .replace(
                    "{amount}",
                    &format!("**{}**", stars("lng_prizes_you_won_credits_amount", value)),
                ),
                true,
            ))
        } else if !r.refunded {
            Some((
                tr(
                    "lng_prizes_you_didnt",
                    "Вы не выиграли приз в этом розыгрыше.",
                )
                .to_owned(),
                false,
            ))
        } else {
            None
        }
    });
    let admins=if g.stars>0{
        let template=if group{tr("lng_prizes_credits_admins_group","администраторами **{channel}**, оплатившими **{amount}** для участников группы")}
            else{tr("lng_prizes_credits_admins","администраторами **{channel}**, оплатившими **{amount}** для своих подписчиков")};
        template.replace("{amount}",&stars("lng_prizes_credits_admins_amount",g.stars)).replace("**{channel}**","{channel}")
    }else{
        let key=if group{"lng_prizes_admins_group"}else{"lng_prizes_admins"};
        let for_whom=if group{"участников группы"}else{"своих подписчиков"};
        let template=|s:&str|format!("администраторами {{channel}}, оплатившими **{{count}} {s} Telegram Premium** {{duration}} для {for_whom}");
        number(key,quantity,&template("подписку"),&template("подписки"),&template("подписок")).replace("{duration}",&g.duration())
    }.replace("{channel}",&channel);
    let intro = if ended.is_some() {
        tr("lng_prizes_end_text", "Розыгрыш был организован {admins}.")
    } else {
        tr("lng_prizes_how_text", "Розыгрыш организован {admins}.")
    };
    let mut paragraphs = vec![intro.replace("{admins}", &admins)];
    if !g.extra.is_empty() {
        let (key, actor) = if group {
            ("lng_prizes_additional_added_group", "группы")
        } else {
            ("lng_prizes_additional_added", "канала")
        };
        let fallback = format!(
            "{{channel}} также вручит дополнительный приз: **{{count}} x {{prize}}**. За предоставление этого приза отвечают администраторы {actor}."
        );
        paragraphs.push(
            number(key, quantity, &fallback, &fallback, &fallback)
                .replace("{prize}", &literal(&g.extra))
                .replace("{channel}", &channel),
        );
    }
    let winners = winner_text(num, group, many, g.only_new, &channel, start);
    let when = if ended.is_some() {
        tr(
            "lng_prizes_end_when_finish",
            "{date} Telegram автоматически выбрал {winners}.",
        )
    } else {
        tr(
            "lng_prizes_how_when_finish",
            "{date} Telegram автоматически выберет {winners}.",
        )
    };
    let date = format!("**{}**", date_only(g.until));
    let mut finish = when.replace("{date}", &date).replace("{winners}", &winners);
    if let Some(used) = ended.and_then(|r| r.activated_count).filter(|v| *v > 0) {
        finish.push(' ');
        finish.push_str(&number(
            "lng_prizes_end_activated",
            used.into(),
            "**{count}** победитель уже использовал подарочную ссылку.",
            "**{count}** победителя уже использовали подарочные ссылки.",
            "**{count}** победителей уже использовали подарочные ссылки.",
        ));
    }
    paragraphs.push(finish);
    if let Some(reason) = live.and_then(|r| participation(app, r, many, group, &channel, &date)) {
        paragraphs.push(reason)
    }
    let refund = ended.filter(|r| r.refunded).map(|_| {
        if group {
            tr(
                "lng_prizes_cancelled_group",
                "Группа отменила розыгрыш и вернула средства за призы.",
            )
        } else {
            tr(
                "lng_prizes_cancelled",
                "Канал отменил розыгрыш и вернул средства за призы.",
            )
        }
    });
    Body {
        title,
        summary,
        text: paragraphs.join("\n\n"),
        refund,
    }
}

fn layout(ui: &egui::Ui, text: &str, fg: Color32, width: f32) -> Arc<Galley> {
    let mut job = format_job(text, 14., 22., fg);
    job.wrap.max_width = width.max(1.);
    crate::ui::theme::pixel_text(ui.painter().layout_job(job))
}
fn paragraph(ui: &mut egui::Ui, line: Arc<Galley>, bg: Option<Color32>) {
    let pad = if bg.is_some() { 10. } else { 0. };
    let (area, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), line.size().y + pad * 2.),
        Sense::hover(),
    );
    if let Some(bg) = bg {
        ui.painter().rect_filled(area, 6., bg);
    }
    ui.painter().galley(
        area.min + vec2(if bg.is_some() { 8. } else { 0. }, pad),
        line,
        color("boxTextFg"),
    );
}

pub(super) fn show(root: &egui::Ui, app: &mut App, dialog: &Dialog) -> bool {
    if app.ayu.streamer_mode {
        return false;
    }
    let post = match &dialog.origin {
        Origin::Post(event, info) => {
            let Some(g) = source(app, dialog.key, *event) else {
                return false;
            };
            Some((g, info))
        }
        Origin::Prize(expected, receipt) => {
            let Some(message) = prize::current(app, dialog.key, *expected) else {
                return false;
            };
            if let Some(id) = receipt {
                let date = message.timestamp;
                return prize::receipt(root, app, dialog.key, *expected, date, id);
            }
            None
        }
    };
    if let Some(gift) = &dialog.gift {
        let display = GiftDisplay {
            id: egui::Id::unique(("giveaway-prize", dialog.key)),
            gift,
            error: dialog.error.as_deref(),
            pending: app.channel_tools.giveaways.busy_gift(),
            recipient_only: false,
        };
        let (keep, apply) = gift_box(root, app, display);
        if apply {
            request(app, dialog.key, Request::Apply(gift.slug.clone()));
        }
        return keep;
    }
    let screen = crate::ui::window::body_rect(root);
    let w = 320_f32.min((screen.width() - 20.).max(150.));
    let width = w - 48.;
    let Some((g, info)) = post else { return false };
    let body = body(app, g, dialog.key.0, info);
    let summary = body.summary.as_ref().map(|(s, won)| {
        layout(
            root,
            s,
            color(if *won {
                "windowActiveTextFg"
            } else {
                "boxTextFg"
            }),
            width - 16.,
        )
    });
    let refund = body
        .refund
        .map(|s| layout(root, s, color("attentionButtonFg"), width - 16.));
    let text = layout(root, &body.text, color("boxTextFg"), width);
    let error = dialog
        .error
        .as_ref()
        .map(|s| layout(root, s, color("attentionButtonFg"), width));
    let h = text.size().y
        + 8.
        + summary.as_ref().map_or(0., |g| g.size().y + 28.)
        + refund.as_ref().map_or(0., |g| g.size().y + 28.)
        + error.as_ref().map_or(0., |g| g.size().y + 8.);
    let h = h.min((screen.height() - 142.).max(30.));
    let mut close = false;
    let mut check = false;
    let gift = match info {
        Info::Results(r) => r.gift_code_slug.as_ref().filter(|s| !s.is_empty()),
        _ => None,
    };
    let id = egui::Id::unique(("giveaway-details", dialog.key));
    let resp = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .constrain_to(screen)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
        )
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(root.ctx(), |ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let (header, _) = ui.allocate_exact_size(vec2(w, 48.), Sense::hover());
            ui.painter().text(
                header.left_center() + vec2(24., 0.),
                Align2::LEFT_CENTER,
                body.title,
                semibold(16.),
                color("boxTitleFg"),
            );
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(Rect::from_min_size(
                    header.left_bottom() + vec2(24., 0.),
                    vec2(width, h),
                )),
                |ui| {
                    ui.set_min_height(h);
                    egui::ScrollArea::vertical()
                        .id_salt(id)
                        .max_height(h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if let Some(s) = summary {
                                paragraph(ui, s, Some(color("boxDividerBg")));
                                ui.add_space(8.)
                            }
                            paragraph(ui, text, None);
                            ui.add_space(8.);
                            if let Some(line) = refund {
                                paragraph(ui, line, Some(color("attentionButtonBgOver")));
                                ui.add_space(8.)
                            }
                            if let Some(line) = error {
                                paragraph(ui, line, None);
                                ui.add_space(8.)
                            }
                        });
                },
            );
            let (footer, _) = ui.allocate_exact_size(vec2(w, 54.), Sense::hover());
            let mut right = footer.right() - 10.;
            if gift.is_some() {
                (check, right) = modal_footer_button(
                    ui,
                    footer,
                    right,
                    tr("lng_prizes_view_prize", "Посмотреть приз"),
                    !app.channel_tools.giveaways.busy_gift(),
                );
            }
            close = modal_footer_button(
                ui,
                footer,
                right,
                if gift.is_some() {
                    "Отмена"
                } else {
                    "Закрыть"
                },
                true,
            )
            .0;
        });
    if check && let Some(slug) = gift {
        request(app, dialog.key, Request::Check(slug.clone()));
    }
    !close && !resp.should_close()
}

pub(in crate::ui) struct GiftDisplay<'a> {
    pub id: egui::Id,
    pub gift: &'a data::Gift,
    pub error: Option<&'a str>,
    pub pending: bool,
    /// Only the recipient has a code. Do not build a link or offer activation.
    pub recipient_only: bool,
}
pub(in crate::ui) fn gift_box(
    root: &egui::Ui,
    app: &mut App,
    display: GiftDisplay<'_>,
) -> (bool, bool) {
    let GiftDisplay {
        id,
        gift,
        error,
        pending,
        recipient_only,
    } = display;
    use crate::ui::settings_store::artwork;
    let screen = crate::ui::window::body_rect(root);
    let w = 364_f32.min((screen.width() - 20.).max(200.));
    let used = gift.used.is_some();
    let url = if recipient_only {
        String::new()
    } else {
        format!("https://t.me/giftcode/{}", gift.slug)
    };
    let mut close = false;
    let mut share = false;
    let mut jump = None;
    let mut apply = false;
    let mut open = None;
    let modal = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .constrain_to(screen)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
        )
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(root.ctx(), |ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            egui::ScrollArea::vertical()
                .max_height((screen.height() - 115.).max(140.))
                .show(ui, |ui| {
                    let (cover, _) = ui.allocate_exact_size(vec2(w, 195.), Sense::hover());
                    crate::ui::settings_store::premium_star(
                        ui,
                        Rect::from_center_size(
                            cover.center_top() + vec2(0., 54.),
                            Vec2::splat(80.),
                        ),
                        false,
                    );
                    let (title, about) = if used {
                        (
                            tr("lng_gift_link_used_title", "Использованная ссылка"),
                            tr(
                                "lng_gift_link_used_about",
                                "По этой ссылке была активирована\nподписка **Telegram Premium**.",
                            ),
                        )
                    } else {
                        (
                            tr("lng_gift_link_title", "Подарочная ссылка"),
                            tr(
                                "lng_gift_link_about",
                                "По этой ссылке можно активировать\nподписку **Telegram Premium**.",
                            ),
                        )
                    };
                    ui.painter().text(
                        cover.center_top() + vec2(0., 111.),
                        Align2::CENTER_CENTER,
                        title,
                        semibold(20.),
                        color("boxTitleFg"),
                    );
                    let recipient;
                    let about=if recipient_only{
                        let name=gift.to.as_ref().map_or("",|(_,s)|s.as_str());
                        recipient=tr("lng_gift_link_pending_about","Эта ссылка позволит {user} активировать подписку **Telegram Premium**.").replace("{user}",&literal(name));
                        recipient.as_str()
                    }else{about};
                    let mut job = format_job(about, 14., 20., color("boxTextFg"));
                    job.halign = Align::Center;
                    job.wrap.max_width = w - 48.;
                    let galley = ui.painter().layout_job(job);
                    ui.painter().galley(
                        cover.center_top() + vec2(0., 133.),
                        galley,
                        color("boxTextFg"),
                    );
                    if recipient_only && let Some((peer,_))=gift.to.as_ref() &&
                      ui.interact(Rect::from_min_max(cover.min+vec2(24.,133.),cover.max-vec2(24.,0.)),id.with("recipient"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked(){
                        open=Some(*peer);
                    }
                    let x =
                        Rect::from_min_size(cover.right_top() - vec2(44., 0.), Vec2::splat(44.));
                    let hit = ui
                        .interact(x, id.with("close"), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let ink = color(if hit.hovered() {
                        "boxTitleCloseFgOver"
                    } else {
                        "boxTitleCloseFg"
                    });
                    for s in [-1., 1.] {
                        ui.painter().line_segment(
                            [x.center() - vec2(6., s * 6.), x.center() + vec2(6., s * 6.)],
                            Stroke::new(1.5, ink),
                        );
                    }
                    close = hit.clicked();
                    ui.add_space(8.);
                    let (row, _) = ui.allocate_exact_size(vec2(w, 40.), Sense::hover());
                    let link = row.shrink2(vec2(24., 0.));
                    let hit = ui
                        .interact(link, id.with("link"), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    ui.painter().rect_filled(
                        link,
                        6.,
                        color(if hit.hovered() {
                            "windowBgOver"
                        } else {
                            "boxDividerBg"
                        }),
                    );
                    if recipient_only{
                        use crate::ui::spoiler;
                        spoiler::fill(ui.painter(),link.shrink2(vec2(22.,10.)),spoiler::Kind::Text,color("windowActiveTextFg"));
                        if hit.clicked(){app.peer_info.contact_notice=Some((Instant::now(),tr("lng_gift_link_pending_toast","Ссылку видит только получатель.").into()));}
                    }else{
                    let mut job = egui::text::LayoutJob::simple_singleline(
                        url.trim_start_matches("https://").to_string(),
                        semibold(14.),
                        color("windowActiveTextFg"),
                    );
                    job.wrap = egui::text::TextWrapping::truncate_at_width(link.width() - 16.);
                    let galley = ui.painter().layout_job(job);
                    ui.painter().galley(
                        link.center() - galley.size() / 2.,
                        galley,
                        color("windowActiveTextFg"),
                    );
                    if hit.clicked() {
                        ui.ctx().copy_text(url.clone());
                        app.status_notice =
                            Some(("Ссылка скопирована".to_string(), Instant::now()));
                    }
                    }
                    ui.add_space(12.);
                    let mut rows = Vec::new();
                    if let Some((id, name)) = &gift.from {
                        rows.push((
                            tr("lng_gift_link_label_from", "От кого"),
                            name.clone(),
                            Some(*id),
                            false,
                        ));
                    rows.push((
                        tr("lng_gift_link_label_to", "Кому"),
                        gift.to
                            .as_ref()
                            .map(|(_, n)| n.to_owned())
                            .unwrap_or_else(|| {
                                tr("lng_gift_link_label_to_unclaimed", "Нет получателя").into()
                            }),
                        gift.to.as_ref().map(|(id, _)| *id),
                        false,
                    ));
                    }
                    let duration = data::duration(gift.days);
                    rows.push((
                        tr("lng_gift_link_label_gift", "Подарок"),
                        tr("lng_gift_link_gift_premium", "Telegram Premium {duration}")
                            .replace("{duration}", &duration),
                        None,
                        false,
                    ));
                    if !recipient_only && gift.from.is_some(){
                    let reason = if gift.giveaway && gift.to.is_none(){
                        tr("lng_gift_link_reason_unclaimed","Невостребованный приз")
                    }else if gift.giveaway {
                        tr("lng_gift_link_reason_giveaway", "Розыгрыш")
                    } else {
                        tr("lng_gift_link_reason_chosen", "Вас выбрал канал")
                    };
                    rows.push((
                        tr("lng_gift_link_label_reason", "Причина"),
                        reason.to_owned(),
                        None,
                        gift.source.is_some(),
                    ));
                    }
                    rows.push((
                        tr("lng_gift_link_label_date", "Дата"),
                        compact_date(gift.date),
                        None,
                        false,
                    ));
                    for (label, text, peer, reason) in rows {
                        let (row, _) = ui.allocate_exact_size(vec2(w, 36.), Sense::hover());
                        let r = row.shrink2(vec2(24., 0.));
                        ui.painter().text(
                            r.left_center(),
                            Align2::LEFT_CENTER,
                            label,
                            FontId::proportional(13.),
                            color("windowSubTextFg"),
                        );
                        let fg = color(if reason || peer.is_some() {
                            "windowActiveTextFg"
                        } else {
                            "boxTextFg"
                        });
                        let mut job =
                            egui::text::LayoutJob::simple_singleline(text, semibold(13.), fg);
                        job.wrap =
                            egui::text::TextWrapping::truncate_at_width((r.width() - 79.).max(1.));
                        let galley = ui.painter().layout_job(job);
                        ui.painter().galley(
                            r.right_center() - vec2(galley.size().x, galley.size().y / 2.),
                            galley,
                            fg,
                        );
                        if (reason || peer.is_some())
                            && ui
                                .interact(r, id.with(label), Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                        {
                            if reason {
                                jump = gift.source
                            } else {
                                open = peer
                            }
                        }
                    }
                    let footer = if recipient_only{tr("lng_gift_link_pending_footer","Эта ссылка ещё не активирована.").to_owned()}else if let Some(date) = gift.used {
                        tr("lng_gift_link_used_footer", "Ссылка использована {date}.")
                            .replace("{date}", &compact_date(date))
                    } else {
                        tr("lng_gift_link_also_send", "Вы также можете {link} другу.").replace(
                            "{link}",
                            tr("lng_gift_link_also_send_link", "отправить ссылку"),
                        )
                    };
                    ui.add_space(9.);
                    let mut job = format_job(
                        &footer,
                        13.,
                        18.,
                        color(if used || recipient_only {
                            "windowSubTextFg"
                        } else {
                            "windowActiveTextFg"
                        }),
                    );
                    job.wrap.max_width = w - 44.;
                    job.halign = Align::Center;
                    let galley = ui.painter().layout_job(job);
                    let (r, hit) = ui.allocate_exact_size(
                        vec2(w, galley.size().y),
                        if used || recipient_only { Sense::hover() } else { Sense::click() },
                    );
                    ui.painter()
                        .galley(r.center_top(), galley, color("boxTextFg"));
                    if !used && !recipient_only {
                        share = hit
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                    }
                    if let Some(s) = error {
                        ui.add_space(8.);
                        let line = layout(ui, s, color("boxTextFgError"), w - 44.);
                        paragraph(ui, line, Some(color("attentionButtonBgOver")))
                    }
                    ui.add_space(4.);
                });
            if recipient_only{
                ui.add_space(6.);
                let (r,_)=ui.allocate_exact_size(vec2(w,46.),Sense::hover());
                let target=Rect::from_min_size(r.right_top()-vec2(104.,0.),vec2(96.,40.));
                let button=ui.interact(target,id.with("back"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                if button.hovered(){ui.painter().rect_filled(target,6.,color("windowBgOver"));}
                ui.painter().text(target.center(),Align2::CENTER_CENTER,tr("lng_close","Закрыть"),semibold(14.),color("windowActiveTextFg"));
                close |= button.clicked();
                return;
            }
            let (r, _) = ui.allocate_exact_size(vec2(w, 75.), Sense::hover());
            let button = Rect::from_min_size(r.min + vec2(22., 11.), vec2(w - 44., 42.));
            let hit = ui.interact(
                button,
                id.with("use"),
                if pending {
                    Sense::hover()
                } else {
                    Sense::click()
                },
            );
            let painter = ui.painter();
            painter.rect_filled(button, 21., artwork::premium_gradient(0.52));
            if pending {
                egui::Spinner::new()
                    .color(Color32::WHITE)
                    .paint_at(ui, button);
            } else {
                painter.text(
                    button.center(),
                    Align2::CENTER_CENTER,
                    if used {
                        "ОК"
                    } else {
                        tr("lng_gift_link_use", "Активировать")
                    },
                    semibold(14.),
                    Color32::WHITE,
                );
                if hit
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    if used { close = true } else { apply = true }
                }
            }
        });
    let apply = apply && !used && !pending && !recipient_only;
    if share {
        crate::ui::forwarding::share_link(app, url);
        return (false, false);
    }
    if let Some((id, msg)) = jump {
        app.open_saved_original(id, msg);
        return (false, false);
    }
    if let Some(peer) = open {
        app.open_peer_link(
            crate::telegram::directory::PeerTarget::Id(peer),
            crate::telegram::directory::Destination::Profile,
        );
        return (false, false);
    }
    (!close && !modal.should_close(), apply)
}
