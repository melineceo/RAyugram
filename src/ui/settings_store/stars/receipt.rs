use super::*;
use crate::telegram::directory::{Destination, PeerTarget};

use std::time::{Duration, Instant};

fn cover_key(app: &RAyugramApp, tx: &Transaction) -> egui::Id {
    egui::Id::unique(("receipt-artwork", app.account.id, tx.peer, tx.date, &tx.id))
}

pub(super) fn load(app: &mut RAyugramApp, tx: &Transaction) {
    let key = cover_key(app, tx);
    if let Some(cover) = &tx.cover
        && !app
            .store_settings
            .receipt_covers
            .iter()
            .any(|cover| cover.key == key)
        && !app
            .store_settings
            .error
            .contains_key(&Query::ReceiptArtwork(key))
    {
        request(
            app,
            Query::ReceiptArtwork(key),
            Request::ReceiptArtwork(cover.clone()),
        );
    }
}

pub(super) fn texture(
    ui: &egui::Ui,
    app: &RAyugramApp,
    tx: &Transaction,
) -> Option<egui::TextureHandle> {
    let key = cover_key(app, tx);
    let cover = app
        .store_settings
        .receipt_covers
        .iter()
        .find(|c| c.key == key)?;
    Some(
        cover
            .texture
            .get_or_init(|| {
                crate::ui::assets::load_image(ui.ctx(), "receipt-cover", (*cover.pixels).clone())
            })
            .clone(),
    )
}

pub(super) fn paint(ui: &egui::Ui, texture: &egui::TextureHandle, rect: Rect) {
    let size = texture.size_vec2();
    let square = Rect::from_center_size(egui::pos2(0.5, 0.5), Vec2::splat(size.min_elem()) / size);
    egui::Image::new(egui::load::SizedTexture::new(texture.id(), rect.size()))
        .uv(square)
        .corner_radius(6)
        .paint_at(ui, rect);
}

pub(super) fn cover(ui: &mut egui::Ui, app: &RAyugramApp, tx: &Transaction) {
    if let Some(texture) = texture(ui, app, tx) {
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 90.), Sense::hover());
        let rect = Rect::from_center_size(area.center() + vec2(0., 3.), Vec2::splat(60.));
        paint(ui, &texture, rect);
    } else {
        details_avatar(ui, app, &tx.partner, tx.peer);
        ui.add_space(6.);
    }
}

fn copied_toast(ui: &egui::Ui, app: &mut RAyugramApp) {
    let Some(start) = app.store_settings.receipt_copied_at else {
        return;
    };
    let elapsed = start.elapsed().as_secs_f32();
    let fade = crate::ui::power::interface_duration(ui.ctx(), 1.);
    if elapsed >= 1.5 + fade {
        app.store_settings.receipt_copied_at = None;
        return;
    }
    let label = crate::telegram::store_settings::bot_payments::label(
        "lng_credits_box_history_entry_id_copied",
        1,
        "ID операции скопирован.",
        &[],
    );
    let opacity = if fade > 0. {
        (elapsed / (0.2 * fade))
            .min(1. - (elapsed - 1.5).max(0.) / fade)
            .min(1.)
    } else {
        1.
    };
    let mut painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::unique("receipt-id-toast"),
    ));
    painter.set_opacity(opacity);
    let fg = color("toastFg");
    let text = painter.layout_no_wrap(label, FontId::proportional(13.), fg);
    let rect = Rect::from_center_size(
        ui.ctx().content_rect().center() + vec2(0., if cfg!(windows) { 12. } else { 0. }),
        vec2(text.size().x + 66., 45.),
    );
    painter.rect_filled(rect, 8., color("toastBg"));
    let icon = Rect::from_center_size(rect.left_center() + vec2(29., 0.), Vec2::splat(20.));
    crate::ui::dialog_quick::animation::paint_asset(
        &painter,
        include_bytes!("../../../../assets/icons/toast-copy.tgs"),
        icon,
        elapsed.into(),
        None,
    );
    painter.galley(
        rect.left_center() + vec2(47., -text.size().y / 2.),
        text,
        fg,
    );
    ui.ctx()
        .request_repaint_after(if opacity < 1. || elapsed >= 1.5 {
            Duration::from_millis(16)
        } else {
            Duration::from_secs_f32(1.5 - elapsed)
        });
}

#[derive(Copy, Clone)]
enum Kind {
    Person(Option<i64>),
    Post(Option<i64>, i32),
    Copy,
    Text,
}

pub(super) fn table(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    tx: &Transaction,
    post_owner: Option<i64>,
) {
    let date = date_text(tx.date, false);
    let name = app.display_text(&tx.partner);
    let mut rows = vec![(
        if tx.outgoing {
            if post_owner.is_some() {
                "Кому"
            } else {
                "Получатель"
            }
        } else if post_owner.is_some() {
            "От"
        } else {
            "Отправитель"
        },
        name,
        Kind::Person(tx.peer),
    )];
    if let Some((message, link, reaction)) = &tx.post {
        rows.push((
            if *reaction {
                "Сообщение"
            } else {
                "Медиаконтент"
            },
            link.as_str(),
            Kind::Post(post_owner.or(tx.peer), *message),
        ));
    }
    if !tx.id.is_empty() {
        rows.push(("ID операции", &tx.id, Kind::Copy));
    }
    rows.push(("Дата", &date, Kind::Text));
    paint_rows(ui, app, &rows);
}

pub(in crate::ui) fn prize_table(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    channel: i64,
    title: &str,
    post: i32,
    count: i64,
    date: i32,
    id: &str,
) {
    use crate::telegram::{giveaway::stars, settings_security::labels::tr};
    let date = date_text(date, false);
    let amount = stars("lng_gift_stars_title", count);
    let user = app.account.name.clone();
    let rows = [
        (
            tr("lng_credits_box_history_entry_peer_in", "От кого"),
            title,
            Kind::Person(Some(channel)),
        ),
        (
            tr("lng_gift_link_label_to", "Кому"),
            user.as_str(),
            Kind::Person(Some(app.account.id)),
        ),
        (
            tr("lng_gift_link_label_gift", "Подарок"),
            &amount,
            Kind::Text,
        ),
        (
            tr("lng_gift_link_label_reason", "Причина"),
            tr("lng_gift_link_reason_giveaway", "Розыгрыш"),
            Kind::Post(Some(channel), post),
        ),
        (
            tr("lng_credits_box_history_entry_id", "ID операции"),
            id,
            Kind::Copy,
        ),
        (tr("lng_gift_link_label_date", "Дата"), &date, Kind::Text),
    ];
    paint_rows(ui, app, &rows);
}

fn paint_rows(ui: &mut egui::Ui, app: &mut RAyugramApp, rows: &[(&str, &str, Kind)]) {
    ui.add_space(14.);
    let width = (ui.available_width() - 48.).max(120.);
    let col = 116f32.min(width * 0.42);
    let border = egui::Stroke::new(
        1.,
        color("windowBgOver").lerp_to_gamma(color("windowSubTextFg"), 0.17),
    );
    let mut go = None;
    let mut total = Rect::NOTHING;
    for (index, (title, value, kind)) in rows.iter().copied().enumerate() {
        let peer = if let Kind::Person(id) = kind {
            id
        } else {
            None
        };
        let enabled = peer.is_some() || matches!(kind, Kind::Copy | Kind::Post(Some(_), _));
        let fg = color(if enabled {
            "windowActiveTextFg"
        } else {
            "windowFg"
        });
        let font = if matches!(kind, Kind::Copy) {
            FontId::monospace(11.)
        } else {
            FontId::proportional(12.)
        };
        let inset = if peer.is_some() { 44. } else { 13. };
        let mut job = egui::text::LayoutJob::simple(
            if matches!(kind, Kind::Copy) {
                value.replace('-', "―")
            } else {
                value.to_string()
            },
            font,
            fg,
            (width - col - inset - 12.).max(12.),
        );
        if matches!(kind, Kind::Copy) {
            job.sections[0].format.line_height = Some(14.);
        }
        job.wrap.break_anywhere = true;
        let galley = ui.painter().layout_job(job);
        let height = (galley.size().y + 19.).max(38.);
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let rect = Rect::from_center_size(area.center(), vec2(width, height));
        total = total.union(rect);
        let (left, right) = rect.split_left_right_at_x(rect.left() + col);
        let p = ui.painter_at(rect);
        p.rect_filled(
            left,
            egui::CornerRadius {
                nw: if index == 0 { 6 } else { 0 },
                sw: if index + 1 == rows.len() { 6 } else { 0 },
                ne: 0,
                se: 0,
            },
            color("windowBgOver"),
        );
        if index != 0 {
            p.line_segment([rect.left_top(), rect.right_top()], border);
        }
        p.line_segment([left.right_top(), left.right_bottom()], border);
        p.text(
            left.left_top() + vec2(14., 10.),
            Align2::LEFT_TOP,
            title,
            FontId::proportional(12.),
            color("windowFg"),
        );
        if let Some(id) = peer {
            app.request_avatar(id);
            crate::ui::widgets::avatar(
                ui,
                Rect::from_center_size(right.left_center() + vec2(24., 0.), Vec2::splat(24.)),
                app.avatar_for(id),
                value,
                id,
            );
        }
        p.galley(
            right.left_center() + vec2(inset, -galley.size().y / 2.),
            galley,
            fg,
        );
        if enabled {
            let response = ui
                .interact(
                    right,
                    ui.scope_id().with(("receipt-value", index)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                match kind {
                    Kind::Person(peer) => go = peer.map(|id| (id, Destination::Profile)),
                    Kind::Post(peer, id) => {
                        go = peer.map(|owner| (owner, Destination::Message(id)))
                    }
                    Kind::Copy => {
                        ui.ctx().copy_text(value.replace('―', "-"));
                        app.store_settings.receipt_copied_at = Some(Instant::now());
                    }
                    Kind::Text => (),
                }
            }
        }
    }
    ui.painter()
        .rect_stroke(total, 6, border, egui::StrokeKind::Inside);
    copied_toast(ui, app);
    if let Some((peer, dest)) = go {
        app.show_settings = false;
        app.open_peer_link(PeerTarget::Id(peer), dest);
        ui.close();
    }
}
pub(in crate::ui) fn terms(ui: &mut egui::Ui) {
    let mut job = egui::text::LayoutJob::default();
    job.halign = egui::Align::Center;
    job.wrap.max_width = (ui.available_width() - 48.).max(40.);
    for (text, key) in [
        ("Применяются ", "windowSubTextFg"),
        ("Пользовательское соглашение", "windowActiveTextFg"),
        ("\nпокупки и использования звёзд.", "windowSubTextFg"),
    ] {
        job.append(
            text,
            0.,
            egui::TextFormat::simple(FontId::proportional(13.), color(key)),
        );
    }
    let galley = ui.painter().layout_job(job);
    let rect = ui.allocate_response(galley.size(), Sense::hover()).rect;
    let pos = rect.center_top();
    let hit = galley
        .pos_from_cursor(egui::text::CCursor::new("Применяются ".chars().count()))
        .union(galley.pos_from_cursor(egui::text::CCursor::new(
            "Применяются Пользовательское соглашение".chars().count(),
        )))
        .translate(pos.to_vec2());
    ui.painter().galley(pos, galley, color("windowSubTextFg"));
    if ui
        .interact(hit, ui.scope_id().with("receipt-terms"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        ui.ctx()
            .open_url(egui::OpenUrl::new_tab("https://telegram.org/tos/stars"));
    }
}

#[test]
fn receipt_link_jumps_to_original_chat_on_primary_click_only() {
    use egui::{Event, Modifiers, PointerButton};
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let peer = -1_000_000_000_123;
    app.chats.push(crate::ui::chats::tests::private_chat(peer));
    app.show_settings = true;
    let tx = Transaction {
        id: "offline-operation".into(),
        partner: "Example".into(),
        cover: None,
        post: Some((10, "t.me/c/123/10".into(), false)),
        peer: Some(peer),
        title: "Example".into(),
        description: "".into(),
        detail: "".into(),
        date: 123,
        amount: "−1".into(),
        outgoing: true,
        url: None,
        gift: None,
    };
    let frame = |app: &mut RAyugramApp, index: usize, events| {
        let mut point = None;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(802., 656.))),
                events,
                ..Default::default()
            },
            |root| {
                super::details_modal(root, "receipt-nav-test", |ui| {
                    table(ui, app, &tx, None);
                    point = ui
                        .ctx()
                        .read_response(ui.scope_id().with(("receipt-value", index)))
                        .map(|r| r.rect.center());
                });
            },
        );
        out.textures_delta.clear();
        let copied = out
            .platform_output
            .commands
            .into_iter()
            .find_map(|command| match command {
                egui::OutputCommand::CopyText(text) => Some(text),
                _ => None,
            });
        (point, copied)
    };
    for _ in 0..4 {
        frame(&mut app, 1, vec![]);
    }
    // Capture egui output without touching the operating system clipboard.
    for index in [2, 1] {
        let pos = frame(&mut app, index, vec![]).0.unwrap();
        for button in [PointerButton::Secondary, PointerButton::Primary] {
            assert!(app.show_settings);
            assert!(app.selected_chat.is_none());
            for pressed in [true, false] {
                let (_, text) = frame(
                    &mut app,
                    index,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            pressed,
                            button,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
                let copy = index == 2 && button == PointerButton::Primary && !pressed;
                assert_eq!(text.as_deref(), copy.then_some("offline-operation"));
                if index == 2 {
                    assert_eq!(app.store_settings.receipt_copied_at.is_some(), copy);
                }
            }
        }
    }
    assert!(!app.show_settings);
    assert_eq!(app.selected_chat, Some(peer));
}

#[test]
fn thumbnails_are_bounded_and_reject_stale_replies() {
    use crate::telegram::store_settings::Reply;
    let mut state = crate::ui::settings_store::State::default();
    let reply = || Reply::ReceiptArtwork(image::RgbaImage::new(2, 2).into());
    for n in 1..=34 {
        let key = egui::Id::unique(("receipt-test", n));
        let query = Query::ReceiptArtwork(key);
        state.pending.insert(query, n);
        state.receive(query, n - 1, Ok(reply()));
        assert!(state.pending.contains_key(&query));
        assert!(!state.receipt_covers.iter().any(|cover| cover.key == key));
        state.receive(query, n, Ok(reply()));
        assert_eq!(state.receipt_covers.front().unwrap().key, key);
    }
    assert_eq!(state.receipt_covers.len(), 32);
    assert_eq!(
        state.receipt_covers.back().unwrap().key,
        egui::Id::unique(("receipt-test", 3_u64))
    );
}
