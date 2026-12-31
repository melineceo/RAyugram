use crate::{
    app::{History, RAyugramApp},
    model::{Chat, Message},
    telegram::{
        Command,
        channel_tools::{DiscussionAuthor, DiscussionPage, DiscussionTarget, Page, Request},
    },
};
use eframe::egui;

pub(in crate::ui) mod calendar;
pub(super) use calendar::show as show_calendar;

pub(crate) struct Discussion {
    pub source: (i64, i32),
    pub target: Option<DiscussionTarget>,
    pub history: History,
    roots: Vec<Message>,
    pub count: i32,
    pub pending: Option<u64>,
    pub error: Option<String>,
    pub draft: String,
    focus: Option<i32>,
}

#[derive(Default)]
pub(crate) struct Search {
    pub author: Option<(i64, DiscussionAuthor)>,
    pub index: Option<usize>,
    pub waiting: Option<usize>,
    pub list: bool,
    pub focus: bool,
    pub(in crate::ui) field: crate::ui::multi_select::Selection,
    pinned_query: Option<(String, f64)>,
    submitted_queries: std::collections::HashSet<String>,
    authors: Option<Authors>,
}

impl Discussion {
    pub fn chat(&self) -> Option<&Chat> {
        self.target.as_ref().map(|target| &target.chat)
    }

    pub fn is_root(&self, id: i32) -> bool {
        self.roots.iter().any(|message| message.id == id)
    }

    pub(crate) fn messages_mut(&mut self) -> impl Iterator<Item = &mut Message> {
        self.roots.iter_mut().chain(&mut self.history.messages)
    }

    pub fn last_root(&self, id: i32) -> bool {
        self.roots.last().is_some_and(|root| root.id == id)
    }


    fn receive(&mut self, mut page: DiscussionPage, account: i64) {
        self.target = Some(page.target);
        self.count = page.count.max(0);
        if !page.roots.is_empty() {
            page.roots.sort_unstable_by_key(|message| message.id);
            self.roots = page.roots;
        }
        for message in &mut page.rows {
            message.reactions.set_self_peer_id(account);
            if let Some(target) = &self.target
                && message.reply_to.as_ref().is_some_and(|reply| {
                    reply.message_id == target.root
                        && reply.peer_id.is_none()
                        && reply.quote_text.is_none()
                })
            {
                message.reply_to = None;
            }
        }
        let first_page = !self.history.initialized;
        if first_page {
            self.history.insert_initial(page.rows, page.has_older);
        } else {
            self.history.prepend(page.rows, page.has_older);
        }
        if !self.history.has_older {
            for root in &mut self.roots {
                root.reactions.set_self_peer_id(account);
                if self.history.ids.insert(root.id) {
                    self.history.messages.push_front(root.clone());
                }
            }
            self.history
                .messages
                .make_contiguous()
                .sort_by_key(|message| (message.timestamp, message.id));
        }
    }

    pub fn update(&mut self, mut message: Message) -> bool {
        let Some(target) = &self.target else {
            return false;
        };
        if self.is_root(message.id) {
            if let Some(root) = self
                .history
                .messages
                .iter_mut()
                .find(|item| item.id == message.id)
            {
                message.sender.clone_from(&root.sender);
                message.sender_id = root.sender_id;
                message.sender_name_color = root.sender_name_color.clone();
                message.outgoing = false;
                message.reply_to = None;
                message.forwarded_from = None;
                message.replies = None;
                *root = message;
            }
            return false;
        }
        let exists = self.history.ids.contains(&message.id);
        let reply = message
            .reply_to
            .as_ref()
            .filter(|reply| reply.peer_id.is_none());
        if !exists
            && message.forum_topic_id != Some(target.root)
            && !reply.is_some_and(|reply| {
                reply.top_message_id == Some(target.root)
                    || reply.message_id == target.root
                    || self.history.ids.contains(&reply.message_id)
            })
        {
            return false;
        }
        if reply.is_some_and(|reply| reply.message_id == target.root && reply.quote_text.is_none())
        {
            message.reply_to = None;
        }
        self.history.push(message);
        if !exists {
            self.count = self.count.saturating_add(1);
        }
        !exists
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ReplyTo;
    use crate::ui::chats::tests::text_message;
    use grammers_session::types::{PeerAuth, PeerId, PeerRef};

    #[test]
    fn discussion_uses_linked_group_ids_and_keeps_its_draft_and_updates_isolated() {
        let mut app = RAyugramApp::isolated(&egui::Context::default());
        let channel = -1_000_000_000_041;
        let group = -1_000_000_000_042;
        app.selected_chat = Some(channel);
        app.drafts.insert(group, "group draft".into());
        open(&mut app, channel, 17);

        let target = DiscussionTarget {
            default_send_as: None,
            chat: crate::app::test_dialog(group),
            peer: PeerRef {
                id: PeerId::channel_unchecked(42),
                auth: PeerAuth::default(),
            },
            root: 53,
            rights: None,
            access: Default::default(),
            writable: true,
            available_reactions: None,
            reaction_limit: None,
            bot_commands: false,
        };
        let mut first = text_message(54);
        first.reply_to = Some(ReplyTo {
            message_id: 53,
            peer_id: None,
            top_message_id: None,
            manual_quote: false,
            quote_text: None,
            quote_entities: Vec::new(),
        });
        let thread = app.channel_tools.discussion.as_mut().unwrap();
        thread.receive(
            DiscussionPage {
                target,
                roots: vec![text_message(53)],
                rows: vec![first],
                media: Vec::new(),
                count: 1,
                has_older: false,
            },
            app.account.id,
        );

        assert_eq!(app.composer_topic(group), Some(53));
        assert!(app.message(group, 53).is_some());
        assert!(app.message(group, 54).unwrap().reply_to.is_none());

        app.insert_message(group, text_message(55));
        assert!(app.message(group, 55).is_none());
        let mut nested = text_message(56);
        nested.reply_to = Some(ReplyTo {
            message_id: 54,
            peer_id: None,
            top_message_id: Some(53),
            manual_quote: false,
            quote_text: None,
            quote_entities: Vec::new(),
        });
        app.insert_message(group, nested);
        assert_eq!(
            app.message(group, 56)
                .unwrap()
                .reply_to
                .as_ref()
                .unwrap()
                .message_id,
            54
        );
        assert_eq!(app.discussion(group).unwrap().count, 2);
        app.begin_reply(group, 56);
        app.set_composer_draft(group, "discussion draft".into());
        assert!(close(&mut app));
        assert!(app.compose_message.is_none());
        assert_eq!(app.drafts[&group], "group draft");
        open(&mut app, channel, 17);
        assert_eq!(
            app.channel_tools.discussion.as_ref().unwrap().draft,
            "discussion draft"
        );
    }
}

pub(crate) fn open(app: &mut RAyugramApp, chat: i64, post: i32) {
    close(app);
    let count = app
        .message(chat, post)
        .and_then(|message| message.replies.as_ref())
        .map_or(0, |reply| reply.count);
    let draft = app
        .channel_tools
        .discussion_drafts
        .remove(&(chat, post))
        .unwrap_or_default();
    app.channel_tools.discussion = Some(Discussion {
        source: (chat, post),
        target: None,
        history: History::default(),
        roots: Vec::new(),
        count,
        pending: None,
        error: None,
        draft,
        focus: None,

    });
    load(app, false);
}

pub(crate) fn close(app: &mut RAyugramApp) -> bool {
    let Some(mut thread) = app.channel_tools.discussion.take() else {
        return false;
    };
    if !thread.draft.is_empty() {
        app.channel_tools
            .discussion_drafts
            .insert(thread.source, std::mem::take(&mut thread.draft));
    }
    if let Some(chat) = thread.chat() {
        if app
            .compose_message
            .as_ref()
            .is_some_and(|(peer, _, _)| *peer == chat.id)
        {
            app.cancel_compose();
        }
        app.context.data_mut(|data| {
            data.remove::<std::collections::BTreeSet<i32>>(egui::Id::unique((
                "selected-chat-messages",
                chat.id,
            )));
        });
    }
    app.close_emoji_panel();
    app.voice.cancel_draft();
    app.chat_search_active = false;
    app.channel_tools.search = Search::default();
    app.chat_search.clear();
    app.set_global_search(None);
    app.watch_open_channel();
    true
}

pub(crate) fn load(app: &mut RAyugramApp, older: bool) {
    let token = app.next_request_id();
    let Some(thread) = app
        .channel_tools
        .discussion
        .as_mut()
        .filter(|thread| thread.pending.is_none())
    else {
        return;
    };
    let before = if older {
        if !thread.history.has_older {
            return;
        }
        let Some(oldest) = thread.history.messages.front() else {
            return;
        };
        oldest.id
    } else {
        0
    };
    if app.worker.is_none() {
        thread.error = Some("Подключение к Telegram недоступно".to_owned());
        return;
    }
    thread.pending = Some(token);
    thread.error = None;
    let (chat, post) = thread.source;
    let target = thread.target.clone();
    app.send(Command::ChannelTools {
        chat,
        token,
        request: Request::Comments {
            post,
            before,
            target,
        },
    });
}

pub(super) fn receive(app: &mut RAyugramApp, chat: i64, token: u64, result: Result<Page, String>) {
    let Some(thread) = app
        .channel_tools
        .discussion
        .as_mut()
        .filter(|thread| thread.source.0 == chat && thread.pending == Some(token))
    else {
        return;
    };
    thread.pending = None;
    match result {
        Ok(Page::Comments(page)) => {
            let first_page = !thread.history.initialized;
            thread.receive(page, app.account.id);
            let count = (thread.source, thread.count);
            let read = first_page
                && app
                    .ayu
                    .ghost_profile(app.account.id as u64)
                    .send_read_messages();
            let read_target = thread.target.as_ref().and_then(|target| {
                let last = thread
                    .history
                    .messages
                    .back()
                    .filter(|last| last.id > target.root)?;
                Some((target.chat.id, target.root, last.id))
            });
            if let Some(destination) = thread.chat().map(|group| group.id) {
                if first_page {
                    app.context.data_mut(|data| {
                        data.remove::<f32>(egui::Id::unique((
                            "history-content-height",
                            destination,
                        )));
                        data.insert_temp(
                            egui::Id::unique(("history-to-bottom", destination)),
                            true,
                        );
                    });
                }
                app.context.request_repaint();
            }
            let focus = thread.focus.zip(thread.chat().map(|chat| chat.id));
            update_count(app, count.0, count.1);
            if let Some((id, chat)) = focus {
                focus_message(app, chat, id);
            }
            if first_page {
                app.watch_open_channel();
            }
            if read && let Some((chat, topic, message)) = read_target {
                app.send(Command::ReadForumTopic {
                    chat,
                    topic,
                    message,
                });
            }
        }
        Err(error) => thread.error = Some(error),
        _ => {}
    }
}

pub(crate) fn focus_message(app: &mut RAyugramApp, chat: i64, message: i32) {
    let Some(thread) = app.channel_tools.discussion.as_mut() else {
        return;
    };
    if thread.history.ids.contains(&message) {
        thread.focus = None;
        app.focus_search_message(chat, message);
    } else if thread.history.has_older {
        thread.focus = Some(message);
        load(app, true);
    } else {
        thread.focus = None;
        app.status_notice = Some(("Сообщение не найдено".into(), std::time::Instant::now()));
    }
}

pub(crate) fn update_count(app: &mut RAyugramApp, (channel, post): (i64, i32), count: i32) {
    if let Some(post) = app
        .histories
        .get_mut(&channel)
        .and_then(|history| history.messages.iter_mut().find(|item| item.id == post))
        .and_then(|message| message.replies.as_mut())
    {
        post.count = count;
    }
}

#[derive(Default)]
struct Authors {
    query: String,
    due: Option<f64>,
    focus: bool,
    keyboard: Option<usize>,
    rows: Vec<DiscussionAuthor>,
    next: Option<i32>,
    pending: Option<u64>,
    error: Option<String>,
}

impl Search {
    // ComposeSearch::TopBar delays a newly typed query. Enter and returning to
    // a query already submitted in this box bypass the timer.
    pub(in crate::ui) fn pinned_ready(&mut self, query: &str, now: f64, submit: bool) -> f64 {
        if query.is_empty() || self.submitted_queries.contains(query) {
            self.pinned_query = None;
            return 0.;
        }
        let at = match &self.pinned_query {
            Some((q, at)) if q == query => *at,
            _ => {
                let at = now + 0.9; // config.h AutoSearchTimeout
                self.pinned_query = Some((query.to_owned(), at));
                at
            }
        };
        if submit || now >= at {
            self.pinned_query = None;
            self.submitted_queries.insert(query.to_owned());
            0.
        } else {
            at - now
        }
    }

    pub(crate) fn choosing_author(&self) -> bool {
        self.authors.is_some()
    }
}

pub(crate) fn open_authors(app: &mut RAyugramApp, chat: i64) {
    let mut authors = Authors{focus:true,..Default::default()};
    load_authors(app, chat, &mut authors, 0);
    app.channel_tools.search.authors = Some(authors);
}

fn load_authors(app: &mut RAyugramApp, chat: i64, authors: &mut Authors, offset: i32) {
    let token = app.next_request_id();
    authors.pending = Some(token);
    authors.error = None;
    if offset == 0 {
        authors.rows.clear();
        authors.next = None;
    }
    app.send(Command::ChannelTools {
        chat,
        token,
        request: Request::DiscussionAuthors {
            local: crate::ui::chats::author_candidates(app,authors.query.trim()),
            query: authors.query.trim().into(),
            offset,
        },
    });
}

pub(super) fn receives_authors(app: &RAyugramApp, chat: i64, token: u64) -> bool {
    (app.selected_chat == Some(chat) || app.discussion(chat).is_some())
        && app.channel_tools.search.authors.as_ref().is_some_and(|authors| authors.pending == Some(token))
}

pub(super) fn receive_authors(app: &mut RAyugramApp, page: Result<Page, String>) {
    let Some(authors) = app.channel_tools.search.authors.as_mut() else {
        return;
    };
    authors.pending = None;
    match page {
        Ok(Page::DiscussionAuthors(rows, next)) => {
            let mut seen=authors.rows.iter().map(|r|r.id).collect::<std::collections::HashSet<_>>();
            authors.rows.extend(rows.into_iter().filter(|row|seen.insert(row.id)));
            authors.next = next;
        }
        Err(error) => authors.error = Some(error),
        _ => {}
    }
}

pub(crate) fn show_authors(ui: &egui::Ui, app: &mut RAyugramApp, chat: i64) {
    use crate::ui::{
        assets, paint_icon,
        theme::{color, semibold},
        widgets,
    };
    use egui::{Align2, FontId, Rect, Sense, Vec2, vec2};
    let Some(mut authors) = app.channel_tools.search.authors.take() else {
        return;
    };
    let mut chosen = None;
    let mut next = None;
    let mut cancel = false;
    let mut changed = false;
    let now=ui.input(|i|i.time);
    if authors.due.is_some_and(|when|now>=when){
        authors.due=None;
        load_authors(app,chat,&mut authors,0);
    }
    let clear_escape=!authors.query.is_empty() && ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape));
    let group = app
        .discussion(chat)
        .and_then(|thread| {
            let target = thread.target.as_ref()?;
            Some(DiscussionAuthor {
                display: None,
                id: chat,
                title: target.chat.title.clone(),
                peer: target.peer,
                status: Some(("Группа".into(), false)),
            })
        })
        .filter(|group| {
            group
                .title
                .to_lowercase()
                .contains(&authors.query.trim().to_lowercase())
        });
    // PeerListController::boxHeightValue reserves boxMaxListHeight even for
    // a single result. The caption is outside the host's box layer.
    let mut body = ui.ctx().content_rect();
    body.min.y += crate::ui::window::CAPTION_HEIGHT;
    let width = (body.width() - 16.).clamp(190., 364.);
    let height = (body.height() - 22.).clamp(201., 48.+492.+54.);
    let size = vec2(width,height);
    let id = egui::Id::unique("discussion-search-author");
    let modal = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).constrain_to(body).default_size(size)
            .anchor(Align2::CENTER_CENTER,Vec2::ZERO))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6))
        .backdrop_color(color("layerBg"))
        .show(ui.ctx(), |ui| {
            ui.set_max_size(size);
            ui.spacing_mut().item_spacing.y = 0.;
            let (header, _) = ui.allocate_exact_size(vec2(width, 92.), Sense::hover());
            ui.painter().text(
                header.min + vec2(24., 24.),
                Align2::LEFT_CENTER,
                "Показать сообщения от",
                semibold(16.),
                color("boxTitleFg"),
            );
            let search = assets::load_adaptive_mask(
                ui.ctx(),
                "discussion-author-search",
                super::resource!("top_bar_search"),
            );
            paint_icon(
                ui.painter(),
                &search,
                Rect::from_min_size(header.min + vec2(15., 60.), Vec2::splat(22.)),
                color("menuIconFg"),
            );
            let mut input_rect=Rect::from_min_max(header.min+vec2(46.,48.),header.right_bottom()-vec2(16.,0.));
            if !authors.query.is_empty(){
                let clear=Rect::from_center_size(header.right_bottom()-vec2(22.,22.),Vec2::splat(44.));
                let hit=ui.interact(clear,id.with("clear"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                crate::ui::multi_select::cross(ui,clear.center(),1.,color(if hit.hovered(){"boxTitleCloseFgOver"}else{"boxTitleCloseFg"}));
                input_rect.max.x=clear.left();
                if clear_escape||hit.clicked(){
                    authors.query.clear();
                    authors.focus=true;
                    changed=true;
                }
            }
            let mut search_ui=ui.new_child(egui::UiBuilder::new().max_rect(input_rect));
            let input = search_ui.put(input_rect,
                egui::TextEdit::singleline(&mut authors.query)
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .align(Align2::LEFT_CENTER)
                    .hint_text("Поиск"),
            );
            ui.painter().hline(
                header.x_range(),
                header.bottom(),
                egui::Stroke::new(1., color("shadowFg")),
            );
            changed |= input.changed();
            if authors.focus {input.request_focus();authors.focus=false;}
            let count=authors.rows.len()+usize::from(group.is_some());
            let movement=ui.input_mut(|i|{
                if i.consume_key(egui::Modifiers::NONE,egui::Key::ArrowDown){1}
                else if i.consume_key(egui::Modifiers::NONE,egui::Key::ArrowUp){-1}
                else{0}
            });
            if changed || ui.input(|i|i.pointer.delta()!=Vec2::ZERO) {authors.keyboard=None;}
            if movement!=0 && count>0 {
                authors.keyboard=match (authors.keyboard,movement) {
                    (None,1)=>Some(0),
                    (Some(i),1)=>Some((i+1).min(count-1)),
                    (Some(i),_)=>i.checked_sub(1),
                    _=>None,
                };
                input.request_focus();
            }
            let accept=ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Enter));
            let scroll=crate::ui::scroll::vertical(ui,(id,authors.query.as_str()),false)
                .max_height(height-92.-54.)
                .auto_shrink([false,false])
                .show(ui, |ui| {
                    ui.add_space(10.);
                    for (index,author) in group.iter().chain(&authors.rows).enumerate() {
                        let (row, response) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::click());
                        let selected=authors.keyboard==Some(index);
                        if selected && movement!=0 {ui.scroll_to_rect(row,None);}
                        if accept && (selected || (authors.keyboard.is_none() && index==0 && !authors.query.is_empty())){
                            chosen=Some(author.clone());
                        }
                        if !ui.is_rect_visible(row) { continue; }
                        if selected || (authors.keyboard.is_none() && response.hovered()) {
                            ui.painter().rect_filled(row, 0., color("windowBgOver"));
                        }
                        app.request_avatar(author.id);
                        widgets::avatar(
                            ui,
                            Rect::from_center_size(
                                row.left_center() + vec2(37., 0.),
                                Vec2::splat(42.),
                            ),
                            app.avatar_for(author.id),
                            app.display_text(&author.title),
                            author.id,
                        );
                        let painter = ui.painter_at(row.shrink2(vec2(10., 0.)));
                        let label = painter.text(
                            row.min + vec2(74., 9.),
                            Align2::LEFT_TOP,
                            app.display_text(&author.title),
                            semibold(13.),
                            color("windowFg"),
                        );
                        if let Some(display) = author.display.as_deref() {
                            crate::ui::peer_info::member_badges(ui, app, display, label, row.right()-10.);
                        }
                        if let Some((status, online)) = &author.status {
                            painter.text(
                                row.min + vec2(74., 30.),
                                Align2::LEFT_TOP,
                                status,
                                FontId::proportional(13.),
                                color(if *online {
                                    "windowActiveTextFg"
                                } else {
                                    "windowSubTextFg"
                                }),
                            );
                        }
                        if response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            chosen = Some(author.clone());
                        }
                    }
                    if authors.pending.is_some() || authors.due.is_some() {
                        ui.vertical_centered(|ui|{ui.spinner();});
                    } else if let Some(error) = &authors.error {
                        ui.label(error);
                    } else if let Some(offset) = authors.next {
                        let (end, _) = ui.allocate_exact_size(vec2(width, 8.), Sense::hover());
                        if ui.is_rect_visible(end) {
                            next = Some(offset);
                        }
                    } else if authors.rows.is_empty() && group.is_none() {
                        ui.vertical_centered(|ui|{
                            ui.add_space(24.);
                            ui.colored_label(color("windowSubTextFg"),"Ничего не найдено");
                        });
                    }
                    ui.add_space(10.);
                });
            crate::ui::scroll::overlay(ui,&scroll,crate::ui::scroll::Kind::Dialogs);
            let (footer, _) = ui.allocate_exact_size(vec2(width, 54.), Sense::hover());
            if authors.next.is_some() || authors.rows.len()*56+20 > (height-146.) as usize {
                ui.painter().hline(footer.x_range(),footer.top(),egui::Stroke::new(1.,color("shadowFg")));
            }
            cancel = ui
                .put(
                    Rect::from_center_size(footer.right_center() - vec2(52., 0.), vec2(88., 34.)),
                    egui::Button::new(
                        egui::RichText::new("Отмена")
                            .size(14.)
                            .color(color("lightButtonFg")),
                    )
                    .frame(false),
                )
                .clicked();
        });
    if let Some(author) = chosen {
        app.channel_tools.search.author = Some((chat, author));
        app.channel_tools.search.focus = true;
    } else if !cancel && !modal.should_close() {
        if changed {
            authors.rows.clear();
            authors.pending=None;
            authors.next=None;
            authors.error=None;
            authors.due=None;
            if authors.query.trim().is_empty(){
                load_authors(app,chat,&mut authors,0);
            }else{
                // AddSpecialBoxSearchController::searchQuery / AutoSearchTimeout.
                authors.due=Some(now+0.9);
            }
        }else if let Some(offset)=next {
            load_authors(app,chat,&mut authors,offset);
        }
        if let Some(when)=authors.due{
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((when-now).max(0.)));
        }
        app.channel_tools.search.authors = Some(authors);
    } else {
        app.channel_tools.search.focus = true;
    }
}
