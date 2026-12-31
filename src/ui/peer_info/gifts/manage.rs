//! Owner actions originating from the saved gifts list.
//! The sheet always refers to the gift and terms that opened it.
use super::*;
use crate::telegram::clock::server_time;
use crate::ui::{controls, peer_list_badges::Badges};
use market::{Change, Fetch, Options, Owned, Price, Rates};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui::peer_info) enum CommandKind {
    Transfer,
    Sell,
    Unlist,
    Wear,
    TakeOff,
}
pub(super) struct Session {
    owned: Owned,
    stage: Stage,
}
enum Stage {
    Loading(Fetch),
    Recipients(Picker),
    Price(PriceForm),
    Wear,
    Unlist,
}
struct Picker {
    people: Vec<Chat>,
    query: String,
    focus: bool,
    current: usize,
    selected: Option<usize>,
}
struct PriceForm {
    rates: Rates,
    text: String,
    ton: bool,
    focus: bool,
    confirmed: Option<(Price, Price)>,
    invalid: bool,
}
impl Session {
    pub(super) fn waiting(&self) -> bool {
        matches!(self.stage, Stage::Loading(_))
    }
    pub(super) fn receive(&mut self, data: Options) {
        self.stage = match (&self.stage, data) {
            (Stage::Loading(Fetch::Recipients), Options::Recipients(people)) => {
                let people = people
                    .iter()
                    .map(|p| crate::telegram::discovery_chat(p, title(p)))
                    .collect();
                Stage::Recipients(Picker {
                    people,
                    query: String::new(),
                    focus: true,
                    current: 0,
                    selected: None,
                })
            }
            (Stage::Loading(Fetch::Prices), Options::Prices(rates, suggested)) => {
                let price = self.owned.listed.unwrap_or_else(|| {
                    Price::Stars(
                        suggested
                            .filter(|p| *p >= rates.stars[0] && *p <= rates.stars[1])
                            .unwrap_or(rates.stars[0]),
                    )
                });
                Stage::Price(PriceForm {
                    rates,
                    text: price.number(),
                    ton: matches!(price, Price::Nano(_)),
                    focus: true,
                    confirmed: None,
                    invalid: false,
                })
            }
            _ => return,
        };
    }
}

fn message(app: &mut RAyugramApp, text: &str) {
    app.peer_info.contact_notice = Some((Instant::now(), text.into()));
}
fn source(app: &RAyugramApp, id: Id) -> Option<&Gift> {
    let state = &app.peer_info;
    match state.view {
        View::Gifts => state.gifts.rows.iter().find(|g| g.id == Some(id)),
        View::Details if !state.standalone_gift => state
            .gift
            .as_ref()?
            .saved_status(app.account.id)
            .filter(|g| g.id == Some(id)),
        _ => None,
    }
}

pub(in crate::ui::peer_info) fn start(
    app: &mut RAyugramApp,
    chat: &Chat,
    id: Id,
    kind: CommandKind,
) {
    let list = &app.peer_info.gifts;
    if list.pending.is_some() || list.managing.is_some() || !app.peer_info.mine || !manager(app) {
        return;
    }
    if chat.id != app.account.id
        || app.peer_info.chat != Some(chat.id)
        || (app.peer_info.view == View::Details && kind == CommandKind::Transfer)
    {
        return;
    }
    let Some(g) = source(app, id) else {
        return;
    };
    let Some(item) = g.unique() else {
        return;
    };
    let Some(owned) = Owned::get(g, app.account.id) else {
        message(app, "Это действие недоступно для данного подарка.");
        return;
    };
    let gift_id = item.gift_id;
    let available = match kind {
        CommandKind::Transfer => g.raw.can_transfer_at,
        CommandKind::Sell => g.raw.can_resell_at,
        _ => None,
    };
    if let Some(time) = available
        && i64::from(time) > server_time()
    {
        let date = crate::model::tooltip_date(time).unwrap_or_default();
        message(app, &format!("Операция станет доступна {date}"));
        return;
    }
    let stage = match kind {
        CommandKind::Transfer if owned.fee.is_some() => Stage::Loading(Fetch::Recipients),
        CommandKind::Sell => Stage::Loading(Fetch::Prices),
        CommandKind::Unlist if owned.listed.is_some() => Stage::Unlist,
        CommandKind::Wear => Stage::Wear,
        CommandKind::TakeOff => {
            crate::ui::emoji_panel::status::from_menu(app, None);
            return;
        }
        _ => return,
    };
    let fetch = if let Stage::Loading(what) = stage {
        Some(what)
    } else {
        None
    };
    app.peer_info.gifts.managing = Some(Session { owned, stage });
    if let Some(what) = fetch {
        request(app, chat.id, Request::Gifts(Query::Options(gift_id, what)));
    }
}

enum Next {
    Keep,
    Cancel,
    Wear,
    Edit(Change),
}
fn confirm(
    root: &egui::Ui,
    key: &'static str,
    heading: &str,
    text: &str,
    label: &str,
    header: impl FnOnce(&mut egui::Ui),
) -> Option<bool> {
    let body = crate::ui::window::body_rect(root);
    let id = egui::Id::unique(key);
    let modal = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .constrain_to(body)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
        )
        .backdrop_color(color("layerBg"))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .show(root.ctx(), |ui| {
            ui.set_width(320f32.min(body.width() - 16.));
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            header(ui);
            if !heading.is_empty() {
                history_menu::dialog_heading(ui, heading);
            }
            history_menu::confirmation_text(ui, text);
            let (yes, no, _) = history_menu::footer(ui, label, false, true, false, true);
            if no {
                Some(false)
            } else if yes {
                Some(true)
            } else {
                None
            }
        });
    if modal.should_close() {
        Some(false)
    } else {
        modal.inner
    }
}
fn close(ui: &egui::Ui, origin: Pos2, w: f32) -> bool {
    let rect = Rect::from_center_size(origin + vec2(w - 24., 24.), Vec2::splat(38.));
    let hit = ui
        .interact(rect, ui.scope_id().with("gift-close"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    for dx in [-1., 1.] {
        let d = vec2(5.5 * dx, 5.5);
        ui.painter().line_segment(
            [rect.center() - d, rect.center() + d],
            Stroke::new(
                1.5,
                color(if hit.hovered() {
                    "windowFg"
                } else {
                    "windowSubTextFg"
                }),
            ),
        );
    }
    hit.clicked()
}

fn choose(ui: &mut egui::Ui, app: &RAyugramApp, p: &mut Picker, height: f32) {
    media::search_field(ui, &mut p.query, p.focus, "gift-recipient");
    p.focus = ui.is_sizing_pass();
    let query = p.query.to_lowercase();
    let rows = p
        .people
        .iter()
        .enumerate()
        .filter(|(_, chat)| {
            if query.is_empty() {
                return true;
            }
            let key = format!(
                "{} {}",
                chat.title,
                chat.username.as_deref().unwrap_or_default()
            )
            .to_lowercase();
            query.split_whitespace().all(|s| {
                key.split_whitespace()
                    .any(|word| word.starts_with(s.trim_start_matches('@')))
            })
        })
        .collect::<Vec<_>>();
    let (down, up, enter) = ui.input(|i| {
        (
            i.key_pressed(egui::Key::ArrowDown),
            i.key_pressed(egui::Key::ArrowUp),
            i.key_pressed(egui::Key::Enter),
        )
    });
    p.current = p
        .current
        .saturating_add(usize::from(down))
        .saturating_sub(usize::from(up))
        .min(rows.len().saturating_sub(1));
    if enter && !egui::Popup::is_any_open(ui.ctx()) {
        p.selected = rows.get(p.current).map(|(i, _)| *i);
    }
    let mut scroll = egui::ScrollArea::vertical()
        .max_height((height - 148.).max(36.))
        .auto_shrink([false, false]);
    if down || up {
        scroll = scroll
            .vertical_scroll_offset((p.current as f32 * 56. + 112. - (height - 148.) / 2.).max(0.));
    }
    scroll.show(ui, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::hover());
        ui.painter().rect_filled(r, 0., color("windowBgOver"));
        ui.painter().text(
            r.left_center() + vec2(24., 0.),
            Align2::LEFT_CENTER,
            "Контакты",
            semibold(13.),
            color("windowActiveTextFg"),
        );
        if rows.is_empty() {
            ui.add_space(16.);
            ui.vertical_centered(|ui| {
                ui.label(if p.query.is_empty() {
                    "Нет контактов"
                } else {
                    "Ничего не найдено"
                });
            });
        }
        for (idx, (n, c)) in rows.iter().enumerate() {
            let (rect, h) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::click());
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let hit = h.on_hover_cursor(egui::CursorIcon::PointingHand);
            if hit.hovered() || ((down || up) && p.current == idx) {
                ui.painter().rect_filled(rect, 0., color("windowBgOver"));
            }
            chats::paint_search_avatar(ui, app, c, rect.left_center() + vec2(37., 0.), 42.);
            let title = app.display_text(app.chat_display_title(c));
            Badges::for_peer(app, c.id, Some(c), None).paint(
                ui,
                app,
                title,
                Rect::from_min_max(rect.min + vec2(74., 8.), rect.max - vec2(12., 28.)),
                color("windowFg"),
                hit.hovered(),
            );
            let (status, online) = c
                .presence
                .as_ref()
                .and_then(|v| profile::presence_text(v, chrono::Local::now()))
                .unwrap_or_else(|| ("был(а) давно".into(), false));
            ui.painter().text(
                rect.min + vec2(74., 37.),
                Align2::LEFT_CENTER,
                status,
                FontId::proportional(13.),
                color(if online {
                    "windowActiveTextFg"
                } else {
                    "windowSubTextFg"
                }),
            );
            if hit.clicked() {
                p.selected = Some(*n);
            }
        }
    });
}

fn picker(
    root: &egui::Ui,
    app: &RAyugramApp,
    p: &mut Picker,
    owned: &Owned,
    g: &Gift,
    name: &str,
) -> Next {
    if let Some(idx) = p.selected
        && let Some(chat) = p.people.get(idx)
    {
        let fee = owned.fee.unwrap_or_default();
        let price = if fee > 0 {
            format!(
                " за {}",
                count_text(
                    fee.min(i32::MAX as i64) as i32,
                    ["звезду", "звезды", "звёзд"]
                )
            )
        } else {
            String::new()
        };
        let text = format!(
            "Передать право собственности на {name} получателю {}{price}?",
            app.display_text(app.chat_display_title(chat))
        );
        let button = if fee > 0 {
            format!("Передать за ⭐ {fee}")
        } else {
            "Передать".to_owned()
        };
        match confirm(root, "gift-transfer-to", "", &text, &button, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 104.), Sense::hover());
            model(
                ui,
                app,
                &g.model,
                Rect::from_center_size(r.center() - vec2(62., 0.), Vec2::splat(78.)),
                true,
            );
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                "→",
                FontId::proportional(24.),
                color("windowActiveTextFg"),
            );
            chats::paint_search_avatar(ui, app, chat, r.center() + vec2(62., 0.), 70.);
        }) {
            Some(true) => return Next::Edit(Change::Transfer(owned.clone(), chat.id)),
            Some(false) => {
                p.selected = None;
                p.focus = true;
            }
            _ => {}
        }
        return Next::Keep;
    }
    let mut cancel = false;
    let modal = decorations::dialog_frame(root, "gift-transfer", 1001., |ui, _, h| {
        history_menu::dialog_heading(ui, &format!("Передать {name}"));
        ui.add_space(11.);
        choose(ui, app, p, h);
        cancel = history_menu::footer(ui, "Отмена", false, false, false, true).0;
    });
    if cancel || modal.should_close() {
        Next::Cancel
    } else {
        Next::Keep
    }
}
fn amount(p: Price) -> String {
    match p {
        Price::Stars(n) => count_text(n.min(i32::MAX as i64) as i32, ["звезда", "звезды", "звёзд"]),
        Price::Nano(_) => format!("{} GRAM", p.number()),
    }
}
fn pricing(root: &egui::Ui, form: &mut PriceForm, owned: &Owned, name: &str) -> Next {
    let button = if owned.listed.is_some() {
        "Изменить цену"
    } else {
        "Выставить на продажу"
    };
    if let Some((price, net)) = form.confirmed {
        let text = format!(
            "{name} будет выставлен на продажу за {}. Вы получите {}.",
            amount(price),
            amount(net)
        );
        match confirm(
            root,
            "gift-review-price",
            "Продажа подарка",
            &text,
            button,
            |_| {},
        ) {
            Some(true) => return Next::Edit(Change::List(owned.clone(), price, net)),
            Some(false) => {
                form.confirmed = None;
                form.focus = true;
            }
            _ => {}
        }
        return Next::Keep;
    }
    let mut action = Next::Keep;
    let modal = decorations::dialog_frame(root, "gift-sale", 306., |ui, w, h| {
        let at = ui.next_widget_position();
        let title = if form.ton {
            "Цена в GRAM"
        } else {
            "Цена в звёздах"
        };
        history_menu::dialog_heading(ui, title);
        if close(ui, at, w) {
            action = Next::Cancel;
        }
        let inner=egui::ScrollArea::vertical().auto_shrink([false,false]).max_height((h-101.).max(36.)).show(ui,|ui|{
            let (r,_)=ui.allocate_exact_size(vec2(w,205.),Sense::hover());
            let start=r.min+vec2(24.,0.);
            let end=r.max.x-24.;
            let muted=color("windowSubTextFg");
            let blue=color("windowActiveTextFg");
            let font=FontId::proportional(13.);
            let pos=start+vec2(0.,56.);
            let mut field=ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos+vec2(24.,-10.),vec2((w-177.).max(48.),22.))));
            field.visuals_mut().selection.bg_fill = color("msgInBgSelected");
            field.visuals_mut().selection.stroke.color = color("historyTextInFgSelected");
            let hit=field.add(egui::TextEdit::singleline(&mut form.text).char_limit(20).frame(egui::Frame::NONE).font(FontId::proportional(13.)).margin(egui::Margin::ZERO).hint_text(if form.ton {"0,0"} else {"0"}));
            if form.focus {
                hit.request_focus();
                crate::ui::passcode_lock::select_all(&field,hit.id,&form.text);
                form.focus=ui.is_sizing_pass()||ui.input(|i|i.pointer.any_click());
            }
            crate::ui::appearance::input_menu::show(&hit,&mut form.text,20);
            if hit.changed(){form.invalid=false;}
            let price=Price::parse(&form.text,form.ton);
            let net=price.and_then(|p|form.rates.net(p));
            let error=color("attentionButtonFg");
            let fg=if form.invalid {error}else if hit.has_focus(){blue}else{muted};
            let painter=ui.painter();
            painter.text(start+vec2(0.,27.),Align2::LEFT_CENTER,if form.ton{"Укажите цену в GRAM"}else{"Укажите цену в звёздах"},semibold(14.),blue);
            use crate::telegram::peer_info::earn::Unit;
            let unit = if form.ton {Unit::Ton} else {Unit::Stars};
            crate::ui::peer_info::earn::currency_icon(ui,unit,pos+vec2(8.,0.),if form.ton {13.} else {16.},blue);
            if let Some(price)=price.filter(|p|form.rates.valid(*p)){
                painter.text(pos2(end,pos.y),Align2::RIGHT_CENTER,format!("≈${:.2}",form.rates.usd(price)).replace('.',","),font.clone(),muted);
            }
            painter.hline(start.x..=end,pos.y+15.,(if hit.has_focus(){2.}else{1.},fg));
            let msg=if let Some(net)=net {format!("Вы получите {}.",amount(net))}
                else if form.ton{format!("От {} до {} GRAM",Price::Nano(form.rates.nano[0]).number(),Price::Nano(form.rates.nano[1]).number())}
                else{format!("От {} до {} звёзд",form.rates.stars[0],form.rates.stars[1])};
            painter.text(start+vec2(0.,95.),Align2::LEFT_CENTER,msg,font.clone(),if form.invalid{error}else{muted});
            painter.hline(start.x..=end,start.y+119.,(1.,color("menuSeparatorFg")));
            let check=Rect::from_min_size(start+vec2(0.,132.),Vec2::splat(22.));
            let toggle=ui.interact(Rect::from_min_size(check.min-vec2(0.,8.),vec2(w-48.,38.)),ui.scope_id().with("ton-only"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            controls::check(ui,check,form.ton,toggle.hovered());
            painter.text(check.right_center()+vec2(10.,0.),Align2::LEFT_CENTER,"Принимать только GRAM",font.clone(),color("windowFg"));
            let about=history_menu::text_layout(ui,"При оплате в GRAM, а не в звёздах, покупатель не сможет запросить возврат средств.",font.clone(),muted,w-48.,18.);
            painter.galley(start+vec2(0.,160.),about,muted);
            if toggle.clicked(){
                form.ton = !form.ton;
                form.text=price.and_then(|p|form.rates.converted(p)).map(Price::number).unwrap_or_default();
                form.focus=true;
                form.invalid=false;
                return false;
            }
            hit.lost_focus() && ui.input(|i|i.key_pressed(egui::Key::Enter)) && !egui::Popup::is_any_open(ui.ctx())
        });
        if decorations::done_button(ui, w, 22., button) || inner.inner {
            let price = Price::parse(&form.text, form.ton);
            form.confirmed = price.and_then(|p| form.rates.net(p).map(|n| (p, n)));
            form.invalid = form.confirmed.is_none();
        }
    });
    if modal.should_close() {
        Next::Cancel
    } else {
        action
    }
}

fn wear(root: &egui::Ui, app: &RAyugramApp, g: &Gift, name: &str) -> Next {
    let mut next = Next::Keep;
    let modal = decorations::dialog_frame(root, "wear-gift", 538., |ui, width, h| {
        let start = ui.next_widget_position();
        egui::ScrollArea::vertical().max_height(h-64.).auto_shrink([false,false]).show(ui,|ui|{
            let (banner,_)=ui.allocate_exact_size(vec2(width,156.),Sense::hover());
            if let Some(colors)=&g.colors {
                let mask=g.pattern.as_ref().and_then(|i|app.emoji_panel.media.background_frame(i.doc.id()));
                gallery::gift_backdrop(ui,banner,colors,mask);
            }
            model(ui,app,&g.model,Rect::from_center_size(banner.center(),Vec2::splat(116.)),true);
            ui.add_space(12.);
            dialogs::center(ui,&format!("Надеть {name}"),semibold(16.),color("windowFg"),23.);
            dialogs::center(ui,"и получить эти преимущества",FontId::proportional(13.),color("windowSubTextFg"),18.);
            ui.add_space(14.);
            for (icon,title,about) in [
                (resource!("menu/unique"),"Сияющий значок","Рядом с Вашим именем появится сверкающий значок этого подарка."),
                (resource!("settings/premium/features/feature_profile_cover"),"Уникальное оформление профиля","Ваш профиль получит цвет и символ этого подарка."),
                (resource!("menu/factcheck"),"Подтверждение владения","Нажав на значок рядом с Вашим именем, можно узнать о подарке и его владельце."),
            ]{
                let text=history_menu::text_layout(ui,about,FontId::proportional(13.),color("windowSubTextFg"),(width-90.).max(40.),18.);
                let (r,_)=ui.allocate_exact_size(vec2(width,text.size().y+34.),Sense::hover());
                let image=assets::load_adaptive_mask(ui.ctx(),title,icon);
                paint_icon(ui.painter(),&image,Rect::from_center_size(r.min+vec2(34.,20.),Vec2::splat(20.)),color("windowActiveTextFg"));
                ui.painter().text(r.min+vec2(62.,0.),Align2::LEFT_TOP,title,semibold(14.),color("windowFg"));
                ui.painter().galley(r.min+vec2(62.,20.),text,color("windowSubTextFg"));
            }
        });
        if close(ui, start, width) {
            next = Next::Cancel;
        }
        if decorations::done_button(
            ui,
            width,
            22.,
            if app.account.premium {
                "Надеть подарок"
            } else {
                "🔒 Надеть подарок"
            },
        ) {
            next = Next::Wear;
        }
    });
    if modal.should_close() {
        Next::Cancel
    } else {
        next
    }
}

pub(super) fn overlay(root: &egui::Ui, app: &mut RAyugramApp, chat: &Chat) {
    let Some(mut session) = app.peer_info.gifts.managing.take() else {
        return;
    };
    let o = &session.owned;
    if !app.peer_info.mine || chat.id != app.account.id || o.user != app.account.id || !manager(app)
    {
        return;
    }
    let Some(g) = source(app, o.id).filter(|g| Owned::get(g, o.user).as_ref() == Some(o)) else {
        return;
    };
    let Some(item) = g.unique() else {
        return;
    };
    let name = format!(
        "{} #{}",
        item.title,
        decorations::number(i64::from(item.num))
    );
    let result = match &mut session.stage {
        Stage::Loading(_) => {
            let modal = decorations::dialog_frame(root, "gift-preparation", 132., |ui, _, _| {
                ui.add_space(28.);
                spinner(ui);
                ui.add_space(28.);
            });
            if modal.should_close() {
                Next::Cancel
            } else {
                Next::Keep
            }
        }
        Stage::Recipients(p) => picker(root, app, p, o, g, &name),
        Stage::Price(form) => pricing(root, form, o, &name),
        Stage::Wear => wear(root, app, g, &name),
        Stage::Unlist => match confirm(
            root,
            "gift-unlist",
            &format!("Снять с продажи {name}?"),
            "Другие пользователи больше не смогут купить этот подарок.",
            "Снять с продажи",
            |_| {},
        ) {
            Some(true) => Next::Edit(Change::Unlist(o.clone())),
            Some(false) => Next::Cancel,
            None => Next::Keep,
        },
    };
    match result {
        Next::Cancel => {
            if session.waiting() {
                app.peer_info.gifts.pending = None;
            }
        }
        Next::Keep => app.peer_info.gifts.managing = Some(session),
        Next::Edit(change) => {
            app.peer_info.gift = None;
            request(
                app,
                chat.id,
                Request::Gifts(Query::Edit(Edit::Manage(Box::new(change)))),
            );
        }
        Next::Wear => {
            let choice = crate::telegram::emoji_status::Choice {
                document: g.model.doc.id(),
                collectible: Some(item.id),
            };
            app.peer_info.gift = None;
            if app.account.premium {
                crate::ui::emoji_panel::status::from_menu(app, Some(choice));
            } else {
                apply(app, chat, Action::Premium);
            }
        }
    }
}
