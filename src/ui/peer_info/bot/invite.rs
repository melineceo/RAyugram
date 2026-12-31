//! AddBotToGroupBoxController launched from the bot's profile or peer menu.
use super::*;
use crate::{
    telegram::{
        channel_tools::admins::{Access, Participant},
        peer_info::bot::invite::{self as policy, Section},
    },
    ui::{
        channel_tools::admins::{self, BotGrant, GrantAction},
        multi_select::Selection,
        peer_list_badges::Badges,
        theme::semibold,
    },
};

#[cfg(test)]
mod tests;

const ROW: f32 = 56.;
const SUBTITLE: f32 = 28.;
const HEADER: f32 = 48.;
const SEARCH: f32 = 44.;
const FOOTER: f32 = 54.;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
enum Stage {
    #[default]
    List,
    Member,
    Rights,
    ConfirmAdmin,
    Forbidden,
}

#[derive(Default)]
pub(super) struct Picker {
    pub target: Option<Chat>,
    pub inspecting: bool,
    query: String,
    focus: bool,
    selected: Option<i64>,
    keyboard: bool,
    size: Selection,
    stage: Stage,
    editor: Option<BotGrant>,
}

struct Row<'a> {
    chat: &'a Chat,
    section: Section,
    invite: bool,
}

fn rows<'a>(app: &'a RAyugramApp, bot: &Details) -> Vec<Row<'a>> {
    let mut rows = Vec::new();
    for c in app.chats.iter().chain(&app.archived_chats) {
        if c.direct_messages || c.community || (!c.broadcast && c.kind != ChatKind::Group) {
            continue;
        }
        let Some(menu) = channel_tools::menu_rights(app, c.id) else {
            continue;
        };
        if let Some(section) = bot.section(c.broadcast, menu) {
            rows.push(Row {
                chat: c,
                section,
                invite: menu.invite_members,
            });
        }
    }
    rows.sort_by_key(|row| row.section);
    rows
}
fn size(rows: &[Row<'_>]) -> f32 {
    let sections = usize::from(rows.iter().any(|r| r.section == Section::Channels))
        + usize::from(rows.iter().any(|r| r.section == Section::Managed));
    let headings = if sections == 0 {
        0.
    } else {
        (sections + 1) as f32 * SUBTITLE
    };
    (sections + 1) as f32 * 20. + headings + rows.len() as f32 * ROW
}

fn subtitle_row(ui: &mut egui::Ui, section: Section) {
    let r = ui.allocate_space(vec2(ui.available_width(), SUBTITLE)).1;
    let p = ui.painter_at(r);
    p.rect_filled(r, 0., color("searchedBarBg"));
    p.text(
        r.left_center() + vec2(22., 0.),
        Align2::LEFT_CENTER,
        section.title(),
        semibold(13.),
        color("searchedBarFg"),
    );
}

fn row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    c: &Chat,
    selected: bool,
    keyboard: bool,
    scroll: bool,
) -> egui::Response {
    let rect = ui.allocate_space(vec2(ui.available_width(), ROW)).1;
    let hit = ui
        .interact(
            rect,
            ui.scope_id().with(("invite-target", c.id)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if scroll && selected {
        hit.scroll_to_me(None);
    }
    if !ui.is_rect_visible(rect) {
        return hit;
    }
    let hover = selected || (!keyboard && hit.hovered());
    if hover {
        ui.painter_at(rect).rect_filled(
            rect,
            0.,
            color(if hit.is_pointer_button_down_on() {
                "windowBgRipple"
            } else {
                "contactsBgOver"
            }),
        );
    }
    widgets::chat_avatar(
        ui,
        app,
        Rect::from_min_size(rect.min + vec2(16., 7.), Vec2::splat(42.)),
        c,
    );
    let bounds = Rect::from_min_size(
        rect.min + vec2(74., 9.),
        vec2((rect.width() - 90.).max(0.), 18.),
    );
    Badges::for_peer(app, c.id, Some(c), None).paint(
        ui,
        app,
        app.display_text(&c.title),
        bounds,
        color("windowFg"),
        hover,
    );
    let (status, _) = crate::ui::chats::peer_list_status(c);
    ui.painter_at(rect).text(
        bounds.left_center() + vec2(0., 21.),
        Align2::LEFT_CENTER,
        status,
        FontId::proportional(13.),
        color(if hover {
            "contactsStatusFgOver"
        } else {
            "contactsStatusFg"
        }),
    );
    hit
}

fn message(channel: bool, loading: bool, searching: bool) -> &'static str {
    if loading {
        return tr("lng_contacts_loading", "Загрузка…");
    }
    match (channel, searching) {
        (true, true) => tr("lng_bot_chats_not_found", "Чаты не найдены"),
        (true, false) => tr("lng_bot_no_chats", "У вас нет чатов"),
        (false, true) => tr("lng_bot_groups_not_found", "Группы не найдены"),
        (false, false) => tr("lng_bot_no_groups", "У вас нет групп"),
    }
}

impl Picker {
    pub fn open() -> Self {
        Self {
            focus: true,
            ..Self::default()
        }
    }
    pub fn inspected(
        &mut self,
        b: &Details,
        target: i64,
        access: Access,
        user: Participant,
    ) -> bool {
        self.inspecting = false;
        let Some(c) = self
            .target
            .as_ref()
            .filter(|c| c.id == target && c.broadcast != access.group)
        else {
            return false;
        };
        let Some(requested) = b.requested_rights(c.broadcast) else {
            return false;
        };
        let Some(editor) = BotGrant::new(user, access, requested) else {
            return false;
        };
        self.editor = Some(editor);
        self.stage = Stage::Rights;
        true
    }
    fn back(&mut self) -> bool {
        match self.stage {
            Stage::List => return true,
            Stage::ConfirmAdmin => self.stage = Stage::Rights,
            _ => {
                self.target = None;
                self.editor = None;
                self.focus = true;
                self.stage = Stage::List;
            }
        }
        false
    }
    fn choose(&mut self, row: &Row<'_>) -> Option<Work> {
        self.target = Some(row.chat.clone());
        if !row.chat.broadcast && !row.invite {
            self.stage = Stage::Forbidden;
        } else if row.section == Section::Groups {
            self.stage = Stage::Member;
        } else {
            self.inspecting = true;
            return Some(Work::InspectInvite(row.chat.id));
        }
        None
    }
    fn list(
        &mut self,
        ui: &mut egui::Ui,
        app: &RAyugramApp,
        b: &Details,
        height: f32,
        mut rows: Vec<Row<'_>>,
        error: Option<&str>,
        pending: bool,
    ) -> (bool, Option<Work>) {
        let channels = b.channel_rights.is_some();
        let title = if channels {
            tr("lng_bot_choose_chat", "Выбор чата")
        } else {
            tr("lng_bot_choose_group", "Выбор группы")
        };
        heading(ui, title, HEADER);
        let before = self.query.clone();
        let keys = admins::peer_search_field(ui, &mut self.query, &mut self.focus, true);
        let changed = before != self.query;
        let searching = !self.query.trim().is_empty();
        let headings = !searching && rows.first().is_some_and(|r| r.section != Section::Groups);
        // The two managed lists are in PeerListContent::_aboveWidget.
        // Search and keyboard traversal belong to the main member list.
        if searching {
            let terms = crate::text::names::peer::Query::new(&self.query);
            rows.retain(|r| {
                r.section == Section::Groups
                    && terms.matches_name(&r.chat.title, r.chat.username.as_deref())
            });
        }
        let start = rows.partition_point(|r| r.section != Section::Groups);
        let main = &rows[start..];
        let moved = ui.input(|i| {
            i.pointer.delta() != Vec2::ZERO
                || i.pointer.any_pressed()
                || i.smooth_scroll_delta().y != 0.
        });
        if changed || moved {
            self.selected = None;
            self.keyboard = false;
        }
        let step = keys.movement(ui, height);
        if step != 0 {
            self.keyboard = true;
            let index = main.iter().position(|r| Some(r.chat.id) == self.selected);
            let next = admins::peer_list_selection(index, main.len(), step);
            self.selected = next.and_then(|i| main.get(i)).map(|r| r.chat.id);
        }
        let mut picked = None;
        let h = (height - HEADER - SEARCH - FOOTER).max(1.);
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("invite-list")
            .min_scrolled_height(h)
            .max_height(h)
            .auto_shrink([false, false]);
        if changed
            || step < 0
                && main
                    .first()
                    .is_some_and(|r| Some(r.chat.id) == self.selected)
                && start == 0
        {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if let Some(error) = error {
                inset(ui, 8, |ui| {
                    ui.colored_label(color("attentionButtonFg"), error);
                });
            }
            let mut offset = 0;
            for section in [Section::Channels, Section::Managed, Section::Groups] {
                let from = offset;
                while offset < rows.len() && rows[offset].section == section {
                    offset += 1;
                }
                if from == offset && section != Section::Groups {
                    continue;
                }
                if headings {
                    subtitle_row(ui, section);
                }
                ui.add_space(10.);
                for item in &rows[from..offset] {
                    let selected = Some(item.chat.id) == self.selected;
                    let hit = row(ui, app, item.chat, selected, self.keyboard, step != 0);
                    if hit.hovered() && moved && section == Section::Groups {
                        self.selected = Some(item.chat.id);
                    }
                    if hit.clicked() {
                        picked = Some(item);
                    }
                }
                if from == offset {
                    let r = ui.allocate_space(vec2(ui.available_width(), 166.)).1;
                    ui.painter_at(r).text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        message(channels, app.loading_chats || app.has_more_chats, searching),
                        FontId::proportional(14.),
                        color("contactsStatusFg"),
                    );
                }
                ui.add_space(10.);
            }
        });
        if keys.submit && picked.is_none() {
            picked = main
                .iter()
                .find(|r| Some(r.chat.id) == self.selected)
                .or_else(|| if searching { main.first() } else { None });
            self.focus = true;
        }
        let footer = ui.allocate_space(vec2(ui.available_width(), FOOTER)).1;
        if pending {
            egui::Spinner::new().size(16.).paint_at(
                ui,
                Rect::from_center_size(footer.left_center() + vec2(30., 0.), Vec2::splat(16.)),
            );
        }
        let close = channel_settings::modal_footer_button(
            ui,
            footer,
            footer.right() - 10.,
            tr("lng_cancel", "Отмена"),
            true,
        )
        .0;
        let work = if !close
            && !pending
            && let Some(item) = picked
        {
            self.choose(item)
        } else {
            None
        };
        (close, work)
    }
}

fn prompt(stage: Stage, name: &str, broadcast: bool) -> String {
    match stage {
        Stage::Forbidden=>policy::cannot_add().to_owned(),
        Stage::Member=>tr("lng_bot_sure_invite","Добавить бота в «{group}»?").replace("{group}",name),
        Stage::ConfirmAdmin=> if broadcast {
            tr("lng_bot_sure_add_text_channel","Добавить этого бота в канал {group} в качестве администратора? Бот получит доступ к спискам администраторов и подписчиков канала.")
        }else{
            tr("lng_bot_sure_add_text_group","Добавить этого бота в группу {group} в качестве администратора? Бот получит доступ к списку анонимных администраторов.")
        }.replace("{group}",name),
        _=>unreachable!(),
    }
}

// A response can only advance one layer. In particular, Enter that submitted
// the search must never authorize an invitation on the same frame.
pub(super) fn show(
    root: &egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    b: &Details,
    s: &mut State,
) -> Option<Work> {
    let body = crate::ui::window::body_rect(root);
    let ctx = root.ctx();
    let picker = &mut s.invite;
    let stage = picker.stage;
    let pending = s.pending.is_some();
    let busy = pending && !picker.inspecting;
    let target = picker.target.as_ref().map(|c| c.id);
    let id = root.scope_id().with((
        "bot-invite",
        chat.id,
        stage,
        if stage == Stage::List { None } else { target },
    ));
    let rows = if stage == Stage::List {
        rows(app, b)
    } else {
        Vec::new()
    };
    let (width, height) = match stage {
        Stage::List => {
            let dim = picker.size.list_size(root, || size(&rows));
            (dim.x, dim.y)
        }
        Stage::Rights => (364., (body.height() - 22.).max(120.)),
        _ => (320., (body.height() - 22.).max(120.)),
    };
    let anchor = if stage == Stage::Rights
        && let Some(y) = picker.editor.as_ref().and_then(|e| e.top(body))
    {
        (
            Align2::CENTER_TOP,
            pos2(body.center().x, y) - ctx.content_rect().center_top(),
        )
    } else {
        (
            Align2::CENTER_CENTER,
            body.center() - ctx.content_rect().center(),
        )
    };
    let mut next = None;
    let mut back = false;
    let modal = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).anchor(anchor.0, anchor.1))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(ctx, |ui| {
            ui.set_width(width.min((body.width() - 20.).max(1.)));
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let action = match stage {
                Stage::List => {
                    ui.set_height(height);
                    (back, next) =
                        picker.list(ui, app, b, height, rows, s.error.as_deref(), pending);
                    return;
                }
                Stage::Rights => {
                    let Some(editor) = picker.editor.as_mut() else {
                        back = true;
                        return;
                    };
                    editor.show(ui, app, height, pending, s.error.as_deref())
                }
                _ => {
                    let Some(destination) = picker.target.as_ref() else {
                        back = true;
                        return;
                    };
                    let name = app.display_text(&destination.title);
                    let text = prompt(stage, name, destination.broadcast);
                    let result = admins::invite_confirmation(
                        ui,
                        &text,
                        stage != Stage::Forbidden,
                        tr("lng_box_ok", "ОК"),
                        pending,
                        s.error.as_deref(),
                        (stage == Stage::ConfirmAdmin).then_some(name),
                    );
                    match result {
                        Some(true) if stage == Stage::Member => Some(GrantAction::Member),
                        Some(true) if stage == Stage::ConfirmAdmin => picker
                            .editor
                            .as_ref()
                            .and_then(|e| e.approve(app.ayu.streamer_mode)),
                        Some(_) => Some(GrantAction::Back),
                        None => None,
                    }
                }
            };
            if !busy
                && let Some(target_id) = target
                && let Some(action) = action
            {
                match action {
                    GrantAction::Back => back = true,
                    GrantAction::Member => {
                        next = Some(Work::Invite {
                            target_id,
                            change: None,
                        })
                    }
                    GrantAction::Review => picker.stage = Stage::ConfirmAdmin,
                    GrantAction::Apply(change) => {
                        next = Some(Work::Invite {
                            target_id,
                            change: Some(Box::new(change)),
                        })
                    }
                }
            }
        });
    if stage == Stage::Rights
        && let Some(editor) = picker.editor.as_mut()
    {
        let rect = modal.response.rect;
        if (editor.position(body, rect.height()) - rect.top()).abs() > 0.5 {
            ctx.request_discard("bot rights height");
        }
    }
    if !busy && (back || modal.should_close()) {
        s.error = None;
        if picker.back() {
            *s = State::default();
        }
        ctx.request_repaint();
        return None;
    }
    if s.invite.stage != stage || next.is_some() {
        s.error = None;
        ctx.request_repaint();
    }
    next
}
