//! Gift codes are resolved by Telegram. The member-only preview has no slug.
use super::*;
use crate::ui::{chats::giveaway as prizes, settings_store};

pub(super) enum Dialog {
    Code {
        gift: Box<giveaway::Gift>,
        error: Option<String>,
        recipient_only: bool,
    },
    Credits(Box<Row>),
    Applied,
    Error(String),
}

impl Screen {
    pub(super) fn open_row(&mut self, app: &mut App, chat: &Chat, row: &Row) {
        let b = &row.boost;
        if self.pending.is_some() {
            return;
        }
        if let Some(slug) = b.used_gift_slug.as_ref().filter(|s| !s.is_empty()) {
            if !app.ayu.streamer_mode {
                self.send(app, Tool::Giveaway(giveaway::Request::Check(slug.clone())));
            }
        } else if let Some(user) = b.user_id {
            if b.gift || b.giveaway {
                if app.ayu.streamer_mode {
                    return;
                }
                let gift = giveaway::Gift {
                    slug: String::new(),
                    used: None,
                    from: Some((chat.id, chat.title.clone())),
                    to: Some((user, list::name(row))),
                    source: None,
                    giveaway: b.giveaway,
                    days: row.months() * 30,
                    date: b.date,
                };
                self.gift = Some(Dialog::Code {
                    gift: Box::new(gift),
                    error: None,
                    recipient_only: true,
                });
            } else if let Some(peer) = row.user.as_deref() {
                let parent = std::mem::take(&mut app.peer_info);
                super::super::open_link(
                    app,
                    crate::telegram::discovery_chat(peer, list::name(row)),
                );
                app.peer_info.parent_profile = Some(Box::new(parent));
            } else {
                app.open_peer_link(
                    crate::telegram::directory::PeerTarget::Id(user),
                    crate::telegram::directory::Destination::Profile,
                );
            }
        } else if b.stars.unwrap_or_default() > 0 {
            self.gift = Some(Dialog::Credits(Box::new(row.clone())));
        } else if !b.unclaimed {
            app.peer_info.contact_notice = Some((
                Instant::now(),
                tr(
                    "lng_boosts_list_pending_about",
                    "Получатель будет выбран по окончании розыгрыша.",
                )
                .into(),
            ));
        }
    }
    pub(super) fn receive_gift(
        &mut self,
        request: &giveaway::Request,
        result: Result<Page, String>,
    ) {
        match request {
            giveaway::Request::Check(slug) => {
                self.gift = Some(match result {
                    Ok(Page::Giveaway(giveaway::Reply::Gift(gift)))
                        if gift.slug == *slug && !slug.is_empty() =>
                    {
                        Dialog::Code {
                            gift: Box::new(gift),
                            error: None,
                            recipient_only: false,
                        }
                    }
                    Err(err) => Dialog::Error(err.replace(slug, "…")),
                    _ => Dialog::Error(
                        tr("lng_gift_link_expired", "Срок действия ссылки истёк.").into(),
                    ),
                });
            }
            giveaway::Request::Apply(slug) => {
                if matches!(result, Ok(Page::Giveaway(giveaway::Reply::Applied))) {
                    if let Some(Dialog::Code {
                        gift,
                        error,
                        recipient_only: false,
                    }) = &mut self.gift
                        && gift.slug == *slug
                    {
                        gift.used = Some(crate::telegram::clock::server_time() as i32);
                        *error = None;
                    } else {
                        self.gift = Some(Dialog::Applied);
                    }
                } else if let Some(Dialog::Code {
                    gift,
                    error,
                    recipient_only: false,
                }) = &mut self.gift
                    && gift.slug == *slug
                {
                    *error = Some(
                        result
                            .err()
                            .unwrap_or_else(|| {
                                tr("lng_gift_link_expired", "Срок действия ссылки истёк.").into()
                            })
                            .replace(slug, "…"),
                    );
                }
            }
            _ => (),
        }
    }
    pub(super) fn gift_dialog(&mut self, root: &egui::Ui, app: &mut App, chat: &Chat) {
        let Some(dialog) = self.gift.take() else {
            return;
        };
        let keep = match &dialog {
            Dialog::Error(error) => {
                app.peer_info.contact_notice = Some((Instant::now(), error.clone()));
                false
            }
            Dialog::Applied => {
                app.request_profile();
                false
            }
            Dialog::Credits(row) => credits(root, app, chat, row),
            Dialog::Code {
                gift,
                error,
                recipient_only,
            } if !app.ayu.streamer_mode => {
                let (keep, activate) = prizes::gift_box(
                    root,
                    app,
                    prizes::GiftDisplay {
                        id: egui::Id::unique(("boost-code", chat.id, app.account.id)),
                        gift,
                        error: error.as_deref(),
                        recipient_only: *recipient_only,
                        pending: self.pending.is_some(),
                    },
                );
                if activate && !*recipient_only && gift.used.is_none() && !gift.slug.is_empty() {
                    let request = giveaway::Request::Apply(gift.slug.clone());
                    self.gift = Some(dialog);
                    self.send(app, Tool::Giveaway(request));
                    return;
                }
                keep
            }
            _ => false,
        };
        if keep {
            self.gift = Some(dialog);
        }
    }
}

fn credits(root: &egui::Ui, app: &mut App, chat: &Chat, row: &Row) -> bool {
    let screen = crate::ui::window::body_rect(root);
    let w = 364_f32.min((screen.width() - 20.).max(200.));
    let id = egui::Id::unique(("boost-credits", chat.id, &row.boost.id));
    let mut close = false;
    let mut jump = None;
    let b = &row.boost;
    let title = giveaway::stars("lng_gift_stars_title", b.stars.unwrap_or_default());
    let modal = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .constrain_to(screen)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
        )
        .frame(egui::Frame::new().fill(color("windowBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(root.ctx(), |ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let out = scroll::vertical(ui, id.with("body"), false)
                .max_height((screen.height() - 84.).max(95.))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let cover = item(ui, 113.);
                    let icon = Rect::from_center_size(cover.center(), Vec2::splat(80.));
                    settings_store::artwork::invoice_stars(ui, cover, icon);
                    settings_store::affiliate_star(ui, icon);
                    let r = item(ui, 28.);
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        &title,
                        semibold(16.),
                        color("boxTitleFg"),
                    );
                    ui.add_space(6.);
                    if let Some(n) = b.multiplier.filter(|n| *n > 0) {
                        let r = item(ui, 20.);
                        let caption = counted(
                            "lng_boosts_list_title",
                            n as usize,
                            ["{count} голос", "{count} голоса", "{count} голосов"],
                        );
                        let text = ui.painter().layout_no_wrap(
                            caption,
                            FontId::proportional(10.),
                            Color32::WHITE,
                        );
                        let badge = Rect::from_center_size(r.center(), text.size() + vec2(26., 6.));
                        ui.painter()
                            .rect_filled(badge, 10., color("premiumButtonBg2"));
                        list::icon(
                            ui,
                            badge.left_center() + vec2(11., 0.),
                            16.,
                            "boost-count",
                            resource!("boosts/boost_mini2"),
                            Color32::WHITE,
                        );
                        ui.painter().galley(
                            badge.left_center() + vec2(20., -text.size().y / 2.),
                            text,
                            Color32::WHITE,
                        );
                        ui.add_space(6.);
                    }
                    let data = [
                        (
                            tr("lng_credits_box_history_entry_peer_in", "От кого"),
                            chat.title.clone(),
                            true,
                        ),
                        (
                            tr("lng_gift_link_label_gift", "Подарок"),
                            title.clone(),
                            false,
                        ),
                        (
                            tr("lng_gift_link_label_reason", "Причина"),
                            tr("lng_gift_link_reason_giveaway", "Розыгрыш").into(),
                            b.giveaway_msg_id.is_some(),
                        ),
                        (
                            tr("lng_gift_link_label_date", "Дата"),
                            prizes::compact_date(b.date),
                            false,
                        ),
                        (
                            tr("lng_gift_until", "До"),
                            prizes::compact_date(b.expires),
                            false,
                        ),
                    ];
                    for (i, (k, v, link)) in data.into_iter().enumerate() {
                        if i == 2 && !link {
                            continue;
                        }
                        let r = item(ui, 36.).shrink2(vec2(24., 0.));
                        list::label(
                            ui,
                            r.left_center(),
                            k,
                            FontId::proportional(13.),
                            color("windowSubTextFg"),
                        );
                        let fg = color(if link {
                            "windowActiveTextFg"
                        } else {
                            "boxTextFg"
                        });
                        let text = crate::ui::appearance::elided_text(
                            ui,
                            &v,
                            semibold(13.),
                            fg,
                            r.width() - 80.,
                        )
                        .0;
                        ui.painter().text(
                            r.right_center(),
                            Align2::RIGHT_CENTER,
                            text,
                            semibold(13.),
                            fg,
                        );
                        if link
                            && ui
                                .interact(r, id.with(i), Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                        {
                            if i == 0 {
                                close = true;
                                app.open_peer_link(
                                    crate::telegram::directory::PeerTarget::Id(chat.id),
                                    crate::telegram::directory::Destination::Profile,
                                );
                            } else {
                                jump = b.giveaway_msg_id;
                            }
                        }
                    }
                    ui.add_space(8.);
                    ui.vertical_centered(settings_store::credits_terms);
                });
            scroll::overlay(ui, &out, scroll::Kind::Dialogs);
            let bar = item(ui, 54.);
            let r = Rect::from_min_size(bar.right_top() + vec2(-75., 7.), vec2(66., 40.));
            close |= list::row_hit(ui, r, "credits-ok").clicked();
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                tr("lng_box_ok", "ОК"),
                semibold(14.),
                color("windowActiveTextFg"),
            );
        });
    if let Some(msg) = jump {
        app.open_saved_original(chat.id, msg);
        return false;
    }
    !close && !modal.should_close()
}
