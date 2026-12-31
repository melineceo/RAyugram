//! EditDiscussionLinkBox is a narrow PeerListBox. The group form and
//! confirmation replace the picker but retain its query and scroll position.
use super::{Action, Art, Editor, Request, Settings, editor, visibility};
use crate::{
    app::RAyugramApp,
    telegram::{
        channel_settings::{
            Manage,
            discussion::{Group, Page, Request as Select},
        },
        settings_profile::photo::Upload,
        settings_security::labels::tr,
    },
    ui::{
        appearance::divider_text,
        assets,
        channel_tools::{self, admins, resource},
        chats::ellipsize,
        paint_icon,
        theme::{color, semibold},
    },
};
use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Rect, Sense, TextFormat, text::LayoutJob, vec2,
};
use grammers_session::types::PeerKind;

struct Creation {
    editor: Editor,
    title: String,
    about: String,
    photo: Option<Upload>,
}

#[derive(Default)]
pub(super) struct State {
    groups: Option<Vec<Group>>,
    create: Option<Box<Creation>>,
    confirm: Option<Group>,
    query: String,
    selected: Option<usize>,
    focus: bool,
    reset: bool,
}

impl State {
    pub(super) fn creating(&self) -> bool {
        self.create.is_some()
    }
    pub(super) fn overlay(&mut self, root: &egui::Ui, app: &mut RAyugramApp) -> bool {
        self.create
            .as_mut()
            .is_some_and(|form| form.editor.overlay(root, app, &mut form.photo))
    }
    pub(super) fn back(&mut self) -> bool {
        if self.confirm.take().is_some() || self.create.take().is_some() {
            self.focus = true;
            return true;
        }
        false
    }
}

pub(super) fn load() -> Action {
    Action::Request(Request::Discussion(Select::Groups))
}

fn forum_message() -> &'static str {
    tr(
        "lng_forum_topics_no_discussion",
        "Темы недоступны в группе обсуждения канала.",
    )
}
pub(super) fn forum_error() -> Action {
    Action::Notice(forum_message().into())
}

pub(in crate::ui::channel_settings) fn loaded(panel: &mut Settings, response: &Page) {
    if panel.group.screen != super::Screen::Discussion {
        return;
    }
    let state = &mut panel.group.discussion;
    match response {
        Page::Groups(groups) => {
            state.groups = Some(groups.clone());
            state.focus = true;
        }
        Page::Confirm(next) if next.forum => panel.error = Some(forum_message().into()),
        Page::Confirm(next) => state.confirm = Some(next.clone()),
        Page::Selected(next, warning) => {
            if let Some((_, draft)) = &mut panel.changes {
                draft.discussion = Some(next.clone());
            }
            panel.group = Default::default();
            panel.group_snapshot = None;
            panel.error = warning.clone();
        }
    }
}

fn text(job: &mut LayoutJob, s: &str, small: bool, strong: bool) {
    let size = if small { 13. } else { 14. };
    job.append(
        s,
        0.,
        TextFormat {
            font_id: if strong {
                semibold(size)
            } else {
                FontId::proportional(size)
            },
            color: color(if small { "windowSubTextFg" } else { "windowFg" }),
            line_height: Some(if small { 18. } else { 22. }),
            ..Default::default()
        },
    );
}

// Only parse Telegram's template. Names may contain asterisks and braces.
pub(in crate::ui::channel_settings) fn marked(template: &str, group: &str, channel: &str, small: bool) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (index, fragment) in template.split("**").enumerate() {
        let mut rest = fragment;
        while let Some(pos) = rest.find('{') {
            text(&mut job, &rest[..pos], small, index % 2 == 1);
            rest = &rest[pos + 1..];
            if let Some(tail) = rest.strip_prefix("group}") {
                text(&mut job, group, small, true);
                rest = tail
            } else if let Some(tail) = rest.strip_prefix("channel}") {
                text(&mut job, channel, small, true);
                rest = tail
            } else {
                text(&mut job, "{", small, index % 2 == 1);
            }
        }
        text(&mut job, rest, small, index % 2 == 1);
    }
    job
}

fn confirmation(app: &RAyugramApp, channel: &Manage, group: &Group) -> LayoutJob {
    let mut job = marked(
        tr(
            "lng_manage_discussion_group_sure",
            "Назначить {group} группой для обсуждения {channel}?",
        ),
        app.display_text(&group.title),
        app.display_text(&channel.title),
        false,
    );
    if channel.public_link().is_none() {
        text(&mut job, "\n\n", false, false);
        text(
            &mut job,
            tr(
                "lng_manage_linked_channel_private",
                "Все участники группы смогут видеть сообщения в канале.",
            ),
            false,
            false,
        );
    }
    if group.username.is_none() {
        text(&mut job, "\n\n", false, false);
        text(
            &mut job,
            tr(
                "lng_manage_discussion_group_private",
                "Все подписчики канала смогут видеть сообщения в группе.",
            ),
            false,
            false,
        );
        if group.hidden {
            text(&mut job, "\n\n", false, false);
            for (i, s) in tr(
                "lng_manage_discussion_group_warning",
                "История чата будет **видна** новым участникам.",
            )
            .split("**")
            .enumerate()
            {
                text(&mut job, s, false, i % 2 == 1);
            }
        }
    }
    job
}

fn action_row(ui: &mut egui::Ui, remove: bool, caption: &str) -> bool {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::click());
    let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
    if hit.hovered() {
        ui.painter().rect_filled(r, 0., color("windowBgOver"));
    }
    let (key, source, fg) = if remove {
        ("menu/remove", resource!("menu/remove"), "attentionButtonFg")
    } else {
        (
            "menu/groups_create",
            resource!("menu/groups_create"),
            "lightButtonFg",
        )
    };
    let icon = assets::load_adaptive_mask(ui.ctx(), key, source);
    paint_icon(
        ui.painter(),
        &icon,
        Rect::from_center_size(r.left_center() + vec2(34., 0.), vec2(24., 24.)),
        color(fg), // menuIconAttentionColor aliases attentionButtonFg in widgets.style.
    );
    ui.painter().text(
        r.left_center() + vec2(74., 0.),
        Align2::LEFT_CENTER,
        caption,
        FontId::proportional(13.),
        color(fg),
    );
    hit.clicked()
}

fn row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    group: &Group,
    broadcast: bool,
    selected: bool,
    scroll: bool,
) -> bool {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::click());
    let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
    if scroll {
        hit.scroll_to_me(None);
    }
    if ui.is_rect_visible(r) {
        if hit.hovered() || selected {
            ui.painter().rect_filled(r, 0., color("windowBgOver"));
        }
        let center = r.left_center();
        let id = group.peer.id.bot_api_dialog_id().unwrap_or_default();
        super::super::invite::avatar(
            ui,
            app,
            Rect::from_center_size(center + vec2(37., 0.), vec2(42., 42.)),
            &group.title,
            id,
        );
        let status = if let Some(name) = group.username.as_ref().filter(|_| !app.ayu.streamer_mode)
        {
            format!("@{name}")
        } else if broadcast {
            tr("lng_manage_linked_channel_private_status", "частный канал").into()
        } else {
            tr(
                "lng_manage_discussion_group_private_status",
                "частная группа",
            )
            .into()
        };
        for (s, dy, font, fg) in [
            (
                app.display_text(&group.title),
                -10.,
                semibold(13.),
                "windowFg",
            ),
            (
                status.as_str(),
                11.,
                FontId::proportional(13.),
                "windowSubTextFg",
            ),
        ] {
            ui.painter().text(
                center + vec2(74., dy),
                Align2::LEFT_CENTER,
                ellipsize(ui, s, font.clone(), (r.width() - 90.).max(1.)),
                font,
                color(fg),
            );
        }
    }
    hit.clicked()
}

fn note(ui: &mut egui::Ui, error: Option<&str>) {
    if let Some(error) = error {
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(24, 8))
            .show(ui, |ui| {
                ui.colored_label(color("attentionButtonFg"), error);
            });
    }
}

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    panel: &mut Settings,
    height: f32,
) -> Option<Action> {
    let (original, draft) = panel.changes.as_mut()?;
    let state = &mut panel.group.discussion;
    let pending = panel.pending.is_some();
    ui.spacing_mut().item_spacing.y = 0.;
    if pending {
        ui.disable();
    }
    if let Some(form) = &mut state.create {
        egui::ScrollArea::vertical()
            .id_salt("discussion-create")
            .max_height((height - 76.).max(80.))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                form.editor.fields(
                    ui,
                    app,
                    0,
                    &mut editor::Fields {
                        title: &mut form.title,
                        about: &mut form.about,
                        info: true,
                        broadcast: false,
                        forum: false,
                        bot: false,
                    },
                );
                note(ui, panel.error.as_deref());
            });
        let (ok, back) = visibility::footer(ui, "Создать", "Отмена", !pending);
        if !pending && (form.editor.submitted() || ok) {
            if form.title.trim().is_empty() {
                form.editor.reject_title();
                ui.ctx().request_repaint();
            } else {
                return Some(Action::Request(Request::Discussion(Select::Create {
                    title: form.title.clone(),
                    about: form.about.clone(),
                    photo: form.photo.clone(),
                })));
            }
        } else if back {
            state.back();
            panel.error = None;
        }
        return None;
    }
    if let Some(next) = &state.confirm {
        let mut job = confirmation(app, original, next);
        job.wrap.max_width = (ui.available_width() - 48.).max(40.);
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        egui::ScrollArea::vertical()
            .id_salt("discussion-confirm")
            .max_height((height - 76.).max(80.))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let r = visibility::space(ui, galley.size().y + 30.);
                ui.painter()
                    .galley(r.min + vec2(24., 22.), galley, Color32::PLACEHOLDER);
                note(ui, panel.error.as_deref());
            });
        let (ok, back) = visibility::footer(
            ui,
            tr("lng_manage_discussion_group_link", "Привязать группу"),
            "Отмена",
            !pending,
        );
        if ok {
            if next.peer.id.kind() == PeerKind::Chat {
                return Some(Action::Request(Request::Discussion(Select::Migrate(
                    next.peer,
                ))));
            }
            draft.discussion = Some(next.clone());
            return Some(Action::GroupBack);
        }
        if back {
            state.back();
            panel.error = None;
        }
        return None;
    }

    let broadcast = original.broadcast;
    let linked = draft.discussion.as_ref();
    let title = if broadcast {
        tr("lng_manage_discussion_group", "Обсуждение")
    } else {
        tr("lng_manage_linked_channel", "Связанный канал")
    };
    visibility::title(ui, title);
    let search = linked.is_none() && state.groups.as_ref().is_some_and(|v| v.len() >= 10);
    let mut keys = admins::SearchKeys::default();
    if search {
        let old = state.query.clone();
        keys = admins::peer_search_field(ui, &mut state.query, &mut state.focus, false);
        if old != state.query {
            state.selected = None;
            state.reset = true;
        }
    }
    let query = crate::text::names::peer::Query::new(&state.query);
    let list = state
        .groups
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter(|g| query.matches_name(&g.title, g.username.as_deref()))
        .collect::<Vec<_>>();
    let list_height = (height - 20.).clamp(180., 594.);
    let step = keys.movement(ui, list_height);
    if step != 0 {
        state.selected = admins::peer_list_selection(state.selected, list.len(), step);
    }
    let available = list_height - 102. - if search { 44. } else { 0. };
    let mut action = None;
    let mut detach = false;
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt("discussion-list")
        .auto_shrink([false, false])
        .max_height(available);
    if std::mem::take(&mut state.reset) {
        scroll = scroll.vertical_scroll_offset(0.);
    }
    let output=scroll.show(ui,|ui|{
        if query.empty(){
            let description=if !broadcast{tr("lng_manage_linked_channel_about","Эта группа связана с каналом {channel} для обсуждений.")}
                else if linked.is_some(){tr("lng_manage_discussion_group_about_chosen","Подписчики смогут перейти в {group}, нажав на кнопку «Обсудить».")}
                else{tr("lng_manage_discussion_group_about","Выберите группу, где будут появляться комментарии к публикациям канала.")};
            let name=linked.map(|g|app.display_text(&g.title)).unwrap_or_default();
            visibility::paint_cover(ui,&mut panel.group.topic_art[0],Art::Discussion,marked(description,name,name,true));
            if linked.is_none(){
                ui.add_space(6.);
                if action_row(ui,false,tr("lng_manage_discussion_group_create","Создать группу")){
                    state.create=Some(Box::new(Creation{editor:Editor::new_group(),title:format!("{} Chat",original.title),
                        about:String::new(),photo:None}));
                    panel.error=None;
                }
            }
        }
        ui.add_space(10.);
        if let Some(linked)=linked{
            if row(ui,app,linked,!broadcast,false,false)
                && let Some(raw)=linked.raw.as_ref().or_else(||channel_tools::linked(app,panel.chat)){
                action=Some(Action::Linked(raw.clone()));
            }
            ui.add_space(10.);
            if original.edit_discussion{
                detach=action_row(ui,true,if broadcast{
                    tr("lng_manage_discussion_group_unlink","Отвязать группу")
                }else{tr("lng_manage_linked_channel_unlink","Отвязать канал")});
            }
        }else{
            for (i,g) in list.iter().copied().enumerate(){
                let selected=state.selected==Some(i);
                let submit_first = state.selected.is_none() && !query.empty() && i == 0;
                if row(ui,app,g,false,selected,selected && step != 0) || (keys.submit && (selected || submit_first)){
                    if g.forum{action=Some(forum_error());}
                    else if g.peer.id.kind()==PeerKind::Chat{state.confirm=Some(g.clone());}
                    else{action=Some(Action::Request(Request::Discussion(Select::Inspect(g.peer))));}
                }
            }
            ui.add_space(10.);
        }
        if query.empty(){
            ui.add_space(6.);
            divider_text(ui,if broadcast{
                tr("lng_manage_discussion_group_posted","Всё, что Вы публикуете в канале, будет автоматически пересылаться в группу.")
            }else{tr("lng_manage_linked_channel_posted","Все новые публикации из канала автоматически пересылаются в группу.")});
        }
        note(ui,panel.error.as_deref());
        if state.groups.is_none() && linked.is_none(){
            if pending{ui.vertical_centered(|ui|ui.spinner());}
            else if ui.link("Повторить").clicked(){action=Some(load());}
        }
    });
    if output.content_size.y > output.inner_rect.height() {
        ui.painter().hline(
            output.inner_rect.x_range(),
            output.inner_rect.bottom() - 0.5,
            egui::Stroke::new(1., color("shadowFg")),
        );
    }
    let bar = visibility::space(ui, 54.);
    if super::super::modal_footer_button(ui, bar, bar.right() - 10., "Закрыть", !pending).0 {
        return Some(Action::GroupBack);
    }
    if detach {
        draft.discussion = None;
        return Some(Action::GroupBack);
    }
    action
}
