use super::*;
use crate::ui::{
    assets, channel_tools::resource, chats, controls, history_menu, paint_icon, scroll,
};
use eframe::egui::{Color32, Pos2, Response};

pub(in crate::ui) fn draw_radio(ui: &egui::Ui, hit: &Response, at: Pos2, checked: bool, enabled: bool) {
    let selected = ui.ctx().animate_bool_with_time(
        hit.id.with("selected"),
        checked,
        if crate::ui::power::effective(ui.ctx()).interface {
            0.15
        } else {
            0.
        },
    );
    let fg = color(if !enabled {
        "checkboxFg"
    } else if checked {
        "windowBgActive"
    } else if hit.hovered() {
        "windowSubTextFg"
    } else {
        "checkboxFg"
    });
    ui.painter().circle_stroke(at, 9., (2., fg));
    if selected > 0. {
        ui.painter().circle_filled(at, 5. * selected, fg);
    }
}

pub(super) fn option(
    ui: &mut egui::Ui,
    label: &str,
    checked: bool,
    radio: bool,
    height: f32,
) -> bool {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let center = r.left_center() + vec2(33., 0.);
    if radio {
        draw_radio(ui, &hit, center, checked, true);
    } else {
        controls::check_with_id(
            ui,
            hit.id,
            Rect::from_center_size(center, Vec2::splat(22.)),
            checked,
            hit.hovered(),
        );
    }
    hit.widget_info(|| {
        egui::WidgetInfo::selected(
            if radio {
                egui::Role::RadioButton
            } else {
                egui::Role::CheckBox
            },
            true,
            checked,
            label,
        )
    });
    let label = appearance::elided_text(
        ui,
        label,
        FontId::proportional(13.),
        color("windowFg"),
        r.width() - 60.,
    )
    .0;
    ui.painter().text(
        r.left_center() + vec2(54., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.),
        color("windowFg"),
    );
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

pub(in crate::ui) fn dots(ui: &mut egui::Ui, bounds: Rect, header: bool) -> Response {
    let hit = ui
        .interact(bounds, ui.scope_id().with("dots"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let active =
        hit.hovered() || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&hit));
    let mask = assets::load_adaptive_mask(
        ui.ctx(),
        "title-menu-dots",
        [
            include_bytes!(
                "../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots.png"
            ),
            include_bytes!(
                "../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots@2x.png"
            ),
            include_bytes!(
                "../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots@3x.png"
            ),
        ],
    );
    let at = bounds.center() + if header { vec2(-2., 3.) } else { Vec2::ZERO };
    paint_icon(
        ui.painter(),
        &mask,
        Rect::from_center_size(at, vec2(8., 20.)),
        color(if active {
            "boxTitleCloseFgOver"
        } else {
            "boxTitleCloseFg"
        }),
    );
    hit
}

fn menu(
    ui: &mut egui::Ui,
    anchor: &Response,
    row: Option<usize>,
    sharing: bool,
    removed: bool,
) -> Action {
    let mut action = Action::Nothing;
    let width = if row.is_some() { 180. } else { 301. };
    let bottom = if row.is_some() {
        anchor.rect.center() + vec2(17., 20.)
    } else {
        anchor.rect.right_bottom() + vec2(-1., 3.)
    };
    let top = anchor.rect.right_top();
    let edge = Rect::from_min_max(Pos2::new(bottom.x, top.y), bottom);
    egui::Popup::menu(anchor)
        .anchor(edge)
        .align(egui::RectAlign::BOTTOM_END)
        .align_alternatives(&[egui::RectAlign::TOP_END])
        .width(width)
        .style(history_menu::menu_style)
        .frame(history_menu::history_popup_frame().inner_margin(egui::Margin::symmetric(0, 6)))
        .show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            macro_rules! item {
                ($icon:literal,$text:expr,$action:expr,$tint:literal) => {
                    let tex = assets::load_adaptive_mask(ui.ctx(), $icon, resource!($icon));
                    if chats::menu_row(ui, Some(&tex), $text, color($tint)).clicked() {
                        action = $action;
                        ui.close();
                    }
                };
            }
            if let Some(index) = row {
                item!("menu/edit", "Изменить", Action::Edit(row), "windowFg");
                if sharing && !removed {
                    item!("menu/share", "Поделиться", Action::Share(row), "windowFg");
                    item!(
                        "menu/qr_code",
                        "Получить QR-код",
                        Action::Qr(index),
                        "windowFg"
                    );
                }
                if removed {
                    item!(
                        "menu/restore",
                        "Восстановить",
                        Action::Restore(index),
                        "windowFg"
                    );
                } else {
                    item!("menu/delete", "Удалить", Action::Delete(row), "windowFg");
                }
            } else {
                item!(
                    "menu/import_theme",
                    "Добавить прокси из буфера обмена",
                    Action::Import,
                    "windowFg"
                );
                if sharing {
                    item!(
                        "menu/delete",
                        "Удалить все",
                        Action::Delete(None),
                        "attentionButtonFg"
                    );
                }
            }
        });
    let _ = ui;
    action
}

fn divider(ui: &mut egui::Ui, text: &str, min_lines: f32) {
    let width = ui.available_width();
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        FontId::proportional(13.),
        color("windowSubTextFg"),
        width - 44.,
    );
    job.sections[0].format.line_height = Some(18.);
    let lines = ui.painter().layout_job(job);
    let (r, _) = ui.allocate_exact_size(
        vec2(width, lines.size().y.max(min_lines * 18.) + 21.),
        Sense::hover(),
    );
    if min_lines > 0. {
        appearance::paint_divider(ui, r);
    }
    ui.painter()
        .galley(r.min + vec2(22., 7.), lines, color("windowSubTextFg"));
}

fn timeout(ui: &mut egui::Ui, seconds: u32) -> Action {
    use rayugram_connection::ROTATION_SECONDS;
    let mut change = Action::Nothing;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::hover());
    let bar = r.shrink2(vec2(22., 0.));
    let w = bar.width() / ROTATION_SECONDS.len() as f32;
    ui.painter()
        .hline(bar.x_range(), bar.bottom() - 3., (1., color("shadowFg")));
    for (i, &n) in ROTATION_SECONDS.iter().enumerate() {
        let rect = Rect::from_min_size(bar.min + vec2(i as f32 * w, 0.), vec2(w, bar.height()));
        let hit = ui
            .interact(rect, ui.scope_id().with(n), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if hit.clicked() {
            change = Action::Timeout(n);
        }
        if hit.hovered() {
            ui.painter().rect_filled(rect, 4., color("windowBgOver"));
        }
        let fg = color(if n == seconds {
            "windowActiveTextFg"
        } else {
            "windowSubTextFg"
        });
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            format!("{n} с"),
            semibold(13.),
            fg,
        );
        if n == seconds {
            ui.painter().rect_filled(
                Rect::from_min_size(rect.left_bottom() - vec2(0., 5.), vec2(w, 3.)),
                2.,
                fg,
            );
        }
    }
    change
}

fn status_text(
    status: Status,
    active: bool,
    online: bool,
    failed: bool,
) -> (String, Color32, bool) {
    if active {
        if online {
            return (
                tr("lng_proxy_online", "подключён").to_owned(),
                color("windowActiveTextFg"),
                false,
            );
        }
        if !(status == Status::Web && failed) {
            return (
                tr("lng_proxy_connecting", "подключение…").to_owned(),
                color("windowSubTextFg"),
                false,
            );
        }
    }
    match status {
        Status::Available(time) => (
            tr("lng_proxy_available", "доступен, пинг {ping} мс")
                .replace("{ping}", &time.as_millis().to_string()),
            color("boxTextFgGood"),
            false,
        ),
        Status::Pending => (
            tr("lng_proxy_checking", "проверка…").to_owned(),
            color("windowSubTextFg"),
            true,
        ),
        Status::Web if !active => (
            tr("lng_proxy_not_tested", "не проверен").to_owned(),
            color("windowSubTextFg"),
            false,
        ),
        _ => (
            tr("lng_proxy_unavailable", "недоступен").to_owned(),
            color("boxTextFgError"),
            false,
        ),
    }
}

fn proxy_row(
    ui: &mut egui::Ui,
    i: usize,
    proxy: &Proxy,
    status: Option<Status>,
    selected: bool,
    enabled: bool,
    online: bool,
    failed: bool,
) -> Action {
    let width = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(width, 54.), Sense::hover());
    if !ui.is_rect_visible(r) {
        return Action::Nothing;
    }
    let removed = status.is_none();
    let body = Rect::from_min_max(r.min, r.max - vec2(54., 0.));
    let hit = ui.interact(
        body,
        ui.scope_id().with("apply"),
        if removed {
            Sense::hover()
        } else {
            Sense::click()
        },
    );
    if !removed && hit.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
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
    let active = selected && enabled;
    let mark = r.left_center() + vec2(33., 0.);
    if active && !online && !failed {
        egui::Spinner::new()
            .size(18.)
            .color(color("windowActiveTextFg"))
            .paint_at(ui, Rect::from_center_size(mark, Vec2::splat(18.)));
    } else {
        draw_radio(ui, &hit, mark, selected, enabled && !removed);
    }

    let title = r.min + vec2(54., 17.);
    let opacity = if removed { 0.45 } else { 1. };
    let muted = color("windowSubTextFg").gamma_multiply(opacity);
    let name = ui.painter().text(
        title,
        Align2::LEFT_CENTER,
        format!("{} ", proxy.kind.name()),
        semibold(13.),
        color("windowFg").gamma_multiply(opacity),
    );
    let endpoint = appearance::elided_text(
        ui,
        &proxy.endpoint(),
        semibold(13.),
        muted,
        r.right() - 56. - name.right(),
    )
    .0;
    ui.painter().text(
        name.right_center(),
        Align2::LEFT_CENTER,
        endpoint,
        semibold(13.),
        muted,
    );
    let (text, tint, checking) = status_text(status.unwrap_or(Status::Web), active, online, failed);
    let mut at = title + vec2(0., 20.);
    if checking {
        egui::Spinner::new().size(8.).color(muted).paint_at(
            ui,
            Rect::from_center_size(at + vec2(4., 0.), Vec2::splat(8.)),
        );
        at.x += 13.;
    }
    ui.painter().text(
        at,
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(13.),
        if removed { muted } else { tint },
    );
    let anchor = dots(
        ui,
        Rect::from_center_size(r.right_center() - vec2(32., 0.), Vec2::splat(46.)),
        false,
    );
    if hit.clicked() {
        return Action::Select(i);
    }
    menu(ui, &anchor, Some(i), proxy.kind != Kind::Http, removed)
}

pub(super) fn list(
    root: &egui::Ui,
    list: &List,
    p: &Preferences,
    states: &[Status],
    online: bool,
    failed: bool,
) -> Action {
    let mut action = Action::Nothing;
    let popup = egui::Popup::is_any_open(root.ctx());
    let width = 364f32.min((root.max_rect().width() - 20.).max(1.));
    let response=join::dialog(root,"connection-settings").show(root.ctx(),|ui|{
        ui.set_width(width);
        ui.spacing_mut().item_spacing=Vec2::ZERO;
        let (header,_)=ui.allocate_exact_size(vec2(width,48.),Sense::hover());
        join::heading(ui,header,"Настройки прокси");
        let anchor=dots(ui,Rect::from_min_size(header.right_top()-vec2(48.,0.),Vec2::splat(48.)),true);
        action=menu(ui,&anchor,None,!list.rows.is_empty(),false);
        let available=(crate::ui::window::body_rect(root).height()-122.).clamp(1.,492.);
        let scroll=scroll::vertical(ui,"connection-list",false).max_height(available).auto_shrink([false,true]).show(ui,|ui|{
            ui.set_width(width);
            ui.add_space(3.);
            if option(ui,"Через IPv6 (если возможно)",p.ipv6,false,33.){action=Action::Ipv6;}
            for (mode,label) in [
                (Mode::Direct,"Отключить прокси"),
                (Mode::System,"Использовать системные настройки прокси"),
                (Mode::Custom,"Использовать собственный прокси"),
            ]{
                if option(ui,label,p.mode==mode,true,33.){action=Action::Mode(mode);}
            }
            if p.can_rotate(){
                if option(ui,tr("lng_proxy_auto_switch","Автоматически переключать прокси"),p.rotate,false,33.){action=Action::Rotate;}
                if p.rotate{
                    let change=timeout(ui,p.rotate_after);
                    if change!=Action::Nothing{action=change;}
                    divider(ui,tr("lng_proxy_auto_switch_about","Выберите, через какое время подключаться к ближайшему доступному прокси, если текущий перестанет работать."),0.);
                }
            }
            ui.add_space(15.);
            divider(ui,tr("lng_proxy_about","Использование прокси-сервера может помочь, если Telegram не удаётся установить соединение в Вашем регионе."),3.);
            let start=ui.next_widget_position().y;
            ui.add_space(8.);
            if list.rows.is_empty(){
                let r=ui.allocate_exact_size(vec2(width,102.),Sense::hover()).0;
                ui.painter().text(r.center()+vec2(0.,6.),Align2::CENTER_CENTER,tr("lng_proxy_description","Здесь будет список сохранённых прокси."),FontId::proportional(13.),color("windowSubTextFg"));
            }
            for (i,proxy) in list.rows.iter().enumerate().rev(){
                let index=list.index(p,i);
                let status=index.and_then(|k|states.get(k).copied());
                let change=ui.push_id(("proxy",i),|ui|proxy_row(ui,i,proxy,status,index.is_some()&&p.selected==index,
                    p.mode==Mode::Custom,online,failed)).inner;
                if change!=Action::Nothing{action=change;}
            }
            ui.add_space(8.);
            if p.list.iter().any(|p|p.kind!=Kind::Http)
                &&appearance::source_settings_row(ui,icon!("menu/copy"),tr("lng_proxy_edit_share_list_button","Поделиться списком прокси"),None,true).clicked(){
                action=Action::Share(None);
            }
            ui.add_space((start+162.-ui.next_widget_position().y).max(0.));
        });
        scroll::overlay(ui,&scroll,scroll::Kind::Dialogs);
        let footer=ui.allocate_exact_size(vec2(width,54.),Sense::hover()).0;
        let (add,right)=button(ui,footer,footer.right()-10.,"Добавить прокси",true);
        if add{action=Action::Edit(None);}
        if button(ui,footer,right-6.,"Закрыть",true).0{action=Action::Close;}
    });
    if response.should_close() && !popup {
        Action::Close
    } else {
        action
    }
}

pub(in crate::ui) fn inform(root: &egui::Ui, text: &str) -> bool {
    let mut ok = false;
    let response = join::dialog(root, "proxy-error").show(root.ctx(), |ui| {
        ui.set_width(320.);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(24, 18))
            .show(ui, |ui| {
                ui.label(egui::RichText::new(text).color(color("windowFg")).size(14.));
            });
        let footer = ui.allocate_exact_size(vec2(320., 54.), Sense::hover()).0;
        ok = button(ui, footer, footer.right() - 10., "ОК", true).0;
    });
    ok || response.should_close()
}

pub(super) fn notice(root: &egui::Ui, text: &str) {
    let painter = root.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::unique("proxy-toast"),
    ));
    let g = painter.layout(
        text.to_owned(),
        FontId::proportional(13.),
        Color32::WHITE,
        root.max_rect().width().min(392.) - 36.,
    );
    let at = crate::ui::window::body_rect(root).center();
    painter.rect_filled(
        Rect::from_center_size(at, g.size() + vec2(36., 24.)),
        8.,
        Color32::from_black_alpha(200),
    );
    painter.galley(at - g.size() * 0.5, g, Color32::WHITE);
}
