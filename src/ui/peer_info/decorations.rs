//! Profile::TopBar, personal channel and the information boxes reached from the badges.
use super::*;
use crate::ui::{chats::ellipsize, history_menu::history_popup_frame, paint_icon, profile_badges};
use grammers_client::peer::Peer;
use grammers_tl_types::{enums as e, types as t};
mod badge;
mod gift;
mod inks;
mod rating;
pub(super) use gift::Gift;
pub(super) use inks::Inks;

macro_rules! svg {
    ($ui:expr,$path:literal) => {
        assets::load_svg_mask(
            $ui.ctx(),
            $path,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $path,
                ".svg"
            )),
            26,
        )
    };
}
pub(super) use svg;

pub(super) fn user(info: Option<&Info>) -> Option<&t::User> {
    let Peer::User(user) = info?.user.as_deref()? else {
        return None;
    };
    let e::User::User(data) = &user.raw else {
        return None;
    };
    Some(data)
}

fn track(ui: &egui::Ui, id: i64) {
    ui.ctx().data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<i64>>(egui::Id::unique("memberDocuments"))
            .push(id)
    });
}

pub(super) fn name(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    info: Option<&Info>,
    cover: Rect,
    inks: Inks,
    actions: &mut Vec<Action>,
) {
    let visible = !app.ayu.streamer_mode;
    let raw = user(info).filter(|_| visible);
    let verified = visible && (chat.verified || raw.is_some_and(|u| u.verified)
        || info.is_some_and(|i| i.verified));
    let premium = raw.is_some_and(|u| u.premium) && !app.ayu.hide_premium_statuses;
    let status = raw
        .and_then(|u| u.emoji_status.as_ref())
        .or_else(|| info.and_then(|i| i.channel_status.as_ref()))
        .filter(|_| visible && !app.ayu.hide_premium_statuses)
        .filter(|s| raw.is_none() || premium || (verified && matches!(s, e::EmojiStatus::Collectible(_))))
        .filter(|s| {
            crate::telegram::emoji_status::current(s).is_some_and(|(choice, until)| {
                choice.document != 0
                    && until.is_none_or(|time| i64::from(time) > crate::telegram::clock::server_time())
            })
        });
    let mark = (premium && !verified) || status.is_some();
    let badge = PeerId::from_bot_api_dialog_id(chat.id)
        .filter(|_| visible)
        .and_then(|id| id.bare_id())
        .and_then(crate::ayu::badges::lookup);
    let messages = (chat.direct_messages && !app.ayu.streamer_mode).then(|| {
        ui.painter().layout_no_wrap("СООБЩЕНИЯ".into(), crate::ui::theme::semibold(9.), color("windowSubTextFg"))
    });
    // TopBar places the status, Telegram check and Ayu badge independently.
    let width = f32::from(u8::from(mark) + u8::from(verified)) * 20.
        + if mark || verified { 4. } else { 0. }
        + if badge.is_some() { 24. } else { 0. }
        + messages.as_ref().map_or(0., |g| g.size().x + 8.);
    let title = app.display_text(
        info.and_then(|i| i.bot.as_ref())
            .map(|b| b.title(&chat.title))
            .unwrap_or_else(||app.chat_display_title(chat)),
    );
    let font = crate::ui::theme::semibold(14.);
    let geometry = super::cover_scroll::Labels::new(&app.peer_info, cover);
    let text = ellipsize(ui, title, font.clone(), (geometry.width - width).max(0.));
    let ink = inks.title;
    let galley = ui.painter().layout_no_wrap(text, font, ink);
    let label = Rect::from_min_size(
        geometry.at(galley.size().x + width, false),
        galley.size(),
    );
    if visible && label.width() > 0. {
        let id = ui.scope_id().with(("profile-title", chat.id, title));
        let _ = crate::ui::fragment::cover_label(
            ui, id, label, title, galley, ink, "Копировать имя", false,
        );
    } else {
        ui.painter().galley(label.min, galley, ink);
    }
    let messages_width = messages.as_ref().map_or(0., |g| g.size().x + 8.);
    if let Some(galley) = messages {
        let size = galley.size();
        let top = label.right_center() + vec2(4., -size.y / 2.);
        let tint = color("windowSubTextFg");
        ui.painter().rect_stroke(Rect::from_min_size(top, size + vec2(4., 0.)), 2., Stroke::new(1., tint), egui::StrokeKind::Inside);
        ui.painter().galley(top + vec2(2., 0.), galley, tint);
    }
    let mut center = label.right_center() + vec2(14. + messages_width, 0.);
    let tint = inks.badge;
    if mark {
        let rect = Rect::from_center_size(center, Vec2::splat(20.));
        if let Some((choice, _)) = status.and_then(crate::telegram::emoji_status::current) {
            track(ui, choice.document);
            app.emoji_panel.media.paint_inline_preview(
                ui,
                choice.document,
                rect,
                crate::ui::power::effective(ui.ctx()).emoji_status,
                tint,
            );
        } else {
            let tex = assets::load_adaptive_mask(ui.ctx(), "cover-premium", resource!("profile_premium"));
            paint_icon(ui.painter(), &tex, rect, tint);
        }
        {
            let hit = ui
                .interact(
                    rect,
                    ui.scope_id().with(("status", chat.id)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if let Some(e::EmojiStatus::Collectible(item)) = status {
                if hit.clicked() {
                    actions.push(Action::Collectible(item.slug.clone()));
                }
                badge::paint(ui,rect,cover,item,app.peer_info.badge_started,geometry.progress);
            } else if hit.clicked() {
                actions.push(Action::Premium);
            }
        }
        center.x += 20.;
    }
    if verified {
        let rect = Rect::from_center_size(center, Vec2::splat(20.));
        let star = assets::load_adaptive_mask(ui.ctx(), "cover-verified", resource!("profile_verified_star"));
        let check = assets::load_adaptive_mask(ui.ctx(), "cover-verified-check", resource!("profile_verified_check"));
        paint_icon(ui.painter(), &star, rect, inks.star);
        paint_icon(ui.painter(), &check, rect, inks.check);
        center.x += 20.;
    }
    if mark || verified { center.x += 4.; }
    if let Some(badge) = badge {
        if let Some(doc) = badge.document() {
            track(ui, doc);
        }
        profile_badges::paint_named(ui, app, badge, center, title, chat.id.is_negative(), inks.badge);
    }
}

pub(super) fn status(
    ui: &egui::Ui,
    app: &RAyugramApp,
    info: Option<&Info>,
    cover: Rect,
    inks: Inks,
    active: bool,
    text: &str,
    actions: &mut Vec<Action>,
) {
    let rating = info
        .and_then(|i| i.rating.as_ref())
        .filter(|_| !app.ayu.streamer_mode);
    let geometry = super::cover_scroll::Labels::new(&app.peer_info, cover);
    let extra = if rating.is_some() { 24. * (geometry.progress / 0.15).min(1.) } else { 0. };
    let font = FontId::proportional(13.);
    let text = ellipsize(ui, app.display_text(text), font.clone(), (geometry.width - extra).max(0.));
    let ink = inks.status.unwrap_or_else(|| {
        color(if active { "windowActiveTextFg" } else { "windowSubTextFg" })
    });
    let galley = ui.painter().layout_no_wrap(text, font, ink);
    let label = Rect::from_min_size(
        geometry.at(galley.size().x + extra, true) + vec2(extra, 0.), galley.size(),
    );
    ui.painter().galley(label.min, galley, ink);
    if geometry.progress > 0. && let Some(e::StarsRating::Rating(value)) = rating {
        let rect = Rect::from_center_size(label.left_center() - vec2(15., 0.), Vec2::splat(26.));
        if rating::shield(ui, rect, value.level, inks.rating_digits) {
            actions.push(Action::Rating);
        }
    }
}

pub(super) fn personal_channel(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    data: &Info,
    actions: &mut Vec<Action>,
) {
    let Some(peer) = data.personal_channel.as_deref() else {
        return;
    };
    let Some(post) = data.personal_post else {
        if field(ui, &title(peer), "Личный канал", true).clicked() {
            actions.push(Action::Personal(false));
        }
        return;
    };
    let Some(id) = peer.id().bot_api_dialog_id() else {
        return;
    };
    let chat = app
        .chats
        .iter()
        .chain(&app.archived_chats)
        .find(|chat| chat.id == id);
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 98.), Sense::click());
    let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.hovered() {
        ui.painter().rect_filled(
            r,
            0.,
            color(if hit.is_pointer_button_down_on() {
                "windowBgRipple"
            } else {
                "windowBgOver"
            }),
        );
    }
    app.request_avatar(id);
    widgets::avatar(
        ui,
        Rect::from_center_size(r.min + vec2(44., 36.), Vec2::splat(42.)),
        app.avatars.get(&id),
        &title(peer),
        id,
    );
    let start = r.min + vec2(79., 25.);
    let width = (r.width() - 99.).max(0.);
    let font = FontId::proportional(13.);
    let draw = |index: f32, s: &str, fg: &'static str, skip: f32| {
        let font = if index == 0. {
            crate::ui::theme::semibold(13.)
        } else {
            font.clone()
        };
        let text = ellipsize(
            ui,
            app.display_text(s),
            font.clone(),
            (width - skip).max(0.),
        );
        ui.painter().text(
            start + vec2(if index == 1. { skip } else { 0. }, index * 24.),
            Align2::LEFT_CENTER,
            text,
            font.clone(),
            color(fg),
        );
    };
    let message = app.message(id, post).or_else(|| {
        app.reply_previews
            .get(&(id, post))?
            .as_ref()
            .map(|r| &r.message)
    });
    let mut date_width = 0.;
    let known = chat.filter(|c| c.top_message == post);
    if let Some(stamp) = message
        .map(|m| m.timestamp)
        .or_else(|| known.map(|c| c.timestamp))
    {
        let now = Local::now();
        let stamp = if crate::telegram::clock::local_time(stamp)
            .is_some_and(|time| (now - time).num_seconds().abs() < 20 * 3600)
        {
            crate::model::format_message_time(stamp)
        } else {
            crate::model::format_list_time(stamp, now)
        };
        date_width = ui
            .painter()
            .text(
                pos2(r.right() - 20., start.y),
                Align2::RIGHT_CENTER,
                stamp,
                font.clone(),
                color("dialogsDateFg"),
            )
            .width();
    }
    draw(0., &title(peer), "windowBoldFg", date_width + 8.);
    if let Some(preview) = message
        .map(|m| {
            if m.text.is_empty()
                && let Some(media) = &m.media
            {
                media
                    .file_name
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| media.kind.label())
            } else {
                &m.text
            }
        })
        .or_else(|| known.map(|c| c.preview.as_str()))
    {
        let line = preview.split_whitespace().collect::<Vec<_>>().join(" ");
        let forwarded = message.map_or_else(
            || known.is_some_and(|c| c.preview_style.forwarded),
            |m| {
                m.forwarded_from.as_ref().is_some_and(|f| {
                    !f.imported || f.saved_from_sender_id.is_some() || f.saved_from_name.is_some()
                })
            },
        );
        let skip = if app.ayu.streamer_mode {
            0.
        } else {
            crate::ui::chats::paint_post_prefix(ui, start + vec2(0., 24.), known, forwarded)
        };
        draw(1., &line, "dialogsTextFg", skip);
    }
    let count = chat.and_then(|c| c.members_count).or_else(|| match peer {
        Peer::Channel(c) => c.raw.participants_count,
        _ => None,
    });
    let desc = count
        .map(|n| {
            format!(
                "Канал · {}",
                count_text(n, ["подписчик", "подписчика", "подписчиков"])
            )
        })
        .unwrap_or_else(|| "Канал".into());
    draw(2., &desc, "windowSubTextFg", 0.);
    if hit.clicked() || hit.middle_clicked() {
        actions.push(Action::Personal(
            hit.middle_clicked() || ui.input(|i| i.modifiers.command),
        ));
    }
    egui::Popup::context_menu(&hit)
        .gap(5.)
        .frame(history_popup_frame())
        .show(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.set_width(241.);
            let hit = crate::ui::chats::menu_row_with_padding(
                ui,
                app.assets.menu.get(&assets::MenuIcon::NewWindow),
                "Открыть в отдельном окне",
                color("windowFg"),
                13.,
            );
            if hit.clicked() || hit.secondary_clicked() {
                actions.push(Action::Personal(true));
                ui.close();
            }
        });
    divider(ui);
}

pub(super) fn open_channel(app: &mut RAyugramApp, window: bool) {
    let Some(Ok(info)) = app.peer_info.result.as_ref() else {
        return;
    };
    let Some(peer) = info.personal_channel.as_deref() else {
        return;
    };
    let chat = crate::telegram::discovery_chat(peer, title(peer));
    let id = chat.id;
    let post = info.personal_post;
    if window {
        app.remember_discovered_chat(chat);
        app.open_peer_window_at(id, post);
    } else if let Some(post) = post {
        app.peer_info = State::default();
        app.remember_discovered_chat(chat);
        app.open_search_message(id, post);
    } else {
        let parent = std::mem::take(&mut app.peer_info);
        open_link(app, chat);
        app.peer_info.parent_profile = Some(Box::new(parent));
    }
}

pub(super) fn number(value: i64) -> String {
    let raw = value.unsigned_abs().to_string();
    let mut out = String::new();
    if value < 0 {
        out.push('−');
    }
    for (index, c) in raw.chars().enumerate() {
        if index > 0 && (raw.len() - index) % 3 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

pub(super) fn dialog_frame(
    root: &egui::Ui,
    key: &str,
    height: f32,
    render: impl FnOnce(&mut egui::Ui, f32, f32),
) -> egui::ModalResponse<()> {
    let id = egui::Id::unique(key);
    let body = crate::ui::window::body_rect(root);
    let width = (body.width() - 20.).clamp(160., 364.);
    let h = (body.height() - 20.).max(160.).min(height);
    egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .constrain_to(body)
                .default_size(vec2(width, h))
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
        )
        .frame(egui::Frame::new().fill(color("windowBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(root.ctx(), |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            render(ui, width, h);
        })
}

pub(super) fn done_button(ui: &mut egui::Ui, width: f32, inset: f32, text: &str) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(width, 42. + inset), Sense::hover());
    let rect = Rect::from_min_size(r.min + vec2(inset, 0.), vec2(width - inset * 2., 42.));
    let response = ui
        .interact(rect, ui.scope_id().with("done"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.painter().rect_filled(
        rect,
        4.,
        color(if response.hovered() {
            "activeButtonBgOver"
        } else {
            "activeButtonBg"
        }),
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        crate::ui::theme::semibold(14.),
        color("activeButtonFg"),
    );
    response.clicked()
}

pub(super) fn dialog(root: &mut egui::Ui, app: &mut RAyugramApp, chat: &Chat) {
    if app.ayu.streamer_mode {
        app.peer_info.rating_open = false;
        app.peer_info.gift = None;
        return;
    }
    if app.peer_info.rating_open {
        let rating = app
            .peer_info
            .result
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .and_then(|i| i.rating.as_ref());
        if let Some(e::StarsRating::Rating(value)) = rating {
            if rating::show(root, value, chat.id == app.account.id) {
                app.peer_info.rating_open = false;
            }
        } else {
            app.peer_info.rating_open = false;
        }
    } else {
        gift::show(root, app, chat);
    }
}
