//! EditDirectMessagesPriceBox and SetupChargeSlider (also used by EditPeerPermissionsBox).
use super::{Action, Art, Settings, direct_link, permissions, privacy, visibility};
use crate::{
    app::RAyugramApp,
    telegram::{
        channel_settings::Charge,
        settings_security::labels::{counted, tr},
    },
    ui::{
        appearance::{divider_bar, divider_text},
        assets,
        channel_tools::resource,
        chats::{decimal_count, ellipsize, menu_row_with_padding},
        controls, forwarding,
        history_menu::history_popup_frame,
        peer_qr, settings_connection,
        settings_privacy::messages::prices,
        theme::color,
    },
};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2, vec2};

#[derive(Default)]
pub(super) struct Draft {
    on: bool,
    price: i64,
    values: Vec<i64>,
}

impl Draft {
    pub(super) fn new(saved: i64, charge: Charge, channel: bool) -> Self {
        let max = i64::from(charge.max.max(1));
        let min = i64::from(!channel);
        let on = saved >= min;
        let price = if on {
            saved
        } else if channel {
            i64::from(charge.default_channel)
        } else {
            10
        }
        .clamp(min, max);
        let mut values = prices(max, price);
        if channel {
            values.insert(0, 0);
        }
        Self { on, price, values }
    }
    fn value(&self, channel: bool) -> i64 {
        if self.on {
            self.price
        } else if channel {
            -1
        } else {
            0
        }
    }
}

fn stars(n: i64) -> String {
    if n == 0 {
        return tr("lng_manage_monoforum_free", "Бесплатно").into();
    }
    let text = counted(
        "lng_action_gift_for_stars",
        n as usize,
        ["{count} звезда", "{count} звезды", "{count} звёзд"],
    );
    text.replacen(&n.to_string(), &decimal_count(n), 1)
}

fn details(n: i64, charge: Charge, channel: bool) -> String {
    let percent = format!("{}%", f64::from(charge.commission_permille) / 10.);
    let cents = (n * i64::from(charge.withdraw_x1000) + 500) / 1000;
    let amount = format!("~\u{24}{}.{:02}", cents / 100, cents % 100);
    let text = if channel {
        tr(
            "lng_manage_monoforum_price_about",
            "Канал получит {percent} от выбранной суммы ({amount}) за каждое входящее сообщение.",
        )
    } else {
        tr(
            "lng_rights_charge_price_about",
            "Группа получит {percent} от выбранной суммы ({amount}) за каждое входящее сообщение.",
        )
    };
    text.replace("{percent}", &percent)
        .replace("{amount}", &amount)
}

fn slider(ui: &mut egui::Ui, charge: Charge, state: &mut Draft, channel: bool) {
    ui.add_space(6.);
    permissions::header(
        ui,
        if channel {
            tr("lng_manage_monoforum_price", "Стоимость сообщения")
        } else {
            tr("lng_rights_charge_price", "Стоимость сообщения")
        },
    );
    ui.add_space(2.);
    let r = visibility::space(ui, 18.).shrink2(vec2(24., 0.));
    ui.add_space(4.);
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(24, 0))
        .show(ui, |ui| {
            let mut at = state.values.binary_search(&state.price).unwrap_or(0) as u16;
            let end = state.values.len().saturating_sub(1) as u16;
            if controls::settings_slider(
                ui,
                ui.scope_id().with("charge-price"),
                &mut at,
                0..=end,
                end > 0,
            )
            .changed()
            {
                state.price = state.values[usize::from(at)];
            }
        });
    let font = FontId::proportional(13.);
    ui.painter().text(
        r.left_center(),
        Align2::LEFT_CENTER,
        if channel { "0" } else { "1" },
        font.clone(),
        color("windowSubTextFg"),
    );
    ui.painter().text(
        r.right_center(),
        Align2::RIGHT_CENTER,
        decimal_count(charge.max),
        font.clone(),
        color("windowSubTextFg"),
    );
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        stars(state.price),
        font,
        color("windowActiveTextFg"),
    );
    ui.add_space(12.);
    if state.price == 0 {
        divider_bar(ui);
    } else {
        divider_text(ui, &details(state.price, charge, channel));
    }
}

pub(super) fn group(ui: &mut egui::Ui, charge: Charge, state: &mut Draft, price: &mut i64) {
    ui.add_space(6.);
    privacy::toggle(
        ui,
        tr("lng_rights_charge_stars", "Сообщения за звёзды"),
        &mut state.on,
    );
    ui.add_space(6.);
    divider_text(
        ui,
        tr(
            "lng_rights_charge_stars_about",
            "Включите, чтобы обычные участники группы могли отправлять сообщения только за звёзды.",
        ),
    );
    if state.on {
        slider(ui, charge, state, false);
    }
    *price = state.value(false);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum Link {
    Copy,
    Share,
    Qr,
}

pub(super) fn link_field<T>(
    ui: &mut egui::Ui,
    link: &str,
    copy: T,
    menu: impl FnOnce(&mut egui::Ui) -> Option<T>,
) -> Option<T> {
    let mut action = None;
    let row = visibility::space(ui, 42.).shrink2(vec2(22., 0.));
    let dots = Rect::from_min_max(row.right_top() - vec2(36., 0.), row.max);
    let body = Rect::from_min_max(row.min, dots.left_bottom());
    let hit = ui
        .interact(body, ui.scope_id().with("copy-join-link"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.painter().rect_filled(
        row,
        4.,
        color(if hit.is_pointer_button_down_on() {
            "windowBgOver"
        } else {
            "boxDividerBg"
        }),
    );
    let text = ellipsize(
        ui,
        link.trim_start_matches("https://"),
        FontId::proportional(13.),
        (body.width() - 18.).max(1.),
    );
    ui.painter().text(
        row.left_center() + vec2(14., 0.),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(13.),
        color("windowFg"),
    );
    if hit.clicked() {
        action = Some(copy);
    }
    let more = settings_connection::view::dots(ui, dots, false);
    let open = more.clicked() || hit.secondary_clicked();
    egui::Popup::menu(&more)
        .open_memory(open.then_some(egui::SetOpenCommand::Bool(true)))
        .at_pointer_fixed()
        .align(egui::RectAlign::RIGHT_START)
        .gap(5.)
        .frame(history_popup_frame())
        .show(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            if let Some(selected) = menu(ui) {
                action = Some(selected);
                ui.close();
            }
        });
    action
}

pub(in crate::ui) fn buttons(ui: &mut egui::Ui) -> Option<Link> {
    let mut selected = None;
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(22, 0))
        .show(ui, |ui| {
            ui.spacing_mut().interact_size.y = 36.;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.;
                let width = ((ui.available_width() - 10.) / 2.).max(1.);
                if super::super::invite::link_button(
                    ui,
                    width,
                    tr("lng_group_invite_copy", "Копировать"),
                    resource!("info/edit/links_copy"),
                    "settings-invite-copy",
                ) {
                    selected = Some(Link::Copy);
                }
                if super::super::invite::link_button(
                    ui,
                    width,
                    tr("lng_group_invite_share", "Поделиться"),
                    resource!("info/edit/links_share"),
                    "settings-invite-share",
                ) {
                    selected = Some(Link::Share);
                }
            });
        });
    selected
}

pub(super) fn handle(
    ui: &egui::Ui,
    app: &mut RAyugramApp,
    chat: i64,
    link: String,
    action: Link,
) -> Option<Action> {
    match action {
        Link::Copy => {
            ui.ctx().copy_text(link);
            return Some(Action::Notice(
                tr(
                    "lng_group_invite_copied",
                    "Ссылка скопирована в буфер обмена.",
                )
                .into(),
            ));
        }
        Link::Share => forwarding::share_link(app, link),
        Link::Qr => {
            let owner = app
                .chats
                .iter()
                .chain(&app.archived_chats)
                .find(|c| c.id == chat)
                .cloned()
                .or_else(|| crate::ui::peer_info::linked_chat(app, chat));
            if let Some(owner) = owner {
                peer_qr::peer_link(app, &owner, &link);
            }
        }
    }
    None
}

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    panel: &mut Settings,
    height: f32,
) -> Option<Action> {
    let (original, draft) = panel.changes.as_mut()?;
    let state = &mut panel.group.direct;
    let mut action = None;
    ui.spacing_mut().item_spacing.y = 0.;
    visibility::title(ui, tr("lng_manage_monoforum", "Сообщения каналу"));
    egui::ScrollArea::vertical().id_salt("direct-messages").max_height((height-122.).max(80.))
        .auto_shrink([false,true]).show(ui,|ui|{
            visibility::cover(ui,&mut panel.group.topic_art[0],Art::DirectMessages,
                tr("lng_manage_monoforum_about","Включите, чтобы пользователи смогли отправлять сообщения каналу. Вы можете брать плату за каждое входящее сообщение."));
            ui.add_space(6.);
            privacy::toggle(ui,tr("lng_manage_monoforum_allow","Принимать сообщения"),&mut state.on);
            ui.add_space(6.);
            divider_bar(ui);
            ui.add_space(6.);
            if !state.on{return;}
            slider(ui,draft.charge,state,true);
            if let Some(link)=direct_link(original).filter(|_|!app.ayu.streamer_mode){
                ui.add_space(6.);
                permissions::header(ui,tr("lng_manage_monoforum_link_subtitle","Ссылка на сообщения каналу"));
                ui.add_space(7.);
                let choice=link_field(ui,&link,Link::Copy,|ui|{
                    ui.set_width(179.);
                    let icon=assets::load_adaptive_mask(ui.ctx(),"menu/qr_code",resource!("menu/qr_code"));
                    let hit=menu_row_with_padding(ui,Some(&icon),tr("lng_group_invite_context_qr","Получить QR-код"),color("windowFg"),10.);
                    (hit.clicked()||hit.secondary_clicked()).then_some(Link::Qr)
                });
                ui.add_space(20.);
                if let Some(cmd)=buttons(ui).or(choice){
                    action=handle(ui,app,panel.chat,link,cmd);
                }
                ui.add_space(12.);
                divider_bar(ui);
            }
        });
    let (ok, back) = visibility::footer(ui, "Сохранить", "Отмена", true);
    if ok {
        draft.direct_price = Some(state.value(true));
    }
    if ok || back {
        return Some(Action::GroupBack);
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn channel_and_group_price_vectors_keep_legacy_amounts_and_distinguish_disabled_free_and_paid()
    {
        let charge = Charge {
            max: 35000,
            default_channel: 25,
            ..Default::default()
        };
        let mut state = Draft::new(-1, charge, true);
        assert_eq!(state.value(true), -1);
        state.on = true;
        assert_eq!(state.value(true), 25);
        assert_eq!(state.values.len(), 531);
        assert_eq!(
            (
                state.values[0],
                state.values[100],
                state.values[190],
                state.values[264],
                state.values[530]
            ),
            (0, 100, 1000, 8400, 35000)
        );
        assert!(details(8400, charge, true).contains("85%"));
        assert!(details(8400, charge, true).contains("~\u{24}109.20"));
        assert_eq!(Draft::new(0, charge, true).value(true), 0);
        let mut group = Draft::new(1043, charge, false);
        assert_eq!(group.values[0], 1);
        assert!(group.values.contains(&1043));
        group.on = false;
        assert_eq!(group.value(false), 0);
        group.on = true;
        assert_eq!(group.value(false), 1043);
    }
}
