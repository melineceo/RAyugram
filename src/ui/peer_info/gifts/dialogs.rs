use super::*;
use crate::telegram::{clock::server_time, peer_info::gifts::convertible};

pub(super) enum Dialog {
    Name {
        id: i32,
        text: String,
        focus: bool,
    },
    Delete(i32),
    Details(usize),
    Exchange {
        index: usize,
        id: Id,
        date: i32,
        stars: i64,
    },
}
enum Choice {
    Close,
    Save(Edit),
    Exchange(Dialog),
    Sender(i64, bool),
    Stars,
}

fn exchange(g: &Gift, app: &RAyugramApp) -> Option<(Id, i64)> {
    let data = app.peer_info.result.as_ref()?.as_ref().ok()?;
    if !data.manage_gifts || !(app.peer_info.mine || data.rights.is_some_and(|r| r.creator)) {
        return None;
    }
    Some((
        g.id?,
        convertible(&g.raw, server_time(), app.peer_info.gifts.convert_period)?,
    ))
}
fn small_link(ui: &mut egui::Ui, at: Pos2, txt: &str, tag: &str) -> bool {
    let fg = color("windowActiveTextFg");
    let layout = ui
        .painter()
        .layout_no_wrap(txt.into(), FontId::proportional(12.), fg);
    let w = (ui.max_rect().right() - at.x - 25.).clamp(0., layout.size().x + 12.);
    let rect = Rect::from_min_size(at - vec2(0., 10.), vec2(w, 20.));
    let hit = ui
        .interact(rect, ui.scope_id().with(tag), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter_at(rect);
    p.rect_filled(
        rect,
        10.,
        fg.gamma_multiply(if hit.hovered() { 0.21 } else { 0.09 }),
    );
    p.galley(
        rect.left_center() + vec2(6., -layout.size().y / 2.),
        layout,
        fg,
    );
    hit.clicked()
}
fn table(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    index: usize,
    g: &Gift,
    stars: i64,
    result: &mut Option<Choice>,
) {
    let list = &app.peer_info.gifts;
    let show_sender = !(app.peer_info.mine && g.saved_by_self(app.account.id));
    let fields = if show_sender { 114. } else { 76. };
    let sender = g.sender.and_then(|id| list.peers.get(&id));
    let text = if let Some(e::TextWithEntities::Entities(text)) = g.raw.message.as_ref() {
        text.text.as_str()
    } else {
        ""
    };
    let note = history_menu::text_layout(
        ui,
        text,
        FontId::proportional(12.),
        color("windowFg"),
        ui.available_width() - 76.,
        18.,
    );
    let note_h = if text.is_empty() {
        0.
    } else {
        note.size().y + 18.
    };
    let (r, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), fields + note_h), Sense::hover());
    let r = r.shrink2(vec2(24., 0.));
    let split = r.left() + 92f32.min(r.width() * 0.41);
    let p = ui.painter_at(r);
    let fg = color("windowFg");
    let link = color("windowActiveTextFg");
    let border = Stroke::new(1., color("menuSeparatorFg"));
    p.rect_filled(
        r.with_max_x(split).with_max_y(r.top() + fields),
        egui::CornerRadius {
            nw: 6,
            sw: if note_h > 0. { 0 } else { 6 },
            ne: 0,
            se: 0,
        },
        color("windowBgOver"),
    );
    p.vline(split, r.top()..=r.top() + fields, border);
    p.rect_stroke(r, 6., border, egui::StrokeKind::Inside);
    let font = FontId::proportional(12.);
    let first = usize::from(!show_sender);
    for (i, key) in ["От", "Дата", "Стоимость"]
        .into_iter()
        .enumerate()
        .skip(first)
    {
        let y = r.top() + 19. + 38. * (i - first) as f32;
        p.text(
            pos2(r.left() + 14., y),
            Align2::LEFT_CENTER,
            key,
            font.clone(),
            fg,
        );
        if i < 2 || note_h > 0. {
            p.hline(r.x_range(), y + 19., border);
        }
    }
    if note_h > 0. {
        p.galley(r.min + vec2(14., fields + 9.), note, fg);
    }
    let from = pos2(split + 13., r.top() + 19. - first as f32 * 38.);
    if let Some(peer) = sender.filter(|_| show_sender) {
        sender_badge(ui, app, Some(peer), from + vec2(12., 0.));
        let name = chats::ellipsize(
            ui,
            if peer.id == app.account.id {
                &app.account.name
            } else {
                &peer.title
            },
            font.clone(),
            (r.right() - from.x - 102.).max(20.),
        );
        let name_rect = p.text(
            from + vec2(31., 0.),
            Align2::LEFT_CENTER,
            name,
            font.clone(),
            link,
        );
        let hit = ui
            .interact(
                Rect::from_min_max(
                    from - vec2(0., 13.),
                    name_rect.right_center() + vec2(0., 13.),
                ),
                ui.scope_id().with("from"),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if hit.clicked() {
            *result = Some(Choice::Sender(peer.id, false));
        }
        if peer.id != app.account.id
            && peer.kind == ChatKind::Private
            && small_link(
                ui,
                name_rect.right_center() + vec2(5., 0.),
                "подарок",
                "give-back",
            )
        {
            *result = Some(Choice::Sender(peer.id, true));
        }
    } else if show_sender {
        p.text(
            from,
            Align2::LEFT_CENTER,
            "Анонимный отправитель",
            font.clone(),
            fg,
        );
    }
    let date = usernames::collectible::date(g.raw.date, Local::now());
    p.text(
        from + vec2(0., 38.),
        Align2::LEFT_CENTER,
        date,
        font.clone(),
        fg,
    );
    let price = from + vec2(0., 76.);
    crate::ui::settings_store::affiliate_star(
        ui,
        Rect::from_center_size(price + vec2(9., 0.), Vec2::splat(16.)),
    );
    let ink = p.text(
        price + vec2(20., 0.),
        Align2::LEFT_CENTER,
        decorations::number(stars),
        font,
        fg,
    );
    if let Some((id, n)) = exchange(g, app) {
        let label = format!(
            "продать за {}",
            count_text(
                n.clamp(0, i32::MAX as i64) as i32,
                ["звезду", "звезды", "звёзд"]
            )
        );
        if small_link(ui, ink.right_center() + vec2(5., 0.), &label, "convert") {
            *result = Some(Choice::Exchange(Dialog::Exchange {
                index,
                id,
                date: g.raw.date,
                stars: n,
            }));
        }
    }
}

pub(in crate::ui::peer_info) fn visibility(ui: &mut egui::Ui, hidden: bool) -> bool {
    center(
        ui,
        if hidden {
            "Этот подарок скрыт, его видите только Вы."
        } else {
            "Этот подарок виден всем в Вашем профиле."
        },
        FontId::proportional(13.),
        color("windowSubTextFg"),
        18.,
    );
    !hidden
        && center(
            ui,
            "Скрыть ›",
            FontId::proportional(13.),
            color("windowActiveTextFg"),
            18.,
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

pub(super) fn center(
    ui: &mut egui::Ui,
    label: &str,
    font: FontId,
    ink: Color32,
    line: f32,
) -> egui::Response {
    let mut job = egui::text::LayoutJob::simple(
        label.into(),
        font,
        ink,
        (ui.available_width() - 48.).max(36.),
    );
    job.halign = egui::Align::Center;
    job.sections[0].format.line_height = Some(line);
    let text = ui.painter().layout_job(job);
    let (r, hit) =
        ui.allocate_exact_size(vec2(ui.available_width(), text.size().y), Sense::click());
    ui.painter().galley(r.center_top(), text, ink);
    hit
}

fn details(root: &egui::Ui, app: &RAyugramApp, index: usize, g: &Gift) -> Option<Choice> {
    let e::StarGift::Gift(plain) = &g.raw.gift else {
        return Some(Choice::Close);
    };
    let mut result = None;
    let manage = manager(app) && g.id.is_some();
    let id = g.id.filter(|_| manage);
    let hidden = manage && g.raw.unsaved;
    let amount = exchange(g, app).map(|(_, n)| n);
    let width = (crate::ui::window::body_rect(root).width() - 20.).clamp(160., 364.);
    let note = match &g.raw.message {
        Some(e::TextWithEntities::Entities(t)) if !t.text.is_empty() => {
            18. + history_menu::text_layout(
                root,
                &t.text,
                FontId::proportional(12.),
                color("windowFg"),
                width - 76.,
                18.,
            )
            .size()
            .y
        }
        _ => 0.,
    };
    let saved = app.peer_info.mine && g.saved_by_self(app.account.id);
    let anonymous = manage && g.raw.name_hidden && g.sender.is_some();
    let height = if manage {
        482. - if hidden { 18. } else { 0. }
            - if saved { 38. } else { 0. }
            - if amount.is_none() { 18. } else { 0. }
            + if anonymous { 36. } else { 0. }
    } else {
        434.
    } + note;
    let modal = decorations::dialog_frame(root, "ordinary-profile-gift", height, |ui, w, h| {
        egui::ScrollArea::vertical()
            .max_height(h - 64.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_min_width(w);
                let (r, _) = ui.allocate_exact_size(vec2(w, 151.), Sense::hover());
                let art = Rect::from_center_size(r.center() - vec2(0., 1.), Vec2::splat(120.));
                model(ui, app, &g.model, art, true);
                center(
                    ui,
                    if saved {
                        "Сохранённый подарок"
                    } else if app.peer_info.mine {
                        "Подарок Вам"
                    } else {
                        "Подарок"
                    },
                    semibold(16.),
                    color("boxTitleFg"),
                    28.,
                );
                ui.add_space(11.);
                if manage {
                    let message = if let Some(n) = amount {
                        format!(
                            "Добавьте его в свой профиль или обменяйте на {}.",
                            count_text(
                                n.min(i32::MAX as i64) as i32,
                                ["звезду", "звезды", "звёзд"]
                            )
                        )
                    } else if hidden {
                        "Вы можете добавить этот подарок в профиль.".into()
                    } else {
                        "Вы можете скрыть этот подарок из профиля.".into()
                    };
                    let mut job = egui::text::LayoutJob::default();
                    job.halign = egui::Align::Center;
                    job.wrap.max_width = w - 48.;
                    for (s, c) in [
                        (message.as_str(), color("boxTextFg")),
                        (
                            if amount.is_some() {
                                " Подробнее о звёздах ›"
                            } else {
                                ""
                            },
                            color("windowActiveTextFg"),
                        ),
                    ] {
                        job.append(
                            s,
                            0.,
                            egui::TextFormat {
                                font_id: FontId::proportional(13.),
                                color: c,
                                line_height: Some(18.),
                                ..Default::default()
                            },
                        );
                    }
                    let text = ui.painter().layout_job(job);
                    let (r, _) = ui.allocate_exact_size(vec2(w, text.size().y), Sense::hover());
                    if amount.is_some() {
                        let start = message.chars().count() + 1;
                        let mut offset = 0;
                        for line in &text.rows {
                            let mut bounds = Rect::NOTHING;
                            for glyph in &line.glyphs {
                                if offset >= start {
                                    bounds = bounds.union(glyph.logical_rect());
                                }
                                offset += 1;
                            }
                            if bounds.is_positive()
                                && ui
                                    .interact(
                                        bounds.translate(
                                            r.center_top().to_vec2() + line.pos.to_vec2(),
                                        ),
                                        ui.scope_id().with(("stars", offset)),
                                        Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                            {
                                result = Some(Choice::Stars);
                            }
                        }
                    }
                    ui.painter()
                        .galley(r.center_top(), text, color("boxTextFg"));
                    ui.add_space(15.);
                }
                table(ui, app, index, g, plain.stars, &mut result);
                ui.add_space(10.);
                let ink = color("windowSubTextFg");
                if let Some(id) = id {
                    if visibility(ui, hidden) {
                        result = Some(Choice::Save(Edit::Show(id, false)));
                    }
                    if anonymous {
                        ui.add_space(18.);
                        center(
                            ui,
                            "Имя отправителя видите только Вы.",
                            FontId::proportional(13.),
                            ink,
                            18.,
                        );
                    }
                } else if center(
                    ui,
                    "Условия использования звёзд ›",
                    FontId::proportional(13.),
                    color("windowActiveTextFg"),
                    18.,
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
                {
                    ui.ctx()
                        .open_url(egui::OpenUrl::new_tab("https://telegram.org/tos/stars"));
                }
                ui.add_space(14.);
            });
        if decorations::done_button(
            ui,
            w,
            22.,
            if hidden {
                "Добавить в профиль"
            } else {
                "OK"
            },
        ) {
            result = Some(if let Some(id) = id.filter(|_| hidden) {
                Choice::Save(Edit::Show(id, true))
            } else {
                Choice::Close
            });
        }
    });
    if modal.should_close() {
        Some(Choice::Close)
    } else {
        result
    }
}
fn prompt(root: &egui::Ui, dialog: &mut Dialog, app: &RAyugramApp) -> Option<Choice> {
    let body = crate::ui::window::body_rect(root);
    let key = egui::Id::unique("gift-profile-prompt");
    let modal=egui::Modal::new(key).area(egui::Modal::default_area(key).constrain_to(body)
        .anchor(Align2::CENTER_CENTER,Vec2::ZERO)).frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg")).show(root.ctx(),|ui|{
        ui.set_width(320f32.min(body.width()-16.));
        ui.spacing_mut().item_spacing=Vec2::ZERO;
        let mut enter=false;
        let (label,attention,edit)=match dialog{
            Dialog::Name{id,text,focus}=>{
                history_menu::dialog_heading(ui,if *id==0{"Новая коллекция"}else{"Изменить название"});
                ui.add_space(11.);
                if *id==0{
                    let message="Придумайте название для коллекции и добавьте в неё подарки.";
                    let ink=color("boxTextFg");
                    let galley=history_menu::text_layout(ui,message,FontId::proportional(13.),ink,ui.available_width()-48.,18.);
                    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),galley.size().y),Sense::hover());
                    ui.painter().galley(r.min+vec2(24.,0.),galley,ink);
                }
                let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),36.),Sense::hover());
                let line=r.shrink2(vec2(24.,0.));
                let mut field=ui.new_child(egui::UiBuilder::new().max_rect(line.shrink2(vec2(2.,8.))));
                let hit=field.add(egui::TextEdit::singleline(text).frame(egui::Frame::NONE).font(FontId::proportional(14.)).hint_text("Название").char_limit(32).margin(egui::Margin::ZERO));
                if *focus { hit.request_focus(); *focus=ui.is_sizing_pass()||ui.input(|i|i.pointer.any_click()); }
                crate::ui::appearance::input_menu::show(&hit,text,32);
                ui.painter().hline(line.x_range(),line.bottom()-1.,if hit.has_focus(){(2.,color("activeButtonBg"))}else{(1.,color("windowSubTextFg"))});
                enter=hit.lost_focus()&&ui.input(|i|i.key_pressed(egui::Key::Enter))&&!egui::Popup::is_any_open(ui.ctx());
                let edit=(!text.trim().is_empty()).then(||if *id==0{Edit::Create(text.clone(),vec![])}else{Edit::Rename(*id,text.clone())});
                (if *id==0{"Создать"}else{"Сохранить"},false,edit)
            }
            Dialog::Delete(id)=>{
                history_menu::confirmation_text(ui,"Вы уверены, что хотите удалить эту коллекцию?");
                ("Удалить",true,Some(Edit::Delete(*id)))
            }
            Dialog::Exchange{index,id,date,stars}=>{
                let qty=count_text((*stars).min(i32::MAX as i64) as i32,["звезду","звезды","звёзд"]);
                history_menu::dialog_heading(ui,"Обменять подарок");
                history_menu::confirmation_text(ui,&format!("Обменять подарок на {qty}? Подарок будет удалён навсегда. Это действие нельзя отменить."));
                let edit=app.peer_info.gifts.rows.get(*index).filter(|g|g.raw.date==*date && exchange(g,app)==Some((*id,*stars)))
                    .map(|_|Edit::Convert{id:*id,date:*date,stars:*stars});
                ("Обменять",false,edit)
            }
            Dialog::Details(_)=>return Some(Choice::Close),
        };
        let (save,cancel,_)=history_menu::footer(ui,label,attention,true,false,edit.is_some());
        if cancel {Some(Choice::Close)}else if save || enter{edit.map(Choice::Save)}else{None}
    });
    if modal.should_close() {
        Some(Choice::Close)
    } else {
        modal.inner
    }
}

pub(in crate::ui::peer_info) fn overlay(
    root: &egui::Ui,
    app: &mut RAyugramApp,
    chat: &Chat,
) -> bool {
    if app.peer_info.gifts.managing.is_some() {
        manage::overlay(root, app, chat);
        return true;
    }
    let Some(mut dialog) = app.peer_info.gifts.dialog.take() else {
        return false;
    };
    let choice = if let Dialog::Details(index) = dialog {
        let Some(g) = app.peer_info.gifts.rows.get(index) else {
            return true;
        };
        details(root, app, index, g)
    } else {
        prompt(root, &mut dialog, app)
    };
    match choice {
        None => app.peer_info.gifts.dialog = Some(dialog),
        Some(Choice::Close) => {
            if let Dialog::Exchange { index, .. } = dialog {
                app.peer_info.gifts.dialog = Some(Dialog::Details(index));
            }
        }
        Some(Choice::Save(edit)) => apply_event(app, chat, Event::Edit(edit)),
        Some(Choice::Exchange(next)) => app.peer_info.gifts.dialog = Some(next),
        Some(Choice::Sender(id, give)) => {
            if let Some(sender) = app.peer_info.gifts.sender(id).cloned() {
                if give {
                    apply(app, &sender, Action::Gift);
                } else {
                    app.peer_info.gifts.dialog = Some(dialog);
                    open_card(app, sender, id > 0);
                }
            }
        }
        Some(Choice::Stars) => {
            app.peer_info = State::default();
            app.open_settings(crate::ui::SettingsPage::Stars);
        }
    }
    true
}
