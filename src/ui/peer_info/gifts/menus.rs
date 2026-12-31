use super::*;
macro_rules! option_row {
    ($ui:expr,$path:literal,$label:expr) => {{
        let tex =
            assets::load_adaptive_mask($ui.ctx(), concat!("gift-option-", $path), resource!($path));
        let hit = chats::menu_row_with_padding($ui, Some(&tex), $label, color("windowFg"), 13.);
        let chosen = hit.clicked() || hit.secondary_clicked();
        if chosen {
            $ui.close();
        }
        chosen
    }};
}
pub(super) fn check(p: &egui::Painter, c: Pos2, ink: Color32) {
    p.add(egui::Shape::line(
        vec![c + vec2(-5., 0.), c + vec2(-2., 3.), c + vec2(6., -5.)],
        Stroke::new(1.5, ink),
    ));
}
fn divider(ui: &mut egui::Ui) {
    ui.add_space(3.);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.), Sense::hover());
    ui.painter().rect_filled(r, 0., color("windowBgOver"));
    ui.add_space(3.);
}
pub(in crate::ui::peer_info) fn header(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    r: Rect,
    actions: &mut Vec<Action>,
) {
    let list = &app.peer_info.gifts;
    let edge = r.right() - if app.peer_info.side { 8. } else { 48. };
    if let Some(pick) = &list.pick {
        if history_menu::footer_button(
            ui,
            r,
            edge,
            "Сохранить",
            false,
            list.pending.is_none() && !pick.changes.is_empty(),
            true,
        )
        .0
        {
            actions.push(Action::Present(Event::Finish(true)));
        }
        return;
    }
    let button = chats::chat_menu_button(
        ui,
        Rect::from_center_size(pos2(edge - 20., r.center().y), Vec2::splat(40.)),
        ui.scope_id().with("gift-menu"),
    );
    // infoLayerTopBarMenuPosition, forced top right origin, 5px panel shadow.
    let anchor = pos2(button.rect.left() + 43., r.top() + 37.);
    egui::Popup::menu(&button)
        .anchor(Rect::from_min_size(anchor, Vec2::ZERO))
        .align(egui::RectAlign::BOTTOM_END)
        .frame(history_menu::history_popup_frame())
        .show(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let can = manager(app);
            let mut filter = list.filter;
            ui.set_width(if can { 205. } else { 169. });
            if filter.collection == 0 {
                if if filter.value {
                    option_row!(ui, "menu/order_date", "По дате")
                } else {
                    option_row!(ui, "menu/earn", "По цене")
                } {
                    filter.value = !filter.value;
                    actions.push(Action::Present(Event::Filter(filter)));
                }
                if can && option_row!(ui, "menu/add_to_folder", "Добавить коллекцию")
                {
                    actions.push(Action::Present(Event::Collection(0)));
                }
            } else if can {
                if option_row!(ui, "menu/add", "Добавить подарки") {
                    actions.push(Action::Present(Event::Select(filter.collection)));
                }
                if option_row!(ui, "menu/delete", "Удалить коллекцию") {
                    actions.push(Action::Present(Event::Delete(filter.collection)));
                }
            }
            if can || filter.collection == 0 {
                divider(ui);
            }
            for (i, label) in [
                "Обычные",
                "Редкие",
                "Неулучшенные",
                "Уникальные",
                "Видимые",
                "Скрытые",
            ]
            .iter()
            .enumerate()
            {
                if i == 4 {
                    if !can {
                        break;
                    }
                    divider(ui);
                }
                let (r, hit) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
                if hit.hovered() || hit.has_focus() {
                    ui.painter().rect_filled(r, 0., color("windowBgOver"));
                }
                if !filter.skip[i] {
                    check(
                        ui.painter(),
                        r.left_center() + vec2(27., 0.),
                        color("windowActiveTextFg"),
                    );
                }
                ui.painter().text(
                    r.left_center() + vec2(54., 0.),
                    Align2::LEFT_CENTER,
                    *label,
                    FontId::proportional(13.),
                    color("windowFg"),
                );
                if hit.clicked() || hit.secondary_clicked() {
                    filter.toggle(i);
                    actions.push(Action::Present(Event::Filter(filter)));
                    ui.close();
                }
            }
        });
}
pub(super) fn item(hit: &egui::Response, app: &RAyugramApp, g: &Gift, actions: &mut Vec<Action>) {
    if g.unique().is_none() && !(g.id.is_some() && manager(app)) {
        return;
    }
    let Some(menu) = crate::ui::appearance::context_at_pointer(hit) else {
        return;
    };
    menu.gap(0.)
        .frame(history_menu::history_popup_frame())
        .show(|ui| item_contents(ui, app, g, false, actions));
}
pub(in crate::ui::peer_info) fn item_contents(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    g: &Gift,
    details: bool,
    actions: &mut Vec<Action>,
) {
    let list = &app.peer_info.gifts;
    let id = g.id.filter(|_| manager(app));
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    ui.set_width(if !list.collections.is_empty() && id.is_some() {
        238.
    } else if g.unique().is_some() {
        193.
    } else {
        156.
    });
    if let Some(u) = g.unique() {
        if let Some(id) = id
            && !g.raw.unsaved
            && list.filter.collection == 0
        {
            let pinned = g.raw.pinned_to_top;
            if if pinned {
                option_row!(ui, "menu/unpin", "Открепить")
            } else {
                option_row!(ui, "menu/pin", "Закрепить")
            } {
                actions.push(Action::Present(Event::Edit(Edit::Pin(id, !pinned))));
            }
        }
        let url = format!("https://t.me/nft/{}", u.slug);
        if option_row!(ui, "menu/link", "Копировать ссылку") {
            ui.ctx().copy_text(url.clone());
            actions.push(Action::Present(Event::Copied));
        }
        if option_row!(ui, "menu/share", "Поделиться") {
            actions.push(Action::Present(Event::Share(url)));
        }
    }
    if let Some(id) = id {
        if !details
            && if g.raw.unsaved {
                option_row!(ui, "menu/show_in_chat", "Показать")
            } else {
                option_row!(ui, "menu/stealth", "Скрыть")
            }
        {
            actions.push(Action::Present(Event::Edit(Edit::Show(id, g.raw.unsaved))));
        }
        if let Some(gift) = g.unique()
            && app.peer_info.mine
            && matches!(id, Id::User(_))
            && !gift.burned
        {
            let hosted = gift
                .host_id
                .as_ref()
                .or(gift.owner_id.as_ref())
                .is_some_and(|p| matches!(p,e::Peer::User(u) if u.user_id==app.account.id));
            let mut manage = |command| actions.push(Action::Present(Event::Manage(id, command)));
            if g.raw.transfer_stars.is_some_and(|n| n >= 0)
                && option_row!(ui, "chat/input_replace", "Передать")
            {
                manage(CommandKind::Transfer);
            }
            if hosted {
                let worn =
                    decorations::user(app.peer_info.result.as_ref().and_then(|r| r.as_ref().ok()))
                        .and_then(|u| u.emoji_status.as_ref())
                        .and_then(crate::telegram::emoji_status::current)
                        .is_some_and(|(choice, _)| choice.collectible == Some(gift.id));
                if worn {
                    if option_row!(ui, "menu/nft_takeoff", "Убрать") {
                        manage(CommandKind::TakeOff);
                    }
                } else if option_row!(ui, "menu/nft_wear", "Надеть") {
                    manage(CommandKind::Wear);
                }
                let listed = market::Price::from_gift(gift).is_some();
                if if listed {
                    option_row!(ui, "menu/tag_sell", "Изменить цену")
                } else {
                    option_row!(ui, "menu/tag_sell", "Продать")
                } {
                    manage(CommandKind::Sell);
                }
                if listed && option_row!(ui, "menu/tag_remove", "Снять с продажи") {
                    manage(CommandKind::Unlist);
                }
            }
        }
        let collection = list.filter.collection;
        if collection > 0
            && g.in_collection(collection)
            && option_row!(ui, "menu/delete", "Убрать из коллекции")
        {
            actions.push(Action::Present(Event::Edit(Edit::Update(
                collection,
                vec![],
                vec![id],
            ))));
        }
        if list.collections.iter().any(|c| !g.in_collection(c.id)) {
            ui.menu_button("Добавить в коллекцию", |ui| {
                for c in list.collections.iter().filter(|c| !g.in_collection(c.id)) {
                    if ui.button(&c.title).clicked() {
                        actions.push(Action::Present(Event::Edit(Edit::Update(
                            c.id,
                            vec![id],
                            vec![],
                        ))));
                        ui.close();
                    }
                }
            });
        }
    }
}
pub(super) fn tabs(ui: &mut egui::Ui, app: &RAyugramApp, actions: &mut Vec<Action>) {
    let list = &app.peer_info.gifts;
    let manager = manager(app);
    let mut total = 38.;
    let tabs = std::iter::once((0, "Все подарки", None))
        .chain(
            list.collections
                .iter()
                .map(|c| (c.id, c.title.as_str(), c.icon.as_ref())),
        )
        .chain(manager.then_some((-1, "+Добавить коллекцию", None)))
        .map(|(id, label, item)| {
            let ink = color(if id == list.filter.collection {
                "windowBoldFg"
            } else {
                "windowSubTextFg"
            });
            let text = ui
                .painter()
                .layout_no_wrap(label.to_string(), semibold(13.), ink);
            let width = chats::pixel_text_width(&text, ui.ctx().pixels_per_point())
                + 16.
                + if item.is_some() { 22. } else { 0. };
            total += width + 2.;
            (id, text, width, item)
        })
        .collect::<Vec<_>>();
    let (view, hover) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
    let p = ui.painter_at(view);
    p.rect_filled(view, 0., color("boxDividerBg"));
    let mut scroll = list.tabs.get();
    let (mut x, excess) = scroll.layout(ui, &hover, total);
    for (id, text, width, item) in tabs {
        let active = id == list.filter.collection;
        let r = Rect::from_center_size(pos2(x + width / 2., view.center().y), vec2(width, 22.));
        x += width + 2.;
        if !view.intersects(r) {
            continue;
        }
        let hit = ui
            .interact(
                r.intersect(view),
                ui.scope_id().with(("gift-tab", id)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        scroll.drag(&hit, excess);
        if active || hit.is_pointer_button_down_on() {
            p.rect_filled(r, 11., color("windowBgRipple"));
        }
        if let Some(item) = item {
            let mut icon_ui = ui.new_child(egui::UiBuilder::new().max_rect(r));
            icon_ui.shrink_clip_rect(view);
            paint(
                &icon_ui,
                app,
                item,
                Rect::from_center_size(r.left_center() + vec2(18., 0.), Vec2::splat(20.)),
                hit.hovered(),
                actions,
            );
        }
        p.galley(
            r.left_center() + vec2(if item.is_some() { 30. } else { 8. }, -text.size().y / 2.),
            text,
            color("windowSubTextFg"),
        );
        if hit.clicked() && !active {
            if id >= 0 {
                scroll.reveal(ui, view, r, excess);
            }
            actions.push(Action::Present(if id < 0 {
                Event::Collection(0)
            } else {
                Event::Filter(Filter {
                    collection: id,
                    ..list.filter
                })
            }));
        }
        if manager
            && id > 0
            && let Some(menu) = crate::ui::appearance::context_at_pointer(&hit)
        {
            menu.gap(0.)
                .frame(history_menu::history_popup_frame())
                .show(|ui| {
                    ui.set_width(204.);
                    if option_row!(ui, "menu/add", "Добавить подарки") {
                        actions.push(Action::Present(Event::Select(id)));
                    }
                    if option_row!(ui, "menu/edit", "Изменить название") {
                        actions.push(Action::Present(Event::Collection(id)));
                    }
                    if option_row!(ui, "menu/delete", "Удалить коллекцию") {
                        actions.push(Action::Present(Event::Delete(id)));
                    }
                });
        }
    }
    scroll.fade(ui, view, excess);
    list.tabs.set(scroll);
}
