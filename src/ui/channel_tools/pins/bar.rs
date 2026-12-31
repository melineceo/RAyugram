use super::{App, Query, confirm};
use crate::model::Chat;
use crate::ui::{
    assets,
    channel_tools::resource,
    chats::{self, MenuClick, bot_keyboard},
    history_menu,
    theme::{color, semibold},
};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2, pos2, vec2};

pub(super) fn title(index: usize, count: usize) -> String {
    if index + 1 >= count {
        "Закреплённое сообщение".into()
    } else if count == 2 {
        "Предыдущее сообщение".into()
    } else {
        format!("Закреплённое сообщение #{}", index + 1)
    }
}

// MessageBar::countBarState. Up to four segments fit in the 2 × 36 stripe.
pub(super) fn position(index: usize, count: usize) -> (f32, f32, f32) {
    let n = count.clamp(1, 4) as f32;
    let height = (36. - 2. * (n - 1.)) / n;
    let offset = (height + 2.) * index as f32;
    let scroll = if count < 5 || index < 2 {
        0.
    } else if index + 2 >= count {
        (height + 2.) * count as f32 - 2. - 36.
    } else {
        offset - (36. - height) / 2.
    };
    (height, offset, scroll)
}

fn stripe(ui: &egui::Ui, rect: Rect, index: usize, count: usize) {
    let (height, offset, scroll) = position(index, count);
    let duration = crate::ui::power::interface_duration(ui.ctx(), 0.16);
    let key = ui.scope_id().with(("pin-stripe", count));
    let scroll = ui
        .ctx()
        .animate_value_with_time(key.with("scroll"), scroll, duration);
    let active = ui
        .ctx()
        .animate_value_with_time(key.with("active"), offset, duration);
    let left = rect.left() + 11.;
    let step = height + 2.;
    let fg = color("msgInReplyBarColor");
    let clip = Rect::from_min_size(pos2(left, rect.top()), vec2(2., 48.));
    let painter = ui.painter_at(clip);
    let first = ((scroll - 6.) / step).floor().max(0.) as usize;
    for i in first..count.min(first + 7) {
        let top = i as f32 * step;
        let y = rect.top() + 6. + top - scroll;
        let part = Rect::from_min_size(pos2(left, y), vec2(2., height));
        painter.rect_filled(part, 1., fg.gamma_multiply(1. / 3.));
        let cut = part.intersect(Rect::from_min_size(
            pos2(left, y + active - top),
            vec2(2., height),
        ));
        if cut.is_positive() {
            painter.rect_filled(cut, 1., fg);
        }
    }
    if count > 4 {
        let fade = (height * 2.5).ceil();
        let first = position(2, count).2;
        let last = position(count - 3, count).2;
        let end = position(count - 1, count).2;
        let top = clip.top() - fade * (1. - (scroll / first).clamp(0., 1.));
        let bottom = clip.bottom() + fade * ((scroll - last) / (end - last)).clamp(0., 1.);
        for row in 0..fade as i32 {
            let y = row as f32;
            let bg = color("historyPinnedBg").gamma_multiply((1. - y / (fade - 2.)).max(0.));
            for y in [top + y, bottom - y - 1.] {
                painter.rect_filled(Rect::from_min_size(pos2(left, y), vec2(2., 1.)), 0., bg);
            }
        }
    }
}

fn list_menu(ui: &egui::Ui, hit: &egui::Response) -> bool {
    let mut clicked = false;
    let label = "Закреплённые сообщения";
    let text =
        ui.painter()
            .layout_no_wrap(label.into(), FontId::proportional(13.), color("windowFg"));
    let width = chats::pixel_text_width(&text, ui.ctx().pixels_per_point()) + 34.;
    egui::Popup::context_menu(hit)
        .width(width)
        .frame(history_menu::history_popup_frame())
        .style(history_menu::menu_style)
        .show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            if chats::menu_row(ui, None, label, color("windowFg")).menu_click() {
                clicked = true;
                ui.close();
            }
        });
    clicked
}

pub(in crate::ui) fn show(ui: &mut egui::Ui, app: &mut App, chat: &Chat) {
    let peer = chat.id;
    let Some(top) = app
        .channel_tools
        .details
        .as_ref()
        .filter(|_| app.channel_tools.detail_chat == Some(peer))
        .and_then(|d| d.pinned.as_ref())
    else {
        return;
    };
    if confirm::hidden(app, peer, app.channel_tools.pins.latest) {
        return;
    }
    let state = &app.channel_tools.pins;
    let selected = state.selected();
    let id = selected.map_or(top.id as i32, |(_, m)| m.id);
    let count = state.count.max(1);
    let index = selected.map_or(count - 1, |(index, _)| index.min(count - 1));
    let give = selected.map_or_else(
        || {
            app.channel_tools
                .details
                .as_ref()
                .is_some_and(|d| d.pinned_giveaway)
        },
        |(_, m)| m.giveaway.is_some(),
    );
    let preview = app
        .display_text(state.summaries.get(&id).unwrap_or(&top.text))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let item = selected.map(|(_, m)| m);
    let thumbnail = state
        .thumbnails
        .get(&id)
        .and_then(|t| t.as_ref())
        .filter(|_| !app.ayu.streamer_mode);
    let call = state.calls.get(&id);
    let custom = (!app.ayu.streamer_mode)
        .then(|| {
            item.and_then(bot_keyboard::pinned_label)
                .or_else(|| call.map(|_| "Присоединиться"))
        })
        .flatten();
    let mut left_click = false;
    let mut right_click = false;
    let mut list = false;
    let mut press = false;
    egui::Panel::top(("pinned-message-bar",peer))
        .exact_size(49.)
        .show_separator_line(false)
        .frame(egui::Frame::new().fill(color("historyPinnedBg")))
        .show(ui,|ui|{
            let rect=ui.available_rect_before_wrap();
            let label=custom.map(|text|{
                let mut job=egui::text::LayoutJob::simple_singleline(text.to_owned(),semibold(13.),color("activeButtonFg"));
                job.wrap=egui::text::TextWrapping::truncate_at_width(120.);
                ui.painter().layout_job(job)
            });
            let width=label.as_ref().map_or(49.,|t|t.size().x.min(120.)+42.);
            let target=Rect::from_min_max(rect.min,rect.max-vec2(width,0.));
            let hit=ui.interact(target,ui.scope_id().with("pinned-message-jump"),Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            left_click=hit.clicked();
            if custom.is_none(){right_click=hit.secondary_clicked();}
            else{list=list_menu(ui,&hit);}
            stripe(ui,rect,index,count);
            let mut left=20.;
            if let Some(t)=thumbnail{
                chats::paint_rounded_texture(ui.painter(),t,Rect::from_min_size(rect.min+vec2(left,8.),Vec2::splat(32.)),egui::CornerRadius::same(3));
                left+=42.;
            }
            for (y,text,font,fg) in [
                (6.,title(index,count),semibold(13.),color("windowActiveTextFg")),
                (24.,preview,FontId::proportional(13.),color("historyComposeAreaFg")),
            ]{
                if y==24.&&give&&!app.ayu.streamer_mode{
                    left+=chats::giveaway::mini(ui,rect.min+vec2(left,y),fg);
                }
                let mut job=egui::text::LayoutJob::simple_singleline(text,font,fg);
                // MessageBar::bodyRect and Text::draw(elisionLines = 1).
                // A long URL may start on this line even when it cannot all fit.
                job.wrap=egui::text::TextWrapping::truncate_at_width((target.width()-left-11.).max(0.));
                ui.painter().galley(rect.min+vec2(left,y),crate::ui::theme::pixel_text(ui.painter().layout_job(job)),fg);
            }
            let control=Rect::from_min_max(pos2(target.right(),rect.top()),rect.max);
            if let Some(label)=label {
                let button=Rect::from_center_size(control.center()-vec2(4.,0.),vec2(width-8.,30.));
                let hit=ui.interact(button,ui.scope_id().with("pinned-bot"),Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let bg=if hit.is_pointer_button_down_on(){"activeButtonBgRipple"}else if hit.hovered(){"activeButtonBgOver"}else{"activeButtonBg"};
                ui.painter().rect_filled(button,15.,color(bg));
                ui.painter().galley(Align2::CENTER_CENTER.anchor_size(button.center(),label.size()).min,label,color("activeButtonFg"));
                press=hit.clicked();
                list|=list_menu(ui,&hit);
            }else{
                let many=count>1||!state.history.initialized;
                let hit=ui.interact(control,ui.scope_id().with("pinned-bar-list"),Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                list=hit.clicked()&&many;
                press=hit.clicked()&&!many;
                let icon=if many{
                    assets::load_adaptive_mask(ui.ctx(),"pinned-bar-list",resource!("pinned_show_all"))
                }else{
                    assets::load_adaptive_mask(ui.ctx(),"pinned-bar-close",[
                        include_bytes!("../../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_button_close.png") as &[u8],
                        include_bytes!("../../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_button_close@2x.png"),
                        include_bytes!("../../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_button_close@3x.png")
                    ])
                };
                assets::paint_icon(ui.painter(),&icon,
                    Rect::from_center_size(control.center(),Vec2::splat(32.)),
                    color(if hit.hovered(){"historyReplyCancelFgOver"}else{"historyReplyCancelFg"}));
            }
            ui.painter().hline(rect.x_range(),rect.top()+0.5,egui::Stroke::new(1.,color("shadowFg")));
        });
    if list {
        super::open(app, peer, id);
    } else if press {
        if let Some(url) = call.filter(|_| custom.is_some()) {
            bot_keyboard::open_link(app, url.clone(), false);
        } else if custom.is_some() {
            bot_keyboard::activate_pin(app, chat, id);
        } else {
            confirm::ask_all(app, peer);
        }
    } else if left_click {
        super::jump(app, peer, id, true);
    } else if right_click {
        let from = state.tracker.get().clicked.unwrap_or(id);
        super::next(app, peer, from, None);
    } else if let Some(edge) = state.edge_needed() {
        super::send(app, peer, Query::Slice(edge));
    } else if !app.ayu.streamer_mode
        && !state.thumbnails.contains_key(&id)
        && item.is_some_and(|m| m.preview_media().is_some())
    {
        super::send(app, peer, Query::Thumbnail(id));
    }
}
