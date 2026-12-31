//! ShareBox::Inner and FastShareLink. Selection has no side effects, even
//! for Saved Messages. Only the explicit submit path can create a command.
use super::*;
use crate::telegram::forwarding::links::{self, Target, Thread};
use egui::{Key, Modifiers, pos2};

pub(super) struct Link {
    url: String,
    pub(super) timed: Option<(Draft, i32)>,
    story: Option<grammers_tl_types::types::InputMediaStory>,
    viewer: bool,
    threads: HashMap<i64, Thread>,
    searched: Vec<Peer>,
    scroll_top: bool,
    order: HashMap<i32, HashMap<i64, usize>>,
}

fn timed_url(chat: &Chat, msg: i32, sec: i32) -> String {
    let Some(user) = chat
        .username
        .as_deref()
        .filter(|_| chat.broadcast)
        .map(|name| name.trim_start_matches('@'))
        .filter(|name| {
            !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        })
    else {
        return String::new();
    };
    let (h, m, s) = (sec / 3600, sec / 60 % 60, sec % 60);
    let stamp = if h > 0 {
        format!("{h}h{m}m{s}s")
    } else if m > 0 {
        format!("{m}m{s}s")
    } else {
        s.to_string()
    };
    format!("https://t.me/{user}/{msg}?t={stamp}")
}

impl Link {
    fn allowed(&self, app: &App, id: i64) -> bool {
        if id == app.account.id {
            return id > 0;
        }
        if let Some(d) = app.filter_dialogs.get(&id) {
            let blocked = |limits: crate::telegram::attachments::Restrictions| {
                if self.story.is_some() {
                    limits.photos || limits.videos
                } else if self.timed.is_some() {
                    limits.videos
                } else {
                    limits.other
                }
            };
            if let Some(rights) = d.channel_menu {
                if (!rights.joined || blocked(rights.attachments)) && !rights.manage_direct {
                    return false;
                }
            } else if blocked(d.private_attachments) {
                return false;
            }
        }
        !matches!(id, 0 | 1271266957 | 489000)
    }
}

fn keep_order(rows: &mut [Row<'_>], order: &mut HashMap<i64, usize>) {
    // The reference creates an indexed list once per opened picker. Live
    // unread updates may change the rail but must not move a pressed cell.
    let mut next = order.len();
    for row in rows.iter() {
        order.entry(row.id).or_insert_with(|| {
            let index = next;
            next += 1;
            index
        });
    }
    rows.sort_by_key(|row| order[&row.id]);
}

fn arrow(cursor: Option<usize>, step: isize, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    match cursor {
        None => (step > 0).then_some(0),
        Some(0) if step < 0 => None,
        Some(i) => Some(i.saturating_add_signed(step).min(len - 1)),
    }
}

impl Picker {
    pub(in crate::ui::forwarding) fn link(url: String) -> Self {
        Self::with(Payload::Link(Link {
            url,
            timed: None,
            story: None,
            viewer: false,
            threads: Default::default(),
            searched: Vec::new(),
            scroll_top: true,
            order: Default::default(),
        }))
    }
    pub(in crate::ui::forwarding) fn story(
        item: grammers_tl_types::types::InputMediaStory,
        url: String,
        viewer: bool,
    ) -> Self {
        let mut picker = Self::link(url);
        if let Payload::Link(link) = &mut picker.payload {
            link.story = Some(item);
            link.viewer = viewer;
        }
        picker
    }
    pub(in crate::ui::forwarding) fn story_viewer(&self) -> bool {
        matches!(&self.payload,Payload::Link(link) if link.viewer && link.story.is_some())
    }
    pub(in crate::ui::forwarding) fn at_time(chat: &Chat, draft: Draft, seconds: i32) -> Self {
        let mut picker = Self::link(timed_url(chat, draft.sources[0].message, seconds));
        if let Payload::Link(link) = &mut picker.payload {
            link.timed = Some((draft, seconds));
            link.viewer = true;
        }
        picker
    }
    fn take_link_target(&mut self, id: i64, label: String, thread: Thread) {
        let Payload::Link(link) = &mut self.payload else {
            return;
        };
        if self.selected.iter().any(|s| s.0 == id) {
            link.threads.remove(&id);
        } else if self.selected.len() < 100 {
            link.threads.insert(id, thread);
            if !self.query.trim().is_empty() {
                if let Some(peer) = self
                    .remote
                    .iter()
                    .find(|p| p.id().bot_api_dialog_id() == Some(id))
                {
                    link.searched.retain(|p| p.id() != peer.id());
                    link.searched.insert(0, peer.clone());
                }
                // ShareBox::changeCheckState moves a chosen search hit to
                // the beginning of the current list, not to the main dialog rail.
                let order = link.order.entry(self.folder).or_default();
                for index in order.values_mut() {
                    *index += 1;
                }
                order.insert(id, 0);
                link.scroll_top = true;
            }
        }
        self.toggle(id, label);
    }
    fn pick_link(&mut self, app: &mut App, id: i64, name: String, chat: Option<Chat>) {
        if self.selected.iter().any(|s| s.0 == id) {
            self.take_link_target(id, name, Thread::Chat);
        } else if !matches!(&self.payload, Payload::Link(link) if link.allowed(app,id)) {
            self.error = Some("В этот чат нельзя отправлять сообщения.".into());
        } else if let Some(chat) = chat.filter(recipients::nested) {
            self.threads = Some(threads::BoxState::new(app, chat));
        } else {
            self.take_link_target(id, name, Thread::Chat);
        }
    }
    pub(super) fn select_thread(
        &mut self,
        app: &mut App,
        chat: Chat,
        label: String,
        topic: Option<i32>,
        direct: Option<saved::Source>,
    ) {
        if topic.is_none() && direct.is_none() {
            self.pick_link(app, chat.id, label, Some(chat));
            return;
        }
        let thread = if let Some(source) = direct {
            Thread::Inbox(source.peer)
        } else if let Some(topic) = topic {
            Thread::Topic(topic)
        } else {
            return;
        };
        self.take_link_target(chat.id, label, thread);
    }
    pub(super) fn submit_link(&mut self, app: &mut App, options: Options) -> bool {
        let Payload::Link(link) = &self.payload else {
            return false;
        };
        let ids = self.recipients();
        if ids.is_empty() || app.account.id <= 0 || app.ayu.streamer_mode || app.worker.is_none() {
            self.error = Some("Нет соединения с Telegram.".into());
            return false;
        }
        let comment = crate::text::composer::parse_outgoing(&self.comment);
        let text = if link.timed.is_some() || link.story.is_some() {
            if comment.text.encode_utf16().count() > 4096 {
                self.error = Some("Слишком длинное сообщение.".into());
                return false;
            }
            comment
        } else {
            match links::content(&link.url, &comment) {
                Ok(text) => text,
                Err(e) => {
                    self.error = Some(e);
                    return false;
                }
            }
        };
        let ghost = app.ayu.ghost_profile(app.account.id as u64).reduce();
        let mut targets = Vec::new();
        for &id in &ids {
            let Some(thread) = link.threads.get(&id) else {
                return false;
            };
            if !link.allowed(app, id)
                || app.sending.contains(&id)
                || app
                    .forwarding
                    .pending
                    .values()
                    .any(|p| p.destinations.contains(&id))
                || app
                    .chats
                    .iter()
                    .chain(&app.archived_chats)
                    .find(|c| c.id == id)
                    .is_some_and(|c| {
                        !recipients::acceptable(app, c)
                            || c.community
                            || c.direct_messages != matches!(thread, Thread::Inbox(_))
                            || c.forum != matches!(thread, Thread::Topic(_))
                    })
            {
                self.error = Some("В этот чат нельзя отправлять сообщения.".into());
                return false;
            }
            targets.push(Target {
                chat: id,
                thread: thread.clone(),
                silent: options
                    .silent
                    .unwrap_or_else(|| ghost.send_without_sound || app.silent_posts(id)),
            });
        }
        let token = app.next_request_id();
        let schedule = options.schedule.or_else(|| {
            ghost
                .use_scheduled_messages
                .then(|| (chrono::Utc::now().timestamp() + 12) as i32)
        });
        if let Some((draft, seconds)) = &link.timed {
            let source = draft.sources[0];
            if history_menu::private_content_protected(app, source.chat)
                || app
                    .message_for_action(source.chat, source.message)
                    .is_some_and(|m| {
                        !app.allows_copy(source.chat, m)
                            || m.local_deleted
                            || m.media.as_ref().map(|m| m.id) != source.media
                    })
            {
                self.error = Some("Это сообщение больше нельзя переслать.".into());
                return false;
            }
            let request = Request {
                author: None,
                account: app.account.id,
                generation: app.auth_generation,
                token,
                sources: draft.sources.clone(),
                destinations: ids.clone(),
                topic: None,
                direct: None,
                comment: text,
                silent: false,
                schedule,
                repeat: options.repeat,
                hide_author: draft.hide_author,
                hide_caption: draft.hide_caption,
                timed: Some(crate::telegram::forwarding::Timed {
                    seconds: *seconds,
                    targets,
                }),
            };
            app.forwarding.pending.insert(
                token,
                Pending {
                    destinations: ids,
                    action: PendingAction::Forward(1),
                },
            );
            app.send(Command::ForwardMessages(Box::new(request)));
        } else {
            let req = links::Share {
                author: None,
                account: app.account.id,
                generation: app.auth_generation,
                token,
                targets,
                text,
                attachment: link.story.clone().map(Attachment::Story),
                schedule,
                repeat: options.repeat,
            };
            app.forwarding.pending.insert(
                token,
                Pending {
                    destinations: ids,
                    action: PendingAction::Link,
                },
            );
            app.send(Command::ShareLink(Box::new(req)));
        }
        app.after_action();
        true
    }

    pub(super) fn link_box(&mut self, root: &egui::Ui, app: &mut App) -> bool {
        let mut choose = None;
        let mut action = ActionUi::None;
        let popup = egui::Popup::is_any_open(root.ctx());
        let timed = match &self.payload {
            Payload::Link(link) => link.timed.as_ref().map(|(_, sec)| *sec),
            _ => None,
        };
        let viewer = matches!(&self.payload,Payload::Link(l) if l.viewer);
        let dialog = if viewer {
            let id = egui::Id::unique("share-viewer");
            egui::Modal::new(id)
                .area(egui::Modal::default_area(id).constrain_to(root.ctx().content_rect()))
                .frame(
                    egui::Frame::new()
                        .fill(color("groupCallMenuBg"))
                        .corner_radius(6.),
                )
                .backdrop_color(color("layerBg"))
        } else {
            join::dialog(root, "share-link")
        };
        let modal = dialog.show(root.ctx(), |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let size = if viewer {
                vec2(364., 594.)
                    .min((root.ctx().content_rect().size() - vec2(20., 66.)).max(vec2(210., 200.)))
            } else {
                vec2(364., 594.).min(crate::ui::window::body_rect(root).size() - Vec2::splat(20.))
            };
            let (r, _) = ui.allocate_exact_size(size, Sense::hover());
            if let Some(seconds) = timed {
                join::heading(ui, r, &format!("Отправить с {}", timestamp_label(seconds)));
            } else {
                join::heading(ui, r, tr("lng_share_title", "Поделиться"));
            }
            let comment_id = ui.scope_id().with("comment");
            let writing = ui.memory(|m| m.has_focus(comment_id));
            let mut enter = false;
            if !popup {
                let command = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
                enter = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
                if command || writing && enter {
                    if !self.selected.is_empty() {
                        action = ActionUi::Send(Options::default());
                    }
                    enter = false;
                }
            }
            let top = Rect::from_min_size(r.min + vec2(0., 48.), vec2(r.width(), 44.));
            let chips = self
                .selected
                .iter()
                .map(|(id, name)| (*id, name.as_str(), false))
                .collect::<Vec<_>>();
            let (h, remove, changed) =
                self.search
                    .show(ui, app, top, &chips, &mut self.query, &mut self.focus);
            if let Some(index) = remove {
                let (id, _) = self.selected.remove(index);
                if let Payload::Link(link) = &mut self.payload {
                    link.threads.remove(&id);
                }
                self.focus = true;
            }
            self.process_query(ui.ctx(), app, changed);
            let Payload::Link(link) = &mut self.payload else {
                return;
            };
            let mut reset = std::mem::take(&mut link.scroll_top) || changed;
            let tabs = Rect::from_min_size(top.min + vec2(0., h), vec2(r.width(), 34.));
            let folders = !viewer && self.query.trim().is_empty() && app.filters.len() > 1;
            if folders && recipients::tabs(ui, &app.filters, tabs, &mut self.folder) {
                self.cursor = None;
                self.focus = true;
                reset = true;
            }
            let selected = !self.selected.is_empty();
            let footer = Rect::from_min_max(r.left_bottom() - vec2(0., 54.), r.max);
            let comment = Rect::from_min_max(footer.min - vec2(0., 46.), footer.right_top());
            let view = Rect::from_min_max(
                if folders {
                    tabs.left_bottom()
                } else {
                    tabs.min
                },
                if selected {
                    comment.right_top()
                } else {
                    footer.right_top()
                },
            );
            let mut rows = recipients::rows(app, &self.query, self.folder, &self.remote);
            if self.folder == 0 && self.query.trim().is_empty() {
                for peer in link.searched.iter().rev() {
                    if let Some(id) = peer.id().bot_api_dialog_id()
                        && !rows.iter().any(|r| r.id == id)
                    {
                        rows.insert(
                            0,
                            Row {
                                id,
                                name: std::borrow::Cow::Borrowed(peer.name().unwrap_or_default()),
                                peer: Some(peer),
                                chat: None,
                                remote: true,
                            },
                        );
                    }
                }
            }
            rows.retain(|row| link.allowed(app, row.id) || row.nested());
            if self.query.trim().is_empty() {
                keep_order(&mut rows, link.order.entry(self.folder).or_default());
            }
            let mut reveal = false;
            if !popup && !writing {
                let page = (view.height() / 108.).floor().max(1.) as isize * 4;
                for (key, step) in [
                    (Key::ArrowDown, 1),
                    (Key::ArrowUp, -1),
                    (Key::PageDown, page),
                    (Key::PageUp, -page),
                ] {
                    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                        self.cursor = arrow(self.cursor, step, rows.len());
                        reveal = true;
                    }
                }
                if enter && let Some(row) = rows.get(self.cursor.unwrap_or(0)) {
                    choose = Some((row.id, row.name.to_string(), row.resolve()));
                }
            }
            let mut list = ui.new_child(egui::UiBuilder::new().max_rect(view));
            list.set_clip_rect(view.intersect(ui.clip_rect()));
            let mut scroll =
                scroll::vertical(&list, "share-recipients", false).auto_shrink([false, false]);
            if reset {
                scroll = scroll.vertical_scroll_offset(0.);
            }
            let area = scroll.show(&mut list, |ui| {
                ui.add_space(12.);
                let width = view.width();
                let skip = (width - 4. * 56.) / 5.;
                let stride = 56. + skip;
                for (i, group) in rows.chunks(4).enumerate() {
                    let (line, _) = ui.allocate_exact_size(vec2(width, 108.), Sense::hover());
                    if reveal && self.cursor.is_some_and(|c| c / 4 == i) {
                        ui.scroll_to_rect(line, None);
                    }
                    if !ui.is_rect_visible(line) {
                        continue;
                    }
                    for (j, row) in group.iter().enumerate() {
                        let title = self
                            .selected
                            .iter()
                            .find(|s| s.0 == row.id)
                            .map(|s| s.1.as_str());
                        let pos = line.min
                            + vec2((skip * 0.5).floor() + (j as f32 * stride).floor() + 3., 6.);
                        let cell = Rect::from_min_size(pos, vec2(stride.floor() - 6., 92.));
                        let index = i * 4 + j;
                        if paint_cell(ui, app, row, cell, title, self.cursor == Some(index)) {
                            self.cursor = Some(index);
                            choose = Some((row.id, row.name.to_string(), row.resolve()));
                        }
                    }
                }
                if rows.is_empty() {
                    ui.add_space(24.);
                    ui.vertical_centered(|ui| {
                        if self.pending.is_some() || self.search_id.is_some() {
                            ui.spinner();
                        } else {
                            ui.colored_label(color("windowSubTextFg"), "Ничего не найдено");
                        }
                    });
                }
            });
            scroll::overlay(&list, &area, scroll::Kind::Dialogs);
            if let Some(error) = &self.error {
                let hint = Rect::from_min_size(
                    view.left_bottom() - vec2(0., 34.),
                    vec2(view.width(), 34.),
                );
                ui.painter().rect_filled(hint, 0., color("windowBg"));
                appearance::paint_left_elided(
                    ui,
                    hint,
                    error,
                    FontId::proportional(13.),
                    color("attentionButtonFg"),
                    hint.left() + 14.,
                    hint.right() - 14.,
                );
            }
            let mut right = footer.right() - 10.;
            if selected {
                ui.painter()
                    .hline(comment.x_range(), comment.top(), (1., color("shadowFg")));
                ui.put(
                    comment.shrink2(vec2(14., 6.)),
                    egui::TextEdit::multiline(&mut self.comment)
                        .id(comment_id)
                        .desired_rows(1)
                        .char_limit(4096)
                        .hint_text("Комментарий")
                        .frame(egui::Frame::NONE)
                        .font(FontId::proportional(13.))
                        .text_color(color("windowFg"))
                        .align(Align2::LEFT_CENTER),
                );
                let (send, left) = footer_response(
                    ui,
                    footer,
                    right,
                    tr("lng_share_confirm", "Отправить"),
                    true,
                    false,
                );
                right = left - 6.;
                if send.clicked() {
                    action = ActionUi::Send(Options::default());
                }
                let peers = self.selected.iter().map(|s| s.0).collect::<Vec<_>>();
                let width = schedule::standalone_width(ui, app, &peers);
                egui::Popup::context_menu(&send)
                    .width(width)
                    .frame(history_menu::history_popup_frame())
                    .style(history_menu::menu_style)
                    .align(egui::RectAlign::TOP_START)
                    .show(|ui| {
                        ui.set_width(width);
                        if let Some((draft, _)) = &mut link.timed {
                            options(ui, draft);
                        }
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        match schedule::actions(ui, app, &peers) {
                            schedule::Entry::None => (),
                            schedule::Entry::When => action = ActionUi::Schedule,
                            schedule::Entry::Send(value) => action = ActionUi::Send(value),
                        }
                    });
            } else if !link.url.is_empty() {
                let (copy, left) = footer_response(
                    ui,
                    footer,
                    right,
                    tr("lng_share_copy_link", "Копировать ссылку"),
                    true,
                    false,
                );
                right = left - 6.;
                if copy.clicked() {
                    ui.ctx().copy_text(link.url.clone());
                    app.status_notice = Some((
                        tr(
                            "lng_background_link_copied",
                            "Ссылка скопирована в буфер обмена.",
                        )
                        .into(),
                        Instant::now(),
                    ));
                }
            }
            if modal_footer_button(ui, footer, right, "Отмена", true).0 {
                action = ActionUi::Close;
            }
        });
        if modal.should_close() && !popup {
            return true;
        }
        if let Some((id, name, chat)) = choose {
            let cursor = self.cursor;
            self.pick_link(app, id, name, chat);
            if self.selected.iter().any(|s| s.0 == id) {
                self.cursor = cursor;
            }
            return false;
        }
        match action {
            ActionUi::Close => return true,
            ActionUi::Send(options) => return self.send(app, options),
            ActionUi::Schedule => {
                self.schedule = Some(schedule::When::new(app, &self.recipients()))
            }
            _ => (),
        }
        false
    }
}

fn paint_cell(
    ui: &mut egui::Ui,
    app: &App,
    row: &Row<'_>,
    cell: Rect,
    selected: Option<&str>,
    active: bool,
) -> bool {
    let id = ui.scope_id().with(("share-recipient", row.id));
    let hit = ui
        .interact(cell, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let center = pos2(cell.center().x, cell.top() + 28.);
    let duration = crate::ui::power::interface_duration(ui.ctx(), 0.15);
    let t = ui
        .ctx()
        .animate_bool_with_time(id.with("selected"), selected.is_some(), duration);
    let size = 56. - 8. * t;
    if row.id == app.account.id {
        paint_icon(
            ui.painter(),
            &app.assets.saved,
            Rect::from_center_size(center, Vec2::splat(size)),
            egui::Color32::WHITE,
        );
    } else if !app.ayu.single_corner_radius && row.chat.is_some_and(|chat| chat.forum) {
        app.request_avatar(row.id);
        let r = Rect::from_center_size(center, Vec2::splat(size));
        if let Some(tex) = app.avatar_for(row.id) {
            crate::ui::avatar::paint_forum(ui.painter(), tex, r);
        } else if let Some(tex) =
            crate::ui::cached_fallback_texture(ui.ctx(), row.id, app.ayu.avatar_corners)
        {
            crate::ui::avatar::paint_forum(ui.painter(), &tex, r);
            crate::ui::avatar::paint_letter(ui.painter(), r, &row.name, egui::Color32::WHITE);
        }
    } else {
        call_log::avatar(ui, app, center, row.id, &row.name, size);
    }
    if t > 0. {
        let tint = color("activeButtonBg").gamma_multiply(t);
        ui.painter().circle_stroke(center, 28., (2., tint));
        let mark = center + vec2(20., 20.);
        ui.painter().circle_filled(mark, 11. * t, color("windowBg"));
        ui.painter().circle_filled(mark, 9. * t, tint);
        paint_icon(
            ui.painter(),
            &controls::check_icon(ui),
            Rect::from_center_size(mark, vec2(14., 10.) * t),
            color("activeButtonFg").gamma_multiply(t),
        );
    }
    let fg = color(if active {
        "windowActiveTextFg"
    } else {
        "windowFg"
    });
    let name = app.display_text(selected.unwrap_or(&row.name));
    let mut job =
        egui::text::LayoutJob::simple(name.into(), FontId::proportional(11.), fg, cell.width());
    job.halign = egui::Align::Center;
    job.wrap.max_rows = 2;
    job.wrap.break_anywhere = true;
    let text = ui.painter().layout_job(job);
    ui.painter().galley(center + vec2(0., 34.), text, fg);
    hit.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_dialog;
    use egui::{Event, PointerButton, Pos2};

    #[test]
    fn selecting_saved_messages_never_sends_and_escape_unwinds_reminder_first() {
        let ctx = egui::Context::default();
        let mut app = App::isolated(&ctx);
        app.account.id = 5;
        app.account.premium = true;
        app.chats = vec![test_dialog(7), test_dialog(5), test_dialog(489000)];
        app.drafts.insert(5, "Не отправлять".into());
        app.selected_chat = Some(7);
        let mut time = 0.;
        let mut frame = |app: &mut App, pos: Pos2, events: Vec<Event>| {
            time += 0.2;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(910., 760.))),
                    time: Some(time),
                    events: std::iter::once(Event::PointerMoved(pos))
                        .chain(events)
                        .collect(),
                    ..Default::default()
                },
                |ui| show(ui, app),
            );
            out.textures_delta.clear();
            out.shapes
                .into_iter()
                .filter_map(|s| {
                    if let egui::Shape::Text(t) = s.shape {
                        let w = if t.galley.job.halign == egui::Align::Center {
                            0.
                        } else {
                            t.galley.size().x * 0.5
                        };
                        Some((
                            t.galley.job.text.clone(),
                            t.pos + vec2(w, t.galley.size().y * 0.5),
                        ))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };
        let mut go = |app: &mut App, label: &str, button: Option<PointerButton>| {
            let at = pos2(50., 150.);
            frame(app, at, vec![]);
            let labels = frame(app, at, vec![]);
            let pos = labels
                .iter()
                .find_map(|(s, p)| (s == label).then_some(*p))
                .unwrap_or_else(|| panic!("missing {label} in {labels:?}"));
            if let Some(button) = button {
                frame(app, pos, vec![]);
                for pressed in [true, false] {
                    frame(
                        app,
                        pos,
                        vec![Event::PointerButton {
                            button,
                            pressed,
                            pos,
                            modifiers: Default::default(),
                        }],
                    );
                }
            } else {
                for pressed in [true, false] {
                    frame(
                        app,
                        pos,
                        vec![Event::Key {
                            key: Key::Escape,
                            physical_key: None,
                            repeat: false,
                            pressed,
                            modifiers: Default::default(),
                        }],
                    );
                }
            }
        };
        share_link(&mut app, "https://t.me/addemoji/example".into());
        go(&mut app, "Избранное", Some(PointerButton::Secondary));
        assert!(
            app.forwarding
                .picker
                .as_ref()
                .unwrap()
                .recipients()
                .is_empty()
        );
        go(&mut app, "Копировать ссылку", Some(PointerButton::Primary));
        assert!(app.status_notice.is_some() && app.forwarding.selecting());
        go(&mut app, "Избранное", Some(PointerButton::Primary));
        assert_eq!(app.forwarding.picker.as_ref().unwrap().recipients(), [5]);
        go(&mut app, "Отправить", Some(PointerButton::Secondary));
        go(&mut app, "Задать напоминание", Some(PointerButton::Primary));
        go(&mut app, "Время напоминания", None);
        assert_eq!(app.forwarding.picker.as_ref().unwrap().recipients(), [5]);
        go(&mut app, "Избранное", None);
        assert_eq!(app.drafts[&5], "Не отправлять");
        assert_eq!(app.selected_chat, Some(7));
        assert!(
            !app.forwarding.selecting()
                && app.forwarding.pending.is_empty()
                && app.sending.is_empty()
        );
    }

    #[test]
    fn updates_to_the_dialog_rail_do_not_retarget_pointer_presses() {
        let ctx = egui::Context::default();
        let mut app = App::isolated(&ctx);
        app.account.id = 5;
        app.chats = vec![test_dialog(7), test_dialog(8), test_dialog(9)];
        let mut order = HashMap::new();
        let mut rows = recipients::rows(&app, "", 0, &[]);
        keep_order(&mut rows, &mut order);
        drop(rows);
        app.chats.reverse();
        app.chats.insert(0, test_dialog(10));
        let mut rows = recipients::rows(&app, "", 0, &[]);
        keep_order(&mut rows, &mut order);
        assert_eq!(
            rows.iter().map(|r| r.id).collect::<Vec<_>>(),
            [5, 7, 8, 9, 10]
        );
    }

    #[test]
    fn nested_and_plain_destinations_are_not_conflated() {
        let ctx = egui::Context::default();
        let mut app = App::isolated(&ctx);
        app.account.id = 5;
        let mut picker = Picker::link("https://t.me/addemoji/example".into());
        let mut chat = test_dialog(-8);
        chat.forum = true;
        picker.pick_link(&mut app, 5, "Избранное".into(), None);
        picker.pick_link(&mut app, -8, "Тема".into(), Some(chat.clone()));
        assert!(picker.threads.is_some());
        assert_eq!(picker.recipients(), [5]);
        picker.threads = None;
        picker.select_thread(&mut app, chat.clone(), "Тематика".into(), Some(83), None);
        assert_eq!(picker.recipients(), [5, -8]);
        let Payload::Link(link) = &picker.payload else {
            panic!()
        };
        assert!(matches!(link.threads[&-8], Thread::Topic(83)));
        picker.pick_link(&mut app, -8, "Форум".into(), Some(chat));
        let Payload::Link(link) = &picker.payload else {
            panic!()
        };
        assert!(picker.threads.is_none() && !link.threads.contains_key(&-8));
        assert_eq!(picker.recipients(), [5]);
        assert_eq!(arrow(None, -1, 5), None);
        assert_eq!(arrow(Some(0), -1, 5), None);
        assert_eq!(arrow(Some(1), 30, 5), Some(4));
    }
}

#[test]
fn share_time_title_and_public_broadcast_url() {
    let mut chat = crate::app::test_dialog(42);
    chat.username = Some("Test8999".into());
    chat.broadcast = false;
    assert!(timed_url(&chat, 15, 10).is_empty());
    chat.broadcast = true;
    for (seconds, title, suffix) in [
        (0, "0:00", "0"),
        (5, "0:05", "5"),
        (123, "2:03", "2m3s"),
        (3664, "1:01:04", "1h1m4s"),
    ] {
        assert_eq!(timestamp_label(seconds), title);
        assert_eq!(
            timed_url(&chat, 15, seconds),
            format!("https://t.me/Test8999/15?t={suffix}")
        );
    }
    chat.username = None;
    assert!(timed_url(&chat, 15, 2).is_empty());
}
