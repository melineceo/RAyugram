mod picker;
mod packs;
use crate::telegram::group_admin::appearance::packs::Kind as PackKind;
use super::{Action, Reason, Settings, divider, footer, group_request, visibility::space};
use crate::{
    app::RAyugramApp,
    telegram::{
        group_admin::{
            Request as Edit,
            appearance::{Data, EmojiKind, Page, Request, Style},
        },
        name_color::Tab,
    },
    ui::{
        appearance, assets,
        channel_tools::resource,
        chats,
        name_color::{self, is_dark, rgb},
        paint_icon, peer_info, scroll,
        theme::{color, semibold},
    },
};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Vec2, vec2};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct State {
    data: Option<Arc<Data>>,
    draft: Style,
    picker: Option<picker::Picker>,
    pack: Option<packs::Picker>,
}

impl State {
    pub(super) fn refresh_level(&mut self, level: i32) {
        if let Some(data) = &mut self.data {
            Arc::make_mut(data).level = level;
        }
    }

    pub(super) fn receive(&mut self, page: &Page) {
        match page {
            Page::Loaded(data) => {
                self.draft = data.style;
                self.data = Some(Arc::new(data.clone()));
            }
            Page::Emojis {
                kind,
                items,
                restricted,
            } => {
                if let Some(picker) = self.picker.as_mut().filter(|p| p.kind == *kind) {
                    picker.items = Some(items.clone());
                    picker.restricted.clone_from(restricted);
                }
            }
            Page::SavedPack { kind: PackKind::Emoji, pack } => {
                if let Some(data) = &mut self.data {
                    Arc::make_mut(data).pack.clone_from(pack);
                }
                self.pack = None;
            }
            _ => {}
        }
    }

    pub(super) fn close_layer(&mut self) -> bool {
        self.picker.take().is_some() || self.pack.take().is_some_and(|p|p.is_emoji())
    }

    pub(super) fn stickers(&mut self) {
        self.pack=Some(packs::Picker::new(PackKind::Stickers));
    }
}

fn dispatch(request: Request) -> Action {
    group_request(Edit::Appearance(request))
}

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    panel: &mut Settings,
    height: f32,
) -> Option<Action> {
    ui.spacing_mut().item_spacing.y = 0.;
    let state = &mut panel.group.appearance_editor;
    let pending = panel.pending.is_some();
    let error = panel.error.as_deref();
    let mut visible = Vec::new();
    let action = if let Some(picker) = &mut state.pack {
        let locked=state.data.as_ref().and_then(|d|d.lock(d.pack_level));
        match picker.show(ui,app,pending,error,height,locked){
            packs::Outcome::Cancel if !picker.is_emoji()=>Some(Action::GroupBack),
            packs::Outcome::Cancel=>{
                state.pack=None;
                panel.error=None;
                None
            }
            packs::Outcome::Dispatch(action)=>Some(action),
            packs::Outcome::Stay=>None,
        }
    } else if name_color::color_heading(ui, "Оформление") && !pending {
        Some(Action::GroupBack)
    } else if let Some(data) = state.data.clone() {
        let mut action = None;
        let blocked = pending && state.picker.is_none();
        let area=scroll::vertical(ui,("peer-appearance",panel.chat),false)
            .auto_shrink([false,true]).max_height((height-136.).max(60.)).show(ui,|ui|{
            if blocked{ui.disable();}
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            if panel.broadcast {
                let mut sample=data.catalog.current_name.clone();
                if state.draft.name!=data.style.name {sample=Default::default();}
                sample.color=state.draft.name;
                sample.background_emoji=state.draft.name_emoji;
                let colors=name_color::name_palette(&data.catalog,&sample);
                channel_name_preview(ui,app,panel.chat,&data,state.draft,&colors,&mut visible);
                let current=sample.color.or_else(||sample.gift.is_none().then_some(data.catalog.default_name));
                if let Some(id)=name_color::color_grid(ui,&data.catalog,Tab::Name,current) {
                    if sample.gift.is_some() {state.draft.name_emoji=None;}
                    if current!=Some(id){state.draft.name=Some(id);}
                }
                about(ui,"В этот цвет будет окрашено название канала, а также опубликованные каналом ссылки и цитаты его публикаций в ответах.",false);
                if sample.gift.is_none(){
                    ui.add_space(6.);
                    if let Some(row)=emoji_row(ui,app,"Фоновый эмодзи",state.draft.name_emoji,
                        data.lock(data.name_icon_level),colors[0],resource!("settings/premium/features/feature_color_names"),&mut visible){
                        action=Some(state.open_picker(EmojiKind::Name,row,colors[0]));
                    }
                    ui.add_space(6.);
                    about(ui,"Вы можете выбрать фоновый эмодзи для ответов на Ваши публикации.",false);
                }
                if wallpaper_row(ui,&data,true){action=Some(Action::AppearanceWallpaper);}
                ui.add_space(6.);
            }
            let members=panel.changes.as_ref().and_then(|(_,draft)|draft.group.as_ref()?.members);
            if preview(ui,app,panel.chat,&data,state.draft,members,panel.broadcast,&mut visible){
                action=Some(Action::Vote);
            }
            if let Some(id)=name_color::color_grid(ui,&data.catalog,Tab::Profile,state.draft.profile){
                state.draft.profile=Some(id);
            }
            let ink=data.catalog.profile.iter().find(|v|Some(v.id)==state.draft.profile)
                .and_then(|v|name_color::swatch_colors(v,true).first().copied()).unwrap_or_else(||color("windowActiveTextFg"));
            if let Some(row)=emoji_row(ui,app,"Фоновый эмодзи",state.draft.profile_emoji,
                data.lock(data.profile_icon_level),ink,resource!("settings/premium/features/feature_color_names"),&mut visible) {
                action=Some(state.open_picker(EmojiKind::Profile,row,ink));
            }
            ui.add_space(6.);
            if state.draft.profile.is_some() {
                let (r,h)=ui.allocate_exact_size(vec2(ui.available_width(),38.),Sense::click());
                if h.hovered(){ui.painter().rect_filled(r,0.,color("windowBgOver"));}
                ui.painter().text(r.left_center()+vec2(22.,0.),Align2::LEFT_CENTER,"Сбросить цвет профиля",FontId::proportional(14.),color("lightButtonFg"));
                if h.on_hover_cursor(egui::CursorIcon::PointingHand).clicked(){
                    state.draft.profile=None;
                    state.draft.profile_emoji=None;
                }
                ui.add_space(6.);
            }
            about(ui,if panel.broadcast{"Вы можете выбрать цвет и фоновый эмодзи для профиля канала."}
                else{"Вы можете выбрать цвет и фоновый эмодзи для профиля группы."},true);
            ui.add_space(6.);
            let (status_title,status_hint)=if panel.broadcast{
                ("Эмодзи-статус канала","Вы можете выбрать статус, который будет отображаться рядом с названием канала.")
            }else{("Эмодзи-статус группы","Вы можете выбрать статус, который будет отображаться рядом с названием группы.")};
            let tint=Color32::from_rgb(0x5a,0x99,0xff).lerp_to_gamma(Color32::from_rgb(0x45,0xb9,0xf3),0.5);
            if let Some(row)=emoji_row(ui,app,status_title,state.draft.status.map(|(v,_)|v.document),
                data.lock(data.status_level),tint,resource!("settings/premium/features/feature_status"),&mut visible){
                action=Some(state.open_picker(EmojiKind::Status,row,tint));
            }
            ui.add_space(6.);
            about(ui,status_hint,false);
            if !panel.broadcast {
                if wallpaper_row(ui,&data,false){action=Some(Action::AppearanceWallpaper);}
                ui.add_space(6.);
                if appearance_row(ui,"Набор эмодзи группы",data.pack.as_ref().map_or("",|pack|&pack.title),
                    data.lock(data.pack_level),resource!("settings/premium/features/feature_emoji_pack")).clicked(){
                    state.pack=Some(packs::Picker::new(PackKind::Emoji));
                    action=Some(dispatch(Request::Packs(PackKind::Emoji)));
                }
                ui.add_space(6.);
                about(ui,"Вы можете выбрать набор эмодзи, который будет доступен всем участникам в этой группе.",false);
            }
            if state.picker.is_none() {status(ui,false,error);}
        });
        scroll::overlay(ui, &area, scroll::Kind::Dialogs);
        if name_color::apply_style(ui, "Применить стиль", false, !blocked) && !pending
        {
            action = if data.style == state.draft {
                Some(Action::GroupBack)
            } else if let Some(reason) = required_boost(&data, state.draft, panel.broadcast) {
                Some(Action::AskBoost(reason))
            } else {
                Some(dispatch(Request::Save {
                    before: data.style,
                    after: state.draft,
                }))
            };
        }
        action
    } else {
        status(ui, pending, error);
        error.and_then(|_| footer(ui, "Повторить", !pending).then(|| dispatch(Request::Load)))
    };
    visible.sort_unstable();
    visible.dedup();
    app.emoji_panel.media.include_dialog_emoji(visible);
    for command in std::mem::take(&mut app.emoji_panel.media.commands) {
        app.send(command);
    }
    action
}

impl Data {
    fn lock(&self, level: i32) -> Option<i32> {
        (self.level < level).then_some(level)
    }
}

fn about(ui: &mut egui::Ui, text: &str, profile: bool) {
    let fg = color("windowSubTextFg");
    let text = ui.painter().layout(
        text.to_owned(),
        FontId::proportional(13.),
        fg,
        (ui.available_width() - 44.).max(1.),
    );
    let h = text.size().y + if profile { 24. } else { 19. };
    let r = space(ui, h);
    appearance::paint_divider(ui, r);
    ui.painter_at(r)
        .galley(r.min + vec2(22., if profile { 10. } else { 8. }), text, fg);
}

fn required_boost(data: &Data, draft: Style, channel: bool) -> Option<Reason> {
    if draft.status.is_some() && draft.status != data.style.status && data.level < data.status_level {
        return Some(Reason::Status(data.status_level));
    }
    let mut required = 0;
    for (id, previous, colors) in [
        (draft.profile, data.style.profile, &data.catalog.profile),
        (draft.name, data.style.name, &data.catalog.name),
    ] {
        if id != previous
            && let Some(option) = colors.iter().find(|color| Some(color.id) == id)
        {
            required = required.max(if channel {
                option.channel_level
            } else {
                option.group_level
            });
        }
    }
    if draft.profile_emoji.is_some() && draft.profile_emoji != data.style.profile_emoji {
        required = required.max(data.profile_icon_level);
    }
    if draft.name_emoji.is_some() && draft.name_emoji != data.style.name_emoji {
        required = required.max(data.name_icon_level);
    }
    (data.level < required).then_some(Reason::Color(required))
}

fn wallpaper_row(ui: &mut egui::Ui, data: &Data, channel: bool) -> bool {
    ui.add_space(6.);
    let button = appearance_row(
        ui,
        if channel {
            "Обои в канале"
        } else {
            "Обои в группе"
        },
        "",
        data.lock(data.wallpaper_level),
        resource!("settings/premium/features/feature_wallpaper"),
    );
    ui.add_space(6.);
    about(
        ui,
        if channel {
            "Вы можете установить в канале обои, которые будут видны всем, кто его читает."
        } else {
            "Вы можете установить в группе обои, которые будут видны всем её участникам."
        },
        false,
    );
    button.clicked()
}

fn channel_name_preview(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: i64,
    data: &Data,
    draft: Style,
    colors: &[Color32],
    visible: &mut Vec<i64>,
) {
    let ink = colors[0];
    let width = (ui.available_width() - 99.).max(1.);
    let fg = color("historyTextInFg");
    let message = ui.painter().layout(
        "Выбранным цветом выделяются название канала и ответы на публикации.".into(),
        FontId::proportional(13.),
        fg,
        width,
    );
    let rect = space(ui, (94. + message.size().y).max(130.));
    if !ui.is_rect_visible(rect) {
        return;
    }
    let b = Rect::from_min_max(rect.min + vec2(56., 8.), rect.max - vec2(21., 8.));
    appearance::paint_wallpaper(ui, &app.appearance, &app.assets.background, rect, 0.);
    super::super::invite::avatar(
        ui,
        app,
        Rect::from_center_size(b.left_bottom() + vec2(-26., -16.), Vec2::splat(32.)),
        &data.catalog.name_preview,
        chat,
    );
    let p = ui.painter_at(rect);
    let settings = crate::ui::bubble::AyuBubbleSettings::new(
        app.ayu.message_bubble_radius as u8,
        app.ayu.wide_multiplier as f32,
        app.ayu.remove_message_tail,
    );
    chats::paint_preview_bubble(&p, b, app, settings);
    let (title, _) = appearance::elided_text(
        ui,
        app.display_text(&data.catalog.name_preview),
        semibold(13.),
        ink,
        width - 14.,
    );
    p.text(
        b.min + vec2(11., 17.),
        Align2::LEFT_CENTER,
        &title,
        semibold(13.),
        ink,
    );
    let q = Rect::from_min_size(b.min + vec2(11., 28.), vec2(width, 40.));
    let qp = p.with_clip_rect(q);
    let icon = draft.name_emoji.filter(|_| !app.ayu.streamer_mode);
    if let Some(id) = icon {
        visible.push(id);
    }
    chats::paint_quote_style(&qp, app, q, ink, false, colors, icon);
    qp.text(
        q.min + vec2(10., 11.),
        Align2::LEFT_CENTER,
        title,
        semibold(13.),
        ink,
    );
    qp.text(
        q.min + vec2(10., 29.),
        Align2::LEFT_CENTER,
        "Публикация в канале",
        FontId::proportional(13.),
        fg,
    );
    p.galley(b.min + vec2(11., 71.), message, fg);
    p.text(
        b.max - vec2(9., 10.),
        Align2::RIGHT_CENTER,
        chrono::Local::now().format("%-H:%M").to_string(),
        FontId::proportional(12.),
        color("msgInDateFg"),
    );
}

fn preview(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: i64,
    data: &Data,
    draft: Style,
    members: Option<i32>,
    broadcast: bool,
    visible: &mut Vec<i64>,
) -> bool {
    let r = space(ui, 184.);
    let palette = data
        .catalog
        .profile
        .iter()
        .find(|c| Some(c.id) == draft.profile)
        .map(|c| c.background(is_dark()))
        .unwrap_or_default();
    let edge = palette.get(1).or_else(|| palette.first()).copied().map(rgb);
    if ui.is_rect_visible(r) {
        let mut preview = ui.new_child(egui::UiBuilder::new().max_rect(r));
        preview.shrink_clip_rect(r);
        let ui = &mut preview;
        let center = r.center_top() + vec2(0., 64.);
        if let Some(edge) = edge {
            peer_info::gradient(ui, r, rgb(palette[0]), edge);
        } else {
            ui.painter().rect_filled(r, 0., color("boxDividerBg"));
        }
        if let Some(id) = draft.profile_emoji.filter(|_| !app.ayu.streamer_mode) {
            visible.push(id);
            if let Some(art) = app.emoji_panel.media.background_frame(id) {
                for (delta, side) in peer_info::cover_pattern_points() {
                    let opacity = (1. - delta.length() / 160.).max(0.)
                        * (1. - ((delta.y - 48.) / 56.).clamp(0., 1.));
                    paint_icon(
                        ui.painter(),
                        art,
                        Rect::from_center_size(center + delta, Vec2::splat(side)),
                        Color32::from_black_alpha(65).gamma_multiply(0.5 * opacity),
                    );
                }
            }
        }
        let photo = Rect::from_center_size(center, Vec2::splat(80.));
        super::super::invite::avatar(ui, app, photo, &data.catalog.name_preview, chat);
        if !app.ayu.disable_stories && !app.ayu.streamer_mode {
            peer_info::profile_outline(
                ui,
                photo,
                crate::media::stories::StoryCounts {
                    total: 1,
                    unread: 1,
                    live: false,
                },
                edge,
            );
        }
        let fg = if edge.is_some() {
            Color32::WHITE
        } else {
            color("windowBoldFg")
        };
        let sub = if edge.is_some() {
            Color32::from_white_alpha(205)
        } else {
            color("windowSubTextFg")
        };
        let show_status = !app.ayu.streamer_mode && !app.ayu.hide_premium_statuses;
        let extra = if show_status { 22. } else { 0. };
        let (title, width) = appearance::elided_text(
            ui,
            app.display_text(&data.catalog.name_preview),
            semibold(14.),
            fg,
            r.width() - 34. - extra,
        );
        let name = center + vec2(-(width + extra) / 2., 60.);
        ui.painter()
            .text(name, Align2::LEFT_CENTER, title, semibold(14.), fg);
        if show_status {
            let art = Rect::from_center_size(name + vec2(width + 12., 0.), Vec2::splat(20.));
            let tint = if edge.is_some() {
                fg
            } else {
                color("profileVerifiedCheckBg")
            };
            if let Some((status, _)) = draft.status {
                emoji(ui, app, status.document, art, tint, visible);
            } else {
                let star = assets::load_adaptive_mask(
                    ui.ctx(),
                    "cover-premium",
                    resource!("profile_premium"),
                );
                paint_icon(ui.painter(), &star, art.shrink(1.), tint);
            }
        }
        if let Some(count) = members {
            ui.painter().text(
                center + vec2(0., 80.),
                Align2::CENTER_CENTER,
                count_text(
                    count,
                    if broadcast {
                        ["подписчик", "подписчика", "подписчиков"]
                    } else {
                        ["участник", "участника", "участников"]
                    },
                ),
                FontId::proportional(13.),
                sub,
            );
        }
    }
    if broadcast {
        return false;
    }
    let row = space(ui, 27.);
    let p = ui.painter_at(row);
    p.rect_filled(
        row,
        0.,
        palette
            .first()
            .copied()
            .map(rgb)
            .unwrap_or_else(|| color("boxDividerBg")),
    );
    p.rect_filled(row, 0., color("shadowFg"));
    let fg = if edge.is_some() {
        Color32::from_white_alpha(205)
    } else {
        color("windowSubTextFg")
    };
    let link = if edge.is_some() {
        Color32::WHITE
    } else {
        color("windowActiveTextFg")
    };
    let font = FontId::proportional(13.);
    let before = p.layout_no_wrap(
        format!(
            "У группы {}. ",
            votes_text(data.votes.unwrap_or(data.level))
        ),
        font.clone(),
        fg,
    );
    let after = p.layout_no_wrap("Подробнее о голосах".into(), font, link);
    let left = row.center()
        - vec2(
            (before.size().x + after.size().x) * 0.5,
            before.size().y * 0.5,
        );
    let rect = Rect::from_min_size(left + vec2(before.size().x, 0.), after.size());
    p.galley(left, before, fg);
    p.galley(rect.min, after, link);
    let h = ui
        .interact(rect, ui.scope_id().with("show-boosts"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if h.hovered() {
        p.hline(rect.x_range(), rect.bottom(), (1., link));
    }
    h.clicked()
}



pub(in crate::ui) fn level_badge(ui: &egui::Ui, at: egui::Pos2, right: f32, level: i32) {
    let fg = color("premiumButtonFg");
    for text in [format!("Уровень {level}"), level.to_string()] {
        let label = ui.painter().layout_no_wrap(text, semibold(11.), fg);
        let width = label.size().x + 30.;
        if at.x + width + 8. >= right {
            continue;
        }
        let r = Rect::from_min_size(at - vec2(0., 9.), vec2(width, 18.));
        let p = ui.painter();
        let gradient = crate::ui::settings_store::artwork::premium_gradient;
        super::super::boost::gradient_stops(p, r, 9., gradient);
        let lock =
            assets::load_adaptive_mask(ui.ctx(), "color-level-lock", resource!("chat/mini_lock"));
        paint_icon(
            p,
            &lock,
            Rect::from_center_size(at + vec2(13., 0.), Vec2::splat(12.)),
            fg,
        );
        p.galley(at + vec2(22., -label.size().y / 2.), label, fg);
        break;
    }
}

fn appearance_row(
    ui: &mut egui::Ui,
    title: &'static str,
    value: &str,
    badge: Option<i32>,
    masks: [&'static [u8]; 3],
) -> egui::Response {
    let (row, h) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::click());
    let h = h.on_hover_cursor(egui::CursorIcon::PointingHand);
    if !ui.is_rect_visible(row) {
        return h;
    }
    if h.hovered() {
        ui.painter().rect_filled(row, 0., color("windowBgOver"));
    }
    let fg = color(if h.hovered() {
        "lightButtonFgOver"
    } else {
        "lightButtonFg"
    });
    let mask = assets::load_adaptive_mask(ui.ctx(), title, masks);
    paint_icon(
        ui.painter(),
        &mask,
        Rect::from_center_size(row.left_center() + vec2(32., 0.), Vec2::splat(24.)),
        fg,
    );
    let name = ui.painter().text(
        row.left_center() + vec2(60., 0.),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(14.),
        fg,
    );
    let (value, width) = appearance::elided_text(
        ui,
        value,
        FontId::proportional(13.),
        color("windowActiveTextFg"),
        (row.right() - name.right() - 36.).max(0.),
    );
    if let Some(level) = badge {
        level_badge(
            ui,
            name.right_center() + vec2(8., 0.),
            row.right() - 22. - width.max(20.),
            level,
        );
    }
    ui.painter().text(
        row.right_center() - vec2(22., 0.),
        Align2::RIGHT_CENTER,
        value,
        FontId::proportional(13.),
        color("windowActiveTextFg"),
    );
    h
}

fn emoji_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    title: &'static str,
    id: Option<i64>,
    badge: Option<i32>,
    tint: Color32,
    masks: [&'static [u8]; 3],
    visible: &mut Vec<i64>,
) -> Option<Rect> {
    let response = appearance_row(
        ui,
        title,
        if id.is_some() { "" } else { "Нет" },
        badge,
        masks,
    );
    if let Some(id) = id.filter(|_| !app.ayu.streamer_mode) {
        emoji(
            ui,
            app,
            id,
            Rect::from_center_size(
                response.rect.right_center() - vec2(32., 0.),
                Vec2::splat(20.),
            ),
            tint,
            visible,
        );
    }
    response.clicked().then_some(response.rect)
}

fn emoji(
    ui: &egui::Ui,
    app: &RAyugramApp,
    id: i64,
    rect: Rect,
    tint: Color32,
    visible: &mut Vec<i64>,
) {
    if ui.is_rect_visible(rect) {
        if !visible.contains(&id) {
            visible.push(id);
        }
        app.emoji_panel.media.paint_inline_preview(
            ui,
            id,
            rect,
            crate::ui::power::effective(ui.ctx()).emoji_panel,
            tint,
        );
    }
}

fn inset<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(22, 9))
        .show(ui, add)
        .inner
}

fn status(ui: &mut egui::Ui, pending: bool, error: Option<&str>) {
    if pending {
        ui.vertical_centered(|ui| {
            ui.spinner();
        });
    }
    if let Some(error) = error {
        inset(ui, |ui| {
            ui.colored_label(color("attentionButtonFg"), error);
        });
    }
}

fn count_text(count: i32, words: [&str; 3]) -> String {
    let word = match (count.rem_euclid(10), count.rem_euclid(100)) {
        (1, n) if n != 11 => words[0],
        (2..=4, n) if !(12..=14).contains(&n) => words[1],
        _ => words[2],
    };
    format!("{count} {word}")
}

fn votes_text(count: i32) -> String {
    count_text(count, ["голос", "голоса", "голосов"])
}
