use crate::{
    app::RAyugramApp,
    model::{Chat, ChatKind},
    telegram::{
        Command,
        dialog_quick::{Operation, Request},
        filters::{FilterDialog, PeerClass},
    },
};
use eframe::egui::{self, FontId};
pub(super) mod animation;
use animation::Icon;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Action {
    Mute,
    Pin,
    Read,
    Archive,
    Delete,
    #[default]
    Disabled,
}
use crate::telegram::settings_security::labels::tr;
impl Action {
    fn label(self)->&'static str{
        match self {
            Self::Mute => tr("lng_settings_quick_dialog_action_mute","Выкл. звук"),
            Self::Pin => tr("lng_settings_quick_dialog_action_pin","Закрепить"),
            Self::Read => tr("lng_settings_quick_dialog_action_read","Прочитать"),
            Self::Archive => tr("lng_settings_quick_dialog_action_archive","В архив"),
            Self::Delete => tr("lng_settings_quick_dialog_action_delete","Удалить"),
            Self::Disabled => tr("lng_settings_quick_dialog_action_disabled","Сменить папку"),
        }
    }
    fn menu_icon(self)->&'static [u8] {
        macro_rules! icon { ($name:literal)=>{include_bytes!(concat!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/",$name,".png"))}; }
        match self {
            Self::Mute=>icon!("mute"),Self::Pin=>icon!("pin"),
            Self::Read=>icon!("read"),Self::Archive=>icon!("archive"),
            Self::Delete=>icon!("delete"),Self::Disabled=>icon!("show_in_folder"),
        }
    }
}
const OPTIONS:[Action;6]=[Action::Mute,Action::Pin,Action::Read,Action::Archive,Action::Delete,Action::Disabled];

pub fn settings(ui: &mut egui::Ui, choice: &mut Action) {
    use super::appearance::{source_settings_row,divider_text,layer,radio_row};
    let id=ui.scope_id().with("settings-quick-dialog-action");
    let response = source_settings_row(ui, choice.menu_icon(), choice.label(), None, true);
    super::settings_search::highlight(ui, "chat/quick-dialog-action", response.rect);
    let clicked = response.clicked();
    ui.add_space(6.);
    divider_text(ui,tr("lng_settings_quick_dialog_action_about","Действие, которое будет выполняться при нажатии средней кнопки мыши или смахивании влево в списке чатов."));
    let frame=ui.ctx().cumulative_frame_nr();
    if clicked || ui.data(|d|d.get_temp::<u64>(id)).is_some_and(|v|frame.saturating_sub(v)<=1) {
        let close=layer::small(ui,id,tr("lng_settings_quick_dialog_action_title","Быстрое действие с чатом"),266.,tr("lng_box_ok","ОК"),|ui|{
            preview(ui,choice);
            ui.add_space(12.);
            for value in OPTIONS {
                if radio_row(ui,value.label(),*choice==value){*choice=value;}
            }
        });
        ui.data_mut(|d|if close{d.remove::<u64>(id)}else{d.insert_temp(id,frame);});
    }
}
fn preview(ui:&mut egui::Ui, choice:&Action) {
    let (row, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 62.), egui::Sense::hover());
    let painter = ui.painter().with_clip_rect(row);
    let end = (row.right() - 124.).max(row.left() + 60.);
    let band = egui::Rect::from_min_max(
        egui::pos2(end - 60., row.top()),
        egui::pos2(end, row.bottom()),
    );
    let pale = super::theme::color("windowBgOver");
    painter.line_segment(
        [row.left_top(), egui::pos2(end, row.top())],
        egui::Stroke::new(1., pale),
    );
    painter.line_segment(
        [row.left_bottom(), egui::pos2(end, row.bottom())],
        egui::Stroke::new(1., pale),
    );
    painter.circle_filled(egui::pos2(row.left(), row.center().y), 20.6, pale);
    for (y, w) in [(-13., 48.), (8., 80.)] {
        painter.rect_filled(
            egui::Rect::from_min_size(
                egui::pos2(row.left() + 31., row.center().y + y),
                egui::vec2(w, 8.),
            ),
            4.,
            pale,
        );
    }
    let bg = match choice {
        Action::Disabled => "windowSubTextFgOver",
        Action::Delete => "attentionButtonFg",
        _ => "windowBgActive",
    };
    painter.rect_filled(band, egui::CornerRadius{ne:6,se:6,nw:0,sw:0}, super::theme::color(bg));
    let op = match choice {
        Action::Disabled => None,
        Action::Mute => Some(Operation::Mute(true)),
        Action::Pin => Some(Operation::Pin {
            folder: 0,
            value: true,
        }),
        Action::Read => Some(Operation::Unread(false)),
        Action::Archive => Some(Operation::Archive(true)),
        Action::Delete => Some(Operation::Delete { revoke: false }),
    };
    let timer = ui.scope_id().with("quick-action-preview-epoch");
    let now = ui.input(|i| i.time);
    let frame = ui.ctx().cumulative_frame_nr();
    let start = ui.data_mut(|d| {
        let start = d
            .get_temp::<(Action, u64, f64)>(timer)
            .filter(|(a, f, _)| *a == *choice && frame.saturating_sub(*f) <= 1)
            .map_or(now, |v| v.2);
        d.insert_temp(timer, (*choice, frame, start));
        start
    });
    draw(&painter, band, op, now - start);
    let hint=if *choice==Action::Disabled {tr("lng_settings_quick_dialog_action_swipe","Смахивание влево")}
        else{tr("lng_settings_quick_dialog_action_both","Смахивание и средняя кнопка")};
    let mut job=egui::text::LayoutJob::simple(hint.into(),FontId::proportional(11.),super::theme::color("windowSubTextFg"),80.);
    job.halign=egui::Align::Center;
    let layout=painter.layout_job(job);
    painter.galley(egui::pos2(row.right()-64.,row.center().y-layout.size().y*0.5),layout,super::theme::color("windowSubTextFg"));
}
fn resolve(
    action: Action,
    chat: &Chat,
    d: &FilterDialog,
    folder: i32,
    pinned: bool,
    muted: bool,
) -> Option<Operation> {
    let archived = d.folder_id? == 1;
    let unread = d.has_unread() || d.has_mention();
    let community = d.class == PeerClass::Community;
    match action {
        Action::Mute if chat.kind != ChatKind::Saved => Some(Operation::Mute(!muted)),
        Action::Pin => Some(Operation::Pin {
            folder,
            value: !pinned,
        }),
        Action::Read if chat.forum && unread && !community => Some(Operation::ReadForum),
        Action::Read if !chat.forum && !community => Some(Operation::Unread(!unread)),
        Action::Archive
            if !community && (archived || (chat.kind != ChatKind::Saved && chat.id != 777000)) =>
        {
            Some(Operation::Archive(!archived))
        }
        Action::Delete if !community && chat.kind != ChatKind::Saved => {
            Some(Operation::Delete { revoke: false })
        }
        _ => None,
    }
}
fn label(op: Operation) -> &'static str {
    match op {
        Operation::Mute(true) => "Отключить звук",
        Operation::Mute(false) => "Включить звук",
        Operation::Pin { value: true, .. } => "Закрепить",
        Operation::Pin { value: false, .. } => "Открепить",
        Operation::Unread(false) | Operation::ReadForum => "Прочитать",
        Operation::Unread(true) => "Не прочитано",
        Operation::Archive(true) => "В архив",
        Operation::Archive(false) => "Из архива",
        Operation::Delete { .. } => "Удалить",
    }
}
pub fn paint_start(ui: &egui::Ui) -> egui::layers::ShapeIdx {
    ui.ctx().graphics(|g| {
        g.get(ui.layer_id())
            .map_or(egui::layers::ShapeIdx(0), |list| list.next_idx())
    })
}
fn icon(op: Option<Operation>) -> Icon {
    match op {
        None => Icon::Disabled,
        Some(Operation::Mute(true)) => Icon::Mute,
        Some(Operation::Mute(false)) => Icon::Unmute,
        Some(Operation::Pin { value: true, .. }) => Icon::Pin,
        Some(Operation::Pin { value: false, .. }) => Icon::Unpin,
        Some(Operation::Unread(false) | Operation::ReadForum) => Icon::Read,
        Some(Operation::Unread(true)) => Icon::Unread,
        Some(Operation::Archive(true)) => Icon::Archive,
        Some(Operation::Archive(false)) => Icon::Unarchive,
        Some(Operation::Delete { .. }) => Icon::Delete,
    }
}
fn draw(p: &egui::Painter, rect: egui::Rect, op: Option<Operation>, elapsed: f64) {
    let size = if op.is_none() { 25. } else { 20. };
    let top = rect.center().y - size;
    animation::paint(
        p,
        icon(op),
        egui::Rect::from_min_size(
            egui::pos2(rect.center().x - size / 2., top),
            egui::Vec2::splat(size),
        ),
        elapsed,
    );
    let label = op.map_or_else(||Action::Disabled.label(),label);
    let fg = super::theme::color("premiumButtonFg");
    for px in (5..=13).rev() {
        let text = p.layout_no_wrap(label.to_owned(), super::theme::semibold(px as f32), fg);
        if text.size().x <= rect.width() || px == 5 {
            p.galley(
                egui::pos2(
                    rect.center().x - text.size().x / 2.,
                    top + 2. * size - text.size().y,
                ),
                text,
                fg,
            );
            break;
        }
    }
}
pub(super) fn request(app: &RAyugramApp, chat: &Chat, action: Action) -> Option<Request> {
    let folder = if app.show_archive {
        0
    } else {
        app.active_filter_id
    };
    let pinned = if folder == 0 {
        chat.pinned
    } else {
        app.filters
            .iter()
            .find(|f| f.id == folder)?
            .pinned_index(chat.id)
            .is_some()
    };
    let op = resolve(
        action,
        chat,
        app.filter_dialogs.get(&chat.id)?,
        folder,
        pinned,
        app.channel_muted(chat.id),
    )?;
    Some(Request {
        account: app.account.id,
        generation: app.auth_generation,
        chat: chat.id,
        op,
    })
}
fn blocked(app: &RAyugramApp, req: Request) -> bool {
    app.dialog_quick_pending.contains_key(&req.chat)
        || matches!(req.op,Operation::Pin{folder,..} if folder!=0 && app.dialog_quick_pending.values().any(|r|matches!(r.op,Operation::Pin{folder:f,..} if f==folder)))
}
fn find(app: &RAyugramApp, id: i64) -> Option<&Chat> {
    app.chats
        .iter()
        .chain(&app.archived_chats)
        .find(|c| c.id == id)
}
pub(super) fn valid(app: &RAyugramApp, req: Request) -> bool {
    req.current(app.account.id, app.auth_generation)
        && !blocked(app, req)
        && find(app, req.chat)
            .and_then(|c| {
                request(
                    app,
                    c,
                    match req.op {
                        Operation::Mute(_) => Action::Mute,
                        Operation::Pin { .. } => Action::Pin,
                        Operation::Archive(_) => Action::Archive,
                        Operation::Unread(_) | Operation::ReadForum => Action::Read,
                        Operation::Delete { .. } => Action::Delete,
                    },
                )
            })
            .is_some_and(|expected| {
                expected == req
                    || matches!(
                        (expected.op, req.op),
                        (Operation::Delete { .. }, Operation::Delete { .. })
                    )
            })
}
#[derive(Clone, Copy, Default)]
struct Swipe {
    distance: f32,
    last: f64,
    wheel: bool,
    animation_start: Option<f64>,
}
const THRESHOLD: f32 = 50.;
fn horizontal(delta: egui::Vec2) -> f32 {
    if delta.x.abs() > delta.y.abs() * 1.4 {
        (-delta.x).max(0.)
    } else {
        0.
    }
}
pub(super) fn folder_limit(app: &RAyugramApp) -> usize {
    let (key, fallback) = if app.account.premium { ("dialog_filters_limit_premium", 30) }
        else { ("dialog_filters_limit_default", 10) };
    app.store_settings.premium.as_ref().and_then(|p| p.limits.get(key)).copied()
        .filter(|value| *value >= 0).unwrap_or(fallback) as usize
}

// Window::CheckAndJumpToNearChatsFilter uses the order from
// GetDialogFilters. Never guess a neighbouring id, or wrap across the ends.
fn neighbour(app:&RAyugramApp, next:bool)->Option<i32>{
    let limit=folder_limit(app);
    let list=&app.filters;
    let index=list.iter().position(|filter|filter.id==app.active_filter_id)?;
    let changed=if next{index+1}else{index.checked_sub(1)?};
    let id=list.get(changed)?.id;
    (changed<=limit && !(app.ayu.hide_all_chats_folder&&id==0)).then_some(id)
}

#[derive(Clone,Copy,Default)]
struct FolderSwipe {
    origin:Option<egui::Pos2>,
    progress:f32,
    wheel:bool,
    at:f64,
}
fn wheel_delta(i: &egui::InputState, page: f32) -> egui::Vec2 {
    i.events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::MouseWheel {
                        unit,
                        delta,
                        modifiers,
                        ..
                    } if modifiers.is_none() => Some(
                        *delta
                            * match unit {
                                egui::MouseWheelUnit::Point => 1.,
                                egui::MouseWheelUnit::Line => 16.,
                                egui::MouseWheelUnit::Page => page,
                            },
                    ),
                    _ => None,
                })
                .fold(egui::Vec2::ZERO, |sum, delta| sum + delta)
}

fn primary_id() -> egui::Id {egui::Id::unique("quick-dialog-primary-press")}
fn middle_id() -> egui::Id {egui::Id::unique("quick-dialog-middle-press")}

pub(super) fn folder_swipe(ui:&egui::Ui,app:&RAyugramApp)->Option<i32>{
    if ui.input(|i|!i.focused||i.pointer.primary_pressed()
        || !(i.pointer.primary_down() || i.pointer.button_released(egui::PointerButton::Primary))){
        ui.data_mut(|d|d.remove::<(Request,egui::Pos2)>(primary_id()));
    }
    // Invalidate the previous press even when the original row has scrolled
    // out of the virtual list or the new press starts outside a dialog.
    if ui.input(|i| !i.focused || i.pointer.button_pressed(egui::PointerButton::Middle)
        || !(i.pointer.button_down(egui::PointerButton::Middle)||i.pointer.button_released(egui::PointerButton::Middle))) {
        ui.data_mut(|d|d.remove::<(Request,f64)>(middle_id()));
    }
    if app.show_archive||app.filters.len()<2||app.settings.dialog_swipe!=Action::Disabled{return None;}
    let id=ui.scope_id().with(("folder-swipe",app.account.id,app.auth_generation,app.active_filter_id));
    let area=ui.available_rect_before_wrap().intersect(ui.clip_rect());
    let mut gesture=ui.data(|d|d.get_temp::<FolderSwipe>(id)).unwrap_or_default();
    let allowed=ui.is_enabled()&&!egui::Popup::is_any_open(ui.ctx())&&ui.ctx().memory(|m|m.top_modal_layer().is_none());
    let over=ui.rect_contains_pointer(area)&&allowed;
    let mut done=false;
    ui.input(|i|{
        if !i.focused || !allowed {gesture=FolderSwipe::default();return;}
        let p=&i.pointer;
        if p.primary_pressed() {
            gesture=FolderSwipe{origin:p.press_origin().filter(|start|over&&area.contains(*start)),..Default::default()};
        }
        if let Some(origin)=gesture.origin && let Some(now)=p.interact_pos(){
            let d=now-origin;
            gesture.progress=if d.x.abs()>1.4*d.y.abs(){-d.x}else{0.};
            done=p.button_released(egui::PointerButton::Primary);
            if !p.primary_down()&&!done {gesture=FolderSwipe::default();}
        }else if over&&i.modifiers.is_none() {
            let delta=wheel_delta(i,area.width());
            if delta.x.abs()>delta.y.abs() && delta.x!=0. {
                if !gesture.wheel || i.time-gesture.at>0.16 {gesture=FolderSwipe::default();}
                gesture.progress-=delta.x;
                gesture.wheel=true;
                gesture.at=i.time;
            }else if gesture.wheel && i.time-gesture.at>=0.16{done=true;}
        }else{gesture=FolderSwipe::default();}
    });
    if gesture.wheel && !done {ui.ctx().request_repaint_after(std::time::Duration::from_millis(165));}
    ui.data_mut(|d|{
        if done || (gesture.origin.is_none()&&!gesture.wheel){ d.remove::<FolderSwipe>(id); }
        else{ d.insert_temp(id,gesture); }
    });
    if gesture.progress.abs()<THRESHOLD{return None;}
    let target=neighbour(app,gesture.progress>0.)?;
    done.then_some(target)
}

fn delete_id() -> egui::Id {
    egui::Id::unique("confirm-dialog-swipe-delete")
}
pub fn row(
    ui: &egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    response: &egui::Response,
    first: egui::layers::ShapeIdx,
) -> (bool, Option<Request>) {
    if response.hovered() {
        let frame = ui.ctx().cumulative_frame_nr();
        ui.data_mut(|d| {
            d.insert_temp(
                hover_id(),
                (frame, chat.id, response.rect.intersect(ui.clip_rect())),
            )
        });
    }
    let Some(req) = request(app, chat, app.settings.dialog_swipe) else {
        return (false, None);
    };
    if blocked(app, req) {
        return (false, None);
    }
    if response.hovered() {
        animation::preload(ui.ctx(), icon(Some(req.op)));
    }
    let id = response
        .id
        .with(("swipe", req.account, req.generation, req.chat));
    let mut swipe = ui.data(|d| d.get_temp::<Swipe>(id)).unwrap_or_default();
    let (origin, now_pos, down, released, hover, delta, time) = ui.input(|i| {
        (
            i.pointer.press_origin(),
            i.pointer.interact_pos(),
            i.pointer.primary_down(),
            i.pointer.button_released(egui::PointerButton::Primary),
            i.pointer.hover_pos(),
            wheel_delta(i, ui.available_width()),
            i.time,
        )
    });
    let rect = response.rect.intersect(ui.clip_rect());
    // Mouse release has to match the exact pressed chat and action. Rows are
    // virtualized, and a new inbox update can move them during the press.
    let middle_id=middle_id();
    let middle=egui::PointerButton::Middle;
    let (press,release,held)=ui.input(|i|(i.pointer.button_pressed(middle),i.pointer.button_released(middle),i.pointer.button_down(middle)));
    let allowed=ui.is_enabled() && ui.input(|i|i.focused) && !egui::Popup::is_any_open(ui.ctx()) && ui.ctx().memory(|m|m.top_modal_layer().is_none());
    let inside=allowed && hover.is_some_and(|p|rect.contains(p)) && response.contains_pointer();
    if press&&inside{
        ui.data_mut(|d|d.insert_temp(middle_id,(req,time)));
    }
    let middle_start=ui.data(|d|d.get_temp::<(Request,f64)>(middle_id));
    if middle_start.is_some_and(|(saved,_)|saved==req) && (release||!held||!allowed){ui.data_mut(|d|d.remove::<(Request,f64)>(middle_id));}
    if let Some((saved,started))=middle_start && saved==req && inside && (held||release) {
        if release {
            if matches!(req.op,Operation::Delete{..}) {
                ui.data_mut(|d|d.insert_temp(delete_id(),req));
                return (true,None);
            }
            return (true,Some(req));
        }
        let painter=ui.painter().with_clip_rect(rect);
        let p=origin.unwrap_or_else(||rect.center());
        let radius=40.*((time-started)/0.15).clamp(0.,1.) as f32;
        let bg=if matches!(req.op,Operation::Delete{..}){"attentionButtonFg"}else{"windowBgActive"};
        painter.circle_filled(p,radius,super::theme::color(bg));
        draw(&painter,egui::Rect::from_center_size(p,egui::vec2(60.,62.)),Some(req.op),time-started);
        if radius<40.{ui.ctx().request_repaint();}
        return (true,None);
    }
    if inside && ui.input(|i|i.pointer.primary_pressed()) && let Some(start)=origin {
        ui.data_mut(|d|d.insert_temp(primary_id(),(req,start)));
    }
    let active=ui.data(|d|d.get_temp::<(Request,egui::Pos2)>(primary_id()))
        .filter(|(saved,_)|*saved==req);
    if active.is_some() && (released || !allowed) {
        ui.data_mut(|d|d.remove::<(Request,egui::Pos2)>(primary_id()));
    }
    let mut fire = false;
    if let (Some((_,start)),Some(now))=(active,now_pos)
        && allowed && (down||released) {
        swipe=Swipe{
            distance:horizontal(now-start),
            last:time,
            wheel:false,
            animation_start:swipe.animation_start,
        };
        fire=released && swipe.distance>=THRESHOLD;
    } else if inside
        && delta.x.abs() > delta.y.abs()
        && delta.x != 0.
    {
        if !swipe.wheel || time - swipe.last > 0.16 {
            swipe.distance = 0.;
        }
        swipe.distance = (swipe.distance - delta.x).max(0.);
        swipe.wheel = true;
        swipe.last = time;
    } else if swipe.wheel && time - swipe.last >= 0.16 {
        fire = inside && swipe.distance >= THRESHOLD && hover.is_some_and(|p| rect.contains(p));
        swipe = Swipe::default();
    } else if !swipe.wheel && !down {
        swipe = Swipe::default();
    }
    let consume = swipe.distance > 6. || fire;
    if swipe.distance > 0. {
        let overflow = (swipe.distance - THRESHOLD).max(0.);
        let width = swipe.distance.min(THRESHOLD) + 16. * (1. + overflow / 10.).ln();
        let translation = egui::emath::TSTransform::from_translation(egui::vec2(-width, 0.));
        ui.ctx().graphics_mut(|g| {
            if let Some(list) = g.get_mut(ui.layer_id()) {
                for idx in first.0..list.next_idx().0 {
                    list.mutate_shape(egui::layers::ShapeIdx(idx), |shape| {
                        shape.transform(translation);
                        shape.clip_rect = shape.clip_rect.intersect(rect);
                    });
                }
            }
        });
        let mut band = rect;
        band.min.x = (rect.right() - width).max(rect.left());
        let p = ui.painter().with_clip_rect(band);
        let bg = if matches!(req.op, Operation::Delete { .. }) {
            "attentionButtonFg"
        } else {
            "windowBgActive"
        };
        p.rect_filled(band, 0., super::theme::color(bg));
        let ratio = swipe.distance / THRESHOLD;
        let reach = ui.ctx().animate_bool_with_time(
            id.with("quick-action-reach"),
            ratio >= 1.,
            super::power::interface_duration(ui.ctx(), 0.18),
        );
        if reach > 0. {
            p.circle_filled(
                egui::pos2(rect.right() - 30., response.rect.top() + 30.),
                width * reach,
                super::theme::color("windowSubTextFgOver"),
            );
        }
        if ratio < 0.24 {
            swipe.animation_start = None;
        } else if ratio > 0.32 {
            swipe.animation_start.get_or_insert(time);
        }
        let content = egui::Rect::from_min_size(
            egui::pos2(response.rect.right() - 60., response.rect.top()),
            egui::vec2(60., response.rect.height()),
        );
        draw(
            &p,
            content,
            Some(req.op),
            swipe.animation_start.map_or(-1., |start| time - start),
        );
    }
    if swipe.wheel {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(165));
    }
    if released && !swipe.wheel {
        swipe = Swipe::default();
    }
    ui.data_mut(|d| {
        if swipe.distance > 0. {
            d.insert_temp(id, swipe);
        } else {
            d.remove::<Swipe>(id);
        }
    });
    if fire && matches!(req.op, Operation::Delete { .. }) {
        ui.data_mut(|d| d.insert_temp(delete_id(), req));
        return (true, None);
    }
    (consume, fire.then_some(req))
}
fn hover_id() -> egui::Id {
    egui::Id::unique("quick-dialog-hover")
}
pub fn hovered(ctx: &egui::Context) -> Option<i64> {
    let (frame, id, rect) = ctx.data(|d| d.get_temp::<(u64, i64, egui::Rect)>(hover_id()))?;
    (ctx.cumulative_frame_nr().saturating_sub(frame) <= 1
        && ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| rect.contains(p))))
    .then_some(id)
}
pub fn shortcut(app: &mut RAyugramApp, chat: i64, action: Action) -> bool {
    if !matches!(action, Action::Read | Action::Archive) {
        return false;
    }
    let Some(req) = find(app, chat).and_then(|c| request(app, c, action)) else {
        return false;
    };
    if !valid(app, req) {
        return false;
    }
    dispatch(app, req);
    true
}
pub fn confirmation(ui: &egui::Ui, app: &RAyugramApp) -> Option<Request> {
    let mut req = ui.data(|d| d.get_temp::<Request>(delete_id()))?;
    if !valid(app, req) {
        ui.data_mut(|d| d.remove::<Request>(delete_id()));
        return None;
    }
    let chat = find(app, req.chat)?;
    let mut accepted = false;
    let Operation::Delete { mut revoke } = req.op else {
        return None;
    };
    let name = if app.ayu.streamer_mode {
        "этим чатом"
    } else {
        chat.title.as_str()
    };
    let modal = egui::Modal::new(delete_id().with("box")).show(ui.ctx(), |ui| {
        let leave = chat.kind != ChatKind::Private;
        ui.heading(if leave {
            "Покинуть чат?"
        } else {
            "Удалить чат?"
        });
        ui.label(if leave {
            format!("Покинуть «{name}»?")
        } else {
            format!("Удалить переписку с «{name}»?")
        });
        if !leave && !chat.bot && chat.id != 777000 {
            ui.checkbox(&mut revoke, "Удалить также у собеседника");
        }
        ui.horizontal(|ui| {
            if ui.button("Отмена").clicked() {
                ui.close();
            }
            if ui
                .button(if leave {
                    "Покинуть"
                } else {
                    "Удалить"
                })
                .clicked()
            {
                accepted = true;
                ui.close();
            }
        });
    });
    req.op = Operation::Delete { revoke };
    ui.data_mut(|d| {
        if modal.should_close() {
            d.remove::<Request>(delete_id());
        } else {
            d.insert_temp(delete_id(), req);
        }
    });
    accepted.then_some(req)
}
pub fn dispatch(app: &mut RAyugramApp, req: Request) {
    if valid(app, req) {
        app.dialog_quick_pending.insert(req.chat, req);
        app.send(Command::DialogQuick(req));
    }
}
pub fn completed(app: &mut RAyugramApp, req: Request, result: Result<(), String>) {
    if !req.current(app.account.id, app.auth_generation)
        || app.dialog_quick_pending.get(&req.chat) != Some(&req)
    {
        return;
    }
    app.dialog_quick_pending.remove(&req.chat);
    if let Err(e) = result {
        app.voice_error(e);
        app.send(Command::RefreshDialog(req.chat));
        return;
    }
    if matches!(req.op, Operation::Delete { .. }) {
        if app.selected_chat == Some(req.chat) {
            app.close_chat();
        }
        app.chats.retain(|c| c.id != req.chat);
        app.archived_chats.retain(|c| c.id != req.chat);
        app.filter_dialogs.remove(&req.chat);
        app.histories.remove(&req.chat);
        app.drafts.remove(&req.chat);
    }
    if matches!(req.op, Operation::ReadForum) {
        // Re-fetch individual read positions after confirmation. A new post
        // could already have arrived while ReadDiscussion was in flight.
        app.forum_previews.remove(&req.chat);
    }
    app.filter_dirty = true;
    if matches!(req.op, Operation::Pin { .. } | Operation::Delete { .. }) {
        app.refresh_chats();
    }
    if !matches!(req.op, Operation::Delete { .. }) {
        app.send(Command::RefreshDialog(req.chat));
    }
    app.status_notice = Some((label(req.op).into(), std::time::Instant::now()));
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dialog(id: i64) -> FilterDialog {
        FilterDialog {
            chat_id: id,
            class: PeerClass::NonContact,
            folder_id: Some(0),
            muted: false,
            silent_posts: None,
            mute_until: None,
            tone: None,
            timer_access: Default::default(),
            history_ttl: 0,
            admin_access: Default::default(),
            channel_menu: None,
            private_attachments:Default::default(),
            can_post_messages: false,
            notification_exception:true,
            notification_reply:Default::default(),
            no_forwards: false,
            channel_pts: None,
            read_inbox_max_id: 0,
            unread_count: 0,
            forum_badge: None,
            unread_mark: false,
            unread_mentions_count: 0,
            fake_unread_while_opened: false,
        }
    }
    #[test]
    fn quick_dialog_roles_follow_actual_folder_and_peer_state() {
        let mut chat = crate::ui::chats::tests::private_chat(9);
        let mut d = dialog(9);
        assert_eq!(
            resolve(Action::Pin, &chat, &d, 4, true, false),
            Some(Operation::Pin {
                folder: 4,
                value: false
            })
        );
        assert_eq!(
            resolve(Action::Mute, &chat, &d, 0, false, true),
            Some(Operation::Mute(false))
        );
        assert_eq!(
            resolve(Action::Read, &chat, &d, 0, false, false),
            Some(Operation::Unread(true))
        );
        d.unread_mark = true;
        assert_eq!(
            resolve(Action::Read, &chat, &d, 0, false, false),
            Some(Operation::Unread(false))
        );
        chat.forum = true;
        assert_eq!(
            resolve(Action::Read, &chat, &d, 0, false, false),
            Some(Operation::ReadForum)
        );
        d.unread_mark = false;
        assert_eq!(resolve(Action::Read, &chat, &d, 0, false, false), None);
        chat.kind = ChatKind::Saved;
        assert_eq!(resolve(Action::Archive, &chat, &d, 0, false, false), None);
        d.folder_id = Some(1);
        assert_eq!(
            resolve(Action::Archive, &chat, &d, 0, false, false),
            Some(Operation::Archive(false))
        );
    }
    #[test]
    fn folder_gestures_follow_visible_order_limits_and_edges(){
        let ctx=egui::Context::default();
        let mut app=RAyugramApp::isolated(&ctx);
        app.filters=[0,37,5,63].into_iter().map(|id|{
            let mut f=crate::telegram::filters::ChatFilter::default_filter();
            f.id=id;f
        }).collect();
        app.active_filter_id=37;
        assert_eq!(neighbour(&app,false),Some(0));
        assert_eq!(neighbour(&app,true),Some(5));
        app.ayu.hide_all_chats_folder=true;
        assert_eq!(neighbour(&app,false),None);
        app.active_filter_id=63;
        assert_eq!(neighbour(&app,true),None);
        app.ayu.hide_all_chats_folder=false;
        app.active_filter_id=37;
        let frame=|x:f32,pressed:Option<bool>|{
            let pos=egui::pos2(x,35.);
            let mut events=vec![egui::Event::PointerMoved(pos)];
            if let Some(pressed)=pressed{events.push(egui::Event::PointerButton{
                pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE,
            });}
            let mut value=None;
            let mut out=ctx.run_ui(egui::RawInput{events, ..Default::default()},|ui|{value=folder_swipe(ui,&app);});
            out.textures_delta.clear();
            value
        };
        frame(185.,None);frame(185.,Some(true));frame(76.,None);
        assert_eq!(frame(76.,Some(false)),Some(5));
        frame(83.,Some(true));assert_eq!(frame(219.,Some(false)),Some(0));
        frame(205.,Some(true));assert_eq!(frame(185.,Some(false)),None);
    }
    #[test]
    fn middle_click_rechecks_pressed_peer_and_never_deletes_immediately(){
        let ctx=egui::Context::default();
        let mut app=RAyugramApp::isolated(&ctx);
        app.account.id=14;
        app.auth_generation=2;
        for id in [3,9]{
            app.chats.push(crate::ui::chats::tests::private_chat(id));
            app.filter_dialogs.insert(id,dialog(id));
        }
        let mut frame=|pressed:Option<bool>,chat:usize,choice:Action|{
            app.settings.dialog_swipe=choice;
            let pos=egui::pos2(130.,32.);
            let mut events=vec![egui::Event::PointerMoved(pos)];
            if let Some(pressed)=pressed{events.push(egui::Event::PointerButton{
                pos,button:egui::PointerButton::Middle,pressed,modifiers:egui::Modifiers::NONE,
            });}
            let mut result=None;
            let mut out=ctx.run_ui(egui::RawInput{events,..Default::default()},|ui|{
                let (_,r)=ui.allocate_exact_size(egui::vec2(280.,62.),egui::Sense::click());
                result=row(ui,&app,&app.chats[chat],&r,paint_start(ui)).1;
            });
            out.textures_delta.clear();
            result
        };
        frame(None,0,Action::Read);
        assert!(frame(Some(true),0,Action::Read).is_none());
        assert!(frame(Some(false),1,Action::Read).is_none());
        frame(Some(true),0,Action::Read);
        assert_eq!(frame(Some(false),0,Action::Read).unwrap().chat,3);
        frame(Some(true),0,Action::Delete);
        assert!(frame(Some(false),0,Action::Delete).is_none());
        assert_eq!(ctx.data(|data|data.get_temp::<Request>(delete_id())).unwrap().chat,3);
    }
    #[test]
    fn quick_dialog_swipe_confirms_delete_and_rejects_stale_session() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.account.id = 88;
        app.auth_generation = 4;
        app.settings.dialog_swipe = Action::Delete;
        app.chats.push(crate::ui::chats::tests::private_chat(9));
        app.filter_dialogs.insert(9, dialog(9));
        let start = egui::pos2(160., 27.);
        let end = egui::pos2(74., 27.);
        for (pos, button) in [
            (start, None),
            (start, Some(true)),
            (end, None),
            (end, Some(false)),
        ] {
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if let Some(pressed) = button {
                events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(300., 200.),
                )),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let (_, r) = ui.allocate_exact_size(egui::vec2(280., 62.), egui::Sense::click());
                let (_, req) = row(ui, &app, &app.chats[0], &r, paint_start(ui));
                assert!(req.is_none());
            });
            output.textures_delta.clear();
        }
        let req = ctx
            .data(|d| d.get_temp::<Request>(delete_id()))
            .expect("swipe opened confirmation");
        assert!(app.dialog_quick_pending.is_empty());
        app.auth_generation += 1;
        dispatch(&mut app, req);
        assert!(app.dialog_quick_pending.is_empty());
        assert_eq!(horizontal(egui::vec2(-61., 100.)), 0.);
        assert_eq!(horizontal(egui::vec2(80., 0.)), 0.);
    }
}
