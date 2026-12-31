use std::time::Instant;
pub(in crate::ui) mod boost;
mod checklist;
pub(in crate::ui) mod fields;
pub(in crate::ui) mod poll;
pub(super) use poll::{footer_button as modal_footer_button,footer_button_style,footer_response};

mod archive;
use eframe::egui::{self, Align2, Vec2};

use super::{
    channel_tools,
    theme::{color, semibold},
};
use crate::{
    app::RAyugramApp,
    model::Chat,
    telegram::{
        Command,
        channel_settings::{
            Boost, BoostOptions, Call, ChecklistDraft,
            Manage, Page, PollDraft, Request,
        },
        channel_tools::{Page as ToolPage, Request as ToolRequest},
    },
};
pub(super) mod group;
mod invite;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Mode {
    Manage,
    Stories,
    Boost,
    Poll,
    Checklist,
    Call,
    Invite,
    ScheduleCall,
    Rtmp,
}

impl Mode {
    fn title(self, broadcast: bool) -> &'static str {
        match self {
            Mode::Manage if broadcast => "Редактировать канал",
            Mode::Manage => "Настройки группы",
            Mode::Stories => "Архив историй",
            Mode::Boost => "Голоса",
            Mode::Poll => "Новый опрос",
            Mode::Checklist => "Новый список",
            Mode::Call if broadcast => "Трансляция",
            Mode::Call => "Видеочат",
            Mode::Invite => "Добавить участников",
            Mode::ScheduleCall if broadcast => "Запланировать трансляцию",
            Mode::ScheduleCall => "Анонсировать видеочат",
            Mode::Rtmp => "Трансляция с помощью...",
        }
    }

    fn load(self) -> Option<Request> {
        match self {
            Mode::Manage => Some(Request::Manage),
            Mode::Stories => Some(Request::Stories(0)),
            Mode::Boost => Some(Request::Boost),
            Mode::Call | Mode::ScheduleCall => None,
            Mode::Invite => Some(Request::Group(crate::telegram::group_admin::Request::Contacts)),
            Mode::Rtmp => Some(Request::StreamCredentials),
            Mode::Poll => Some(Request::PollLimits),
            Mode::Checklist => Some(Request::ChecklistLimits),
        }
    }
}

#[derive(Default)]
pub(crate) struct State(Option<Panel>);

impl State {
    pub(crate) fn awaiting_report(&self, token: u64) -> bool {
        self.0.as_ref().and_then(|p| p.archive.report.as_ref())
            .is_some_and(|report| report.awaiting(token))
    }

    pub(super) fn archive_report(&mut self) -> Option<&mut super::message_report::Report> {
        self.0.as_mut()?.archive.report.as_mut()
    }

    pub(crate) fn reaction_search(&mut self, query: &crate::telegram::forum::IconQuery, result: &Result<crate::telegram::forum::IconSearch, String>) {
        if let Some(panel) = &mut self.0 {
            panel.group.reaction_search(query, result);
        }
    }
}

struct Panel {
    chat: i64,
    // Telegram appConfig is advisory. An in-flight limits query must not
    // lock the form or consume Escape as if a post were being sent.
    limits_request: Option<u64>,
    compose_target: Option<(i64,u64,Option<i32>,bool)>,
    calendar: Option<super::forwarding::schedule::When>,
    broadcast: bool,
    mode: Mode,
    pending: Option<u64>,
    error: Option<String>,
    changes: Option<(Manage, Manage)>,

    group: group::Panel,
    group_snapshot: Option<Manage>,
    editor: group::Editor,
    parent: Option<Box<Panel>>,
    archive: archive::State,
    boost: Option<Boost>,
    boost_reason: Option<boost::Reason>,
    boost_options: Option<BoostOptions>,
    boost_selected: Vec<i32>,
    poll: PollDraft,
    poll_form: poll::Form,
    checklist: ChecklistDraft,
    call: Option<Call>,
    stream_credentials: Option<(String, String)>,
    call_nonce: i32,
}

enum Action {
    Request(Request),
    Connect,
    Close,
    Section(channel_tools::Mode),
    Welcome,
    JoinRequests,
    Members,
    Exceptions,
    Removed,
    Linked(grammers_client::peer::Peer),
    CommunityProfile(grammers_client::peer::Peer),
    Premium,
    BoostBack,
    GroupBack,
    ShareLink(String),
    InviteQr { link:String, with_peer:bool },
    InviteAuthor(i64),
    Programs,
    Vote,
    AskBoost(boost::Reason),
    BoostStatistics,
    AppearanceWallpaper,
    Notice(String),
}

// TopBarWidget::groupCall and Window::FillVideoChatMenu. An existing call
// bypasses the creation menu, including the case where nobody has joined.
pub(super) fn call_button(app: &mut RAyugramApp, chat: &Chat,
    button: egui::Response, rights: crate::telegram::channel_tools::MenuRights) {
    use super::{assets::load_adaptive_mask, channel_tools::resource, history_menu};
    if rights.active_call || rights.empty_call {
        if button.clicked() { open(app, chat, Mode::Call); }
        return;
    }
    if !rights.manage_call { return; }
    let width = if chat.broadcast { 247. } else { 244. };
    egui::Popup::menu(&button)
        .open_memory(button.clicked().then_some(egui::SetOpenCommand::Toggle))
        .anchor(button.rect.right_top() + Vec2::new(20.,45.))
        .align(egui::RectAlign::BOTTOM_END)
        .width(width)
        .style(history_menu::menu_style)
        .frame(history_menu::history_popup_frame())
        .show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let entries = [
                (Mode::Call, "menu/start_stream", resource!("menu/start_stream"), if chat.broadcast {"Начать трансляцию"} else {"Начать видеочат"}),
                (Mode::ScheduleCall, "menu/reschedule", resource!("menu/reschedule"), Mode::ScheduleCall.title(chat.broadcast)),
                (Mode::Rtmp, "menu/start_stream_with", resource!("menu/start_stream_with"), Mode::Rtmp.title(chat.broadcast)),
            ];
            for (mode, name, masks, label) in entries {
                let icon = load_adaptive_mask(ui.ctx(), name, masks);
                if super::chats::menu_row_with_padding(ui, Some(&icon), label, color("windowFg"), 10.).clicked(){
                    open(app,chat,mode);
                    ui.close();
                }
            }
        });
}

pub(super) fn open(app: &mut RAyugramApp, chat: &Chat, mode: Mode) {
    open_inner(app,chat,mode,None);
}

pub(super) fn own_archive(app: &mut RAyugramApp) {
    if app.account.id <= 0 || app.ayu.disable_stories || app.ayu.streamer_mode {
        return;
    }
    let chat = Chat::saved(&app.account);
    open_inner(app, &chat, Mode::Stories, None);
    if let Some(panel) = &mut app.channel_settings.0 {
        panel.archive.own = true;
    }
}

pub(super) fn ad_requirements(app: &mut RAyugramApp, chat: &Chat, required: i32) {
    if app.channel_settings.0.is_none() && chat.broadcast {
        open(app, chat, Mode::Boost);
        if let Some(panel) = app.channel_settings.0.as_mut() {
            panel.boost_reason = Some(boost::Reason::Sponsored(required));
        }
    }
}

pub(super) fn open_profile_stories(app:&mut RAyugramApp,chat:&Chat,published:bool,side:bool){
    if !app.ayu.disable_stories && !app.ayu.streamer_mode{
        open_inner(app,chat,Mode::Stories,Some((published,side)));
    }
}

/// Synchronize the open grid with a successful change from the separate viewer.
/// The page cursor, cover textures and scroll position must survive this.
pub(super) fn story_changed(app:&mut RAyugramApp,peer:i64,id:i32,action:crate::telegram::stories::Action){
    use crate::telegram::{channel_settings::archive::{Action, Changed, Update}, stories::Action as ViewerAction};
    let change=match action {
        ViewerAction::Delete=>Action::Delete,
        ViewerAction::InProfile(show)=>Action::Profile(show),
        ViewerAction::HideSource(_)=>return,
    };
    let update=Update{ids:vec![id],action:change};
    let panel=app.channel_settings.0.as_mut().filter(|p|p.mode==Mode::Stories && p.chat==peer);
    if let Some(panel)=panel {
        panel.archive.sync_count(&mut app.peer_info,peer,&update);
        panel.archive.apply(&Changed{update,top:None});
    } else if change==Action::Delete {
        super::peer_info::sync_story_count(&mut app.peer_info,peer,-1,0);
    }
}

pub(super) fn profile_stories(root:&mut egui::Ui,app:&mut RAyugramApp,chat:i64,side:bool)->bool{
    if !app.channel_settings.0.as_ref().is_some_and(|p|!p.archive.inline && p.chat==chat && p.mode==Mode::Stories && p.archive.profile==Some(side)){
        return false;
    }
    let Some(mut panel)=app.channel_settings.0.take() else{return false};
    if archive::show(root,app,&mut panel){app.channel_settings.0=Some(panel);}
    true
}

// On one's own page the published gallery is part of the details scroll.
// The archive is a separate page, but both share the same real album editor.
pub(super) fn own_stories(ui:&mut egui::Ui, app:&mut RAyugramApp, chat:&Chat) {
    if chat.id!=app.account.id || chat.id<=0 || app.ayu.disable_stories || app.ayu.streamer_mode {return;}
    if app.channel_settings.0.is_none() {
        open_profile_stories(app,chat,true,false);
        if let Some(panel)=app.channel_settings.0.as_mut() {
            panel.archive.inline=true;
        }
    }
    if !app.channel_settings.0.as_ref().is_some_and(|p|p.archive.inline && p.chat==chat.id){return;}
    if let Some(mut panel)=app.channel_settings.0.take() && archive::inline(ui,app,&mut panel) {
        app.channel_settings.0=Some(panel);
    }
}

pub(super) fn own_child(root:&mut egui::Ui,app:&mut RAyugramApp) -> bool {
    if !app.channel_settings.0.as_ref().is_some_and(|p|p.archive.inline && p.chat==app.account.id){return false;}
    let Some(mut panel)=app.channel_settings.0.take() else{return false;};
    let child=archive::inline_child(root,app,&mut panel);
    app.channel_settings.0=Some(panel);
    child
}

fn open_inner(app: &mut RAyugramApp, chat: &Chat, mode: Mode, profile:Option<(bool,bool)>) {
    if matches!(mode, Mode::Call | Mode::ScheduleCall) {
        let active = channel_tools::menu_rights(app,chat.id).is_some_and(|r|r.active_call);
        super::calls::group(app,chat.id,chat.broadcast,!active,mode==Mode::ScheduleCall);
        return;
    }
    let mut panel = Panel {
        chat: chat.id,
        limits_request: None,
        compose_target:matches!(mode,Mode::Poll|Mode::Checklist).then(||(
            app.account.id,app.auth_generation,app.composer_topic(chat.id),app.scheduled.active(chat.id)
        )),
        calendar:None,
        broadcast: chat.broadcast,
        mode,
        pending: None,
        error: None,
        changes: None,

        group: Default::default(),
        group_snapshot: None,
        editor: Default::default(),
        parent: None,
        archive: archive::State::new((app.account.id, app.auth_generation)),
        boost: None,
        boost_reason: None,
        boost_options: None,
        boost_selected: Vec::new(),
        poll: PollDraft::default(),
        poll_form: Default::default(),
        checklist: ChecklistDraft::default(),
        call: None,
        stream_credentials: None,
        call_nonce: uuid::Uuid::new_v4().as_u128() as i32,
    };
    if mode == Mode::Invite {
        panel.group.screen = group::Screen::Invite;
    }
    if chat.broadcast {
        panel.poll.anonymous = true;
        panel.poll.open_answers = false;
    }
    panel.poll.silent = app.silent_posts(chat.id);
    panel.checklist.silent = panel.poll.silent;
    if let Some((published,side))=profile{
        panel.archive.profile=Some(side);
        panel.archive.own=chat.id>0 && chat.id==app.account.id;
        if published{panel.archive.album=Some(0);}
        let request=panel.archive.page(0);
        send(app,&mut panel,request);
    } else if let Some(request) = mode.load() {
        send(app, &mut panel, request);
    }
    app.channel_settings.0 = Some(panel);
}

pub(super) fn open_bot_poll(app: &mut RAyugramApp, chat: &Chat, quiz: Option<bool>) {
    open(app, chat, Mode::Poll);
    if let Some(panel) = app.channel_settings.0.as_mut() && let Some(quiz) = quiz {
        panel.poll_form.fixed_quiz = true;
        panel.poll_form.quiz = quiz;
        if quiz {
            panel.poll.open_answers = false;
            panel.poll.revoting = false;
        }
    }
}

fn compose_target(app: &RAyugramApp,chat:i64)->Option<crate::telegram::channel_settings::ComposeTarget>{
    let reply=app.compose_message.as_ref()
        .filter(|(id,_,mode)|*id==chat && *mode==crate::app::ComposeMode::Reply)
        .map(|(_,message,_)|message.id);
    let author=super::channel_tools::send_as::author(app,chat);
    // GENERAL produces reply_to_msg_id without a top_msg_id, just like an ordinary reply.
    let root=app.composer_topic(chat)
        .or_else(||(reply.is_some()||author.is_some()).then_some(crate::telegram::forum::GENERAL))?;
    Some(crate::telegram::channel_settings::ComposeTarget{root,reply,author})
}

fn send(app: &mut RAyugramApp, panel: &mut Panel, request: Request) {
    if panel.pending.is_some() {
        return;
    }
    if app.worker.is_none() {
        if matches!(request, Request::CheckUsername(_)) {
            panel.group.username.failed("Подключение к Telegram недоступно");
            return;
        }
        panel.error = Some("Подключение к Telegram недоступно".into());
        return;
    }
    let token = app.next_request_id();
    if let Request::CheckUsername(name) = &request {
        panel.group.username.started(token, name);
    } else if panel.group.invite.begin_read(&request, token) {
        // The contact picker stays cancellable during a remote search.
    } else if panel.group.pack_begin_read(&request,token) {
        // The picker owns this read. It can be closed while a lookup is in flight.
    } else if matches!(request, Request::PollLimits | Request::ChecklistLimits) {
        panel.limits_request = Some(token);
    } else {
        panel.pending = Some(token);
        panel.limits_request = None;
    }
    panel.error = None;
    app.send(Command::ChannelTools {
        chat: panel.chat,
        token,
        request: ToolRequest::Settings(request, compose_target(app,panel.chat)),
    });
}

pub(super) fn migrated(
    app:&mut RAyugramApp, chat:i64, group:&grammers_client::peer::Peer, error:&Option<String>,
) {
    app.channel_settings.0 = None;
    channel_tools::invalidate_details(app, chat);
    app.refresh_chats();
    if app.selected_chat == Some(chat) {
        app.peer_info = Default::default();
        app.open_discovered_peer(group);
    }
    if let Some(error) = error {
        app.global_error = Some(error.clone());
    }
}

fn update_links(panel: &mut Panel, page: &crate::telegram::channel_settings::usernames::Updated) {
    if let Some((before, draft)) = panel.changes.as_mut() {
        // Only the reorder and the confirmed toggle reached Telegram. A cancel
        // may still roll back all the other edits, including a pending rename.
        for data in [Some(&mut *draft), panel.group_snapshot.as_mut()]
            .into_iter()
            .flatten()
        {
            if data.public_name == before.public_name {
                data.public_name.clone_from(&page.editable);
            }
            data.usernames.names.clone_from(&page.names.names);
        }
        before.usernames.clone_from(&page.names);
        before.public_name.clone_from(&page.editable);
        panel.error = page
            .error
            .as_deref()
            .map(super::peer_info::public_links::error);
    }
}

pub(super) fn receive(
    app: &mut RAyugramApp,
    chat: i64,
    token: u64,
    result: &Result<ToolPage, String>,
) -> bool {
    if let Some(panel) = app.channel_settings.0.as_mut().filter(|p|p.chat==chat)
        && (panel.group.username.receive(token,result) || panel.group.pack_read(token,result)
            || panel.archive.receive_cover(&app.context, token, result)) {
        app.context.request_repaint();
        return true;
    }
    if let Some(panel) = app.channel_settings.0.as_mut().filter(|p| p.chat == chat)
        && panel.group.invite.finish_read(token, result, &mut panel.error)
    {
        app.context.request_repaint();
        return true;
    }
    let Some(panel) = app
        .channel_settings
        .0
        .as_mut()
        .filter(|panel| panel.chat == chat && (panel.pending == Some(token) || panel.limits_request == Some(token)))
    else {
        return false;
    };
    if panel.limits_request == Some(token) {
        panel.limits_request = None;
        match result {
            Ok(ToolPage::Settings(Page::PollLimits { answers, countries, names })) => {
                panel.poll_form.names(names);
                panel.poll.answer_limit = *answers;
                panel.poll.country_limit = *countries;
            }
            Ok(ToolPage::Settings(Page::ChecklistLimits(limits))) => panel.checklist.limits = *limits,
            _ => {} // Keep the same defaults as the appConfig fallback.
        }
        app.context.request_repaint();
        return true;
    }
    panel.pending = None;
    if let Some(reason) = panel.boost_reason {
        match result {
            Ok(ToolPage::Settings(Page::Boost(status))) => {
                // As in CheckBoostLevel, update the level hint on the existing
                // editor. A refresh must never apply a draft behind the dialog.
                if let Some((before, draft)) = &mut panel.changes {
                    before.level = status.level;
                    draft.level = status.level;
                }
                panel.group.refresh_level(status.level);
                if status.level < reason.level() {
                    let mut data = status.clone();
                    data.mine = 0;
                    panel.boost = Some(data);
                    return true;
                }
            }
            Err(error) => app.status_notice = Some((error.clone(), Instant::now())),
            _ => {}
        }
        panel.boost_reason = None;
        if matches!(reason,boost::Reason::Sponsored(_)) {
            app.channel_settings.0 = None;
            if let Ok(ToolPage::Settings(Page::Boost(status))) = result {
                super::peer_info::earned_level(app,chat,status.level);
            }
        }
        return true;
    }
    match result {
        Ok(ToolPage::Settings(Page::Manage(data))) => {
            panel.changes = Some((data.clone(), data.clone()));
            channel_tools::sync_members(app, chat, data.group.as_ref().and_then(|g| g.members));
        }
        Ok(ToolPage::Settings(Page::Usernames(page))) => {
            update_links(panel, page);
            channel_tools::invalidate_details(app,chat);
            app.send(Command::RefreshDialog(chat));
        }
        Ok(ToolPage::Settings(Page::Discussion(response))) => {
            group::discussion::loaded(panel,response);
        }
        Ok(ToolPage::Settings(Page::Migrated { group, error })) => {
            migrated(app, chat, group, error);
        }
        Ok(ToolPage::Settings(Page::Saved)) if panel.group.permissions_page() => {
            if let Some((original, draft))=panel.changes.as_mut()
                && let (Some(old),Some(new))=(original.group.as_mut(),draft.group.as_ref())
            {
                old.restrictions.clone_from(&new.restrictions);
            }
            panel.group=Default::default();
            panel.group_snapshot=None;
            channel_tools::invalidate_details(app,chat);
            app.send(Command::RefreshDialog(chat));
        }
        Ok(ToolPage::Settings(Page::Saved)) => {
            if panel.changes.as_ref().is_some_and(|(_, draft)| draft.photo.is_some()) {
                app.avatars.remove(&chat);
                app.fallback_avatars.remove(&chat);
            }
            app.channel_settings.0 = None;
            channel_tools::invalidate_details(app, chat);
            app.send(Command::RefreshDialog(chat));
        }
        Ok(ToolPage::Settings(Page::Group(crate::telegram::group_admin::Page::Deleted))) => {
            app.channel_settings.0 = None;
            app.close_chat();
            app.refresh_chats();
        }
        Ok(ToolPage::Settings(Page::Group(result @ (crate::telegram::group_admin::Page::Changed
            | crate::telegram::group_admin::Page::CommunityRequestSent
            | crate::telegram::group_admin::Page::CommunityPhotoFailed))))
            if panel.group.screen==group::Screen::Communities => {
            use crate::telegram::{group_admin::Page as Response,settings_security::labels::tr};
            let notice=match result {
                Response::CommunityPhotoFailed=>"Сообщество создано. Не удалось загрузить фотографию.",
                Response::CommunityRequestSent=>tr("lng_community_request_sent","Заявка отправлена администраторам сообщества."),
                _=>panel.group.community.success(super::peer_info::community::Kind::chat(panel.broadcast)),
            };
            app.channel_settings.0=None;
            channel_tools::invalidate_details(app, chat);
            app.send(Command::RefreshDialog(chat));
            app.status_notice=Some((notice.to_owned(),Instant::now()));
            app.context.request_repaint();
        }
        Ok(ToolPage::Settings(Page::Group(crate::telegram::group_admin::Page::Appearance(
            crate::telegram::group_admin::appearance::Page::SavedPack {
                kind: crate::telegram::group_admin::appearance::packs::Kind::Stickers, ..
            },
        )))) |
        Ok(ToolPage::Settings(Page::Group(crate::telegram::group_admin::Page::Changed))) => {
            panel.group.apply_saved(panel.changes.as_mut());
            panel.group_snapshot = None;
            panel.group = Default::default();
            panel.editor.refocus_title();
            // The admin may still have unsaved edits in the main box.
            app.send(Command::RefreshDialog(chat));
            app.context.request_repaint();
        }

        Ok(ToolPage::Settings(Page::Group(crate::telegram::group_admin::Page::Appearance(
            crate::telegram::group_admin::appearance::Page::Saved(style),
        )))) => {
            if let Some((original, draft)) = &mut panel.changes {
                for settings in [original, draft] {
                    settings.name_color = style.name;
                    settings.profile_color = style.profile;
                }
            }
            panel.group = Default::default();
            panel.editor.refocus_title();
            app.send(Command::RefreshDialog(chat));
            app.context.request_repaint();
        }

        Ok(ToolPage::Settings(Page::Group(page @ crate::telegram::group_admin::Page::Invited { missing, .. }))) => {
            panel.group.receive(page);
            let complete = missing.is_empty();
            if !complete {
                panel.error = Some(format!(
                    "Не удалось добавить участников ({0}). Можно отправить им пригласительную ссылку.",
                    missing.len()
                ));
            }
            if complete {
                if panel.mode == Mode::Invite {
                    app.channel_settings.0 = panel.parent.take().map(|parent| *parent);
                } else {
                    panel.group = Default::default();
                    panel.editor.refocus_title();
                }
            }
            app.send(Command::RefreshDialog(chat));
        }
        Ok(ToolPage::Settings(Page::Group(page))) => {
            use crate::telegram::group_admin::{Page as AdminPage, invite_links::Page as LinksPage};
            let own_invites = panel.group.self_invites();
            if let Some((original, draft)) = &mut panel.changes {
                for settings in [original, draft] {
                    if let Some(group) = &mut settings.group {
                        match page {
                            AdminPage::InviteLinks(LinksPage::List { active, .. }) if own_invites => {
                                if let (Some(total),Some(previous))=(settings.all_invites,group.invite_count) {
                                    settings.all_invites=Some((total-previous).max(0).saturating_add(active.count));
                                }
                                group.invite_count=Some(active.count);
                                if let Some(link)=active.rows.iter().find(|i|i.permanent && !i.revoked){
                                    settings.primary_invite=Some(link.clone());
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            panel.group.receive(page);
        }
        Ok(ToolPage::Settings(Page::Stories(batch))) => panel.archive.received_archive(batch),
        Ok(ToolPage::Settings(Page::Publications(list))) => panel.archive.publications(list),
        Ok(ToolPage::Settings(Page::AlbumSaved(saved))) => panel.archive.saved(saved),
        Err(error) if panel.mode == Mode::Stories && panel.archive.failed_edit(error) => {
            app.status_notice=Some((error.clone(),Instant::now()));
        }
        Ok(ToolPage::Settings(Page::StoriesChanged(change))) => {
            panel.archive.sync_count(&mut app.peer_info,chat,&change.update);
            panel.archive.apply(change);
            if let Some(text) = archive::notice(&change.update) {
                app.status_notice = Some((text, Instant::now()));
            }
        }
        Err(error) if panel.mode == Mode::Stories && panel.archive.changing => {
            panel.archive.changing = false;
            panel.archive.reload = true;
            app.status_notice = Some((error.clone(), Instant::now()));
        }
        Ok(ToolPage::Settings(Page::Boost(data))) => {
            let mut data = data.clone();
            if data.features.is_none() {
                if let Some(old) = panel.boost.take() {
                    if data.mine > old.mine {
                        let notice = boost::success_message(panel, data.mine - old.mine);
                        app.status_notice = Some((notice, Instant::now()));
                    }
                    data.features = old.features;
                }
            }
            panel.boost = Some(data);
            panel.boost_options = None;
            panel.boost_selected.clear();
        }
        Ok(ToolPage::Settings(Page::BoostOptions(options))) => {
            panel.boost_options = Some(options.clone());
            panel.boost_selected.clear();
        }
        Ok(ToolPage::Settings(Page::Call(data))) => panel.call = Some(data.clone()),
        Ok(ToolPage::Settings(Page::StreamCredentials { url, key })) => {
            panel.stream_credentials = Some((url.clone(), key.clone()));
        }
        Ok(ToolPage::Settings(Page::Published(message))) => {
            let label = if panel.mode == Mode::Checklist {
                "Список создан"
            } else {
                "Опрос опубликован"
            };
            app.channel_settings.0 = None;
            app.insert_message(chat, message.clone());
            app.context.data_mut(|data| {
                data.insert_temp(egui::Id::unique(("history-to-bottom", chat)), true)
            });
            app.send(Command::RefreshDialog(chat));
            app.status_notice = Some((label.into(), Instant::now()));
        }
        Err(error) => panel.error = Some(error.clone()),
        Ok(_) => {}
    }
    true
}

pub(super) fn poll_preview(app:&mut RAyugramApp,token:u64,result:&Result<Option<Box<crate::model::WebPagePreview>>,()>)->bool{
    let Some(panel)=app.channel_settings.0.as_mut().filter(|panel|panel.mode==Mode::Poll) else{return false;};
    if panel.poll_form.attachments.received(token,result) {
        app.context.request_repaint();
        return true;
    }
    false
}

pub(super) fn join_request_count(app:&mut RAyugramApp, chat:i64, count:i32) {
    if let Some(panel)=app.channel_settings.0.as_mut().filter(|p|p.chat==chat)
        && let Some((before, draft))=panel.changes.as_mut() {
        for data in [Some(before),Some(draft),panel.group_snapshot.as_mut()].into_iter().flatten(){
            if let Some(group)=data.group.as_mut(){group.join_requests=count.max(0);}
        }
        app.context.request_repaint();
    }
}

pub(super) fn inviting(app:&RAyugramApp) -> bool {
    app.channel_settings.0.as_ref().is_some_and(|panel| panel.mode == Mode::Invite)
}

// AddParticipantsBoxController replaces the participant picker and its
// parent layers with the permanent invitation. Keep an unsaved local edit.
fn close_invitation(app: &mut RAyugramApp, panel: &mut Panel) {
    channel_tools::admins::close_roster(app, panel.chat);
    app.channel_settings.0 = panel.parent.take().map(|p| *p).filter(|p| {
        p.mode != Mode::Manage || p.chat != panel.chat || p.pending.is_some()
            || p.changes.as_ref().is_some_and(|(before, draft)| {
                !crate::telegram::channel_settings::Changes::between(before, draft).is_empty()
            })
    });
}

pub(super) fn invite_from_list(app:&mut RAyugramApp, id:i64) -> bool {
    let Some(chat) = app.chats.iter().chain(&app.archived_chats)
        .find(|chat|chat.id==id).cloned().or_else(||super::peer_info::linked_chat(app,id))
        else {return false};
    let parent = app.channel_settings.0.take();
    open(app,&chat,Mode::Invite);
    if let Some(invite) = app.channel_settings.0.as_mut(){
        invite.parent=parent.map(Box::new);
        true
    }else{
        app.channel_settings.0=parent;
        false
    }
}

pub(super) fn show(root: &mut egui::Ui, app: &mut RAyugramApp) {
    if channel_tools::participants_open(app) && !inviting(app) { return; }
    if (app.peer_qr.is_some() || app.forwarding.selecting())
        && app.channel_settings.0.as_ref().is_some_and(|p| matches!(p.mode, Mode::Manage | Mode::Invite)) { return; }
    let Some(mut panel) = app.channel_settings.0.take() else {
        return;
    };
    if let Some(side)=panel.archive.profile{
        if app.ayu.disable_stories || app.ayu.streamer_mode {return;}
        // The profile renders this section in its own modal or right column.
        if (side && app.profile_side.visible && app.selected_chat==Some(panel.chat))
            || (!side && app.peer_info.chat==Some(panel.chat)){
            app.channel_settings.0=Some(panel);
        }
        return;
    }
    let checking_ads = matches!(panel.boost_reason, Some(boost::Reason::Sponsored(_)));
    if checking_ads && panel.pending.is_some() {
        app.channel_settings.0 = Some(panel);
        return;
    }
    if app.selected_chat != Some(panel.chat) && app.forum.chat != Some(panel.chat) && app.discussion(panel.chat).is_none()
        && !(panel.mode == Mode::Stories && panel.archive.own && panel.chat == app.account.id)
        && !((checking_ads || matches!(panel.mode, Mode::Manage | Mode::Invite | Mode::Stories))
            && app.peer_info.chat == Some(panel.chat))
    {
        return;
    }
    if panel.mode == Mode::Stories {
        if archive::show(root, app, &mut panel) {
            app.channel_settings.0 = Some(panel);
        }
        return;
    }
    if let Some(target)=panel.compose_target{
        if target!=(app.account.id,app.auth_generation,app.composer_topic(panel.chat),app.scheduled.active(panel.chat)){return;}
        if let Some(when)=&mut panel.calendar{
            use super::{chats::scheduled,forwarding::schedule::Decision};
            use crate::telegram::scheduled::Body;
            match when.show(root,app){
                Decision::Cancel=>panel.calendar=None,
                Decision::Stay=>{},
                Decision::Send(opts)=>{
                    let body=match panel.mode{
                        Mode::Poll=>Body::Poll(panel.poll.clone()),
                        Mode::Checklist=>Body::Checklist(panel.checklist.clone()),
                        _=>return
                    };
                    if scheduled::publish(app,panel.chat,body,opts){return;}
                    panel.calendar=None;
                    panel.error=Some("Не удалось запланировать отправку.".into());
                }
            }
            app.channel_settings.0=Some(panel);
            return;
        }
    }
    if panel.mode == Mode::Poll && poll::nested(root,app,&mut panel){
        app.channel_settings.0=Some(panel);
        return;
    }
    if panel.mode==Mode::Manage && panel.group.screen==group::Screen::Communities {
        use super::peer_info::community::{Event,Kind,Subject};
        let Some((original,_))=panel.changes.as_ref() else{return;};
        let Some(linked)=original.group.as_ref().and_then(|g|g.community) else{return;};
        let subject=Subject{kind:Kind::chat(panel.broadcast),linked,name:&original.title};
        match panel.group.community.show(root,app,panel.chat,subject,panel.pending.is_some(),&mut panel.error) {
            Event::Stay=>{},
            Event::Back=>{
                panel.group=Default::default();
                panel.group_snapshot=None;
                panel.error=None;
            },
            Event::Dismiss=>return,
            Event::Send(request)=>send(app,&mut panel,Request::Group(request)),
        }
        app.channel_settings.0=Some(panel);
        return;
    }
    if panel.mode == Mode::Manage && (panel.group.invite_date(root) || panel.group.discussion_overlay(root,app)) {
        app.channel_settings.0=Some(panel);
        return;
    }
    if panel.mode == Mode::Manage && panel.group.screen == group::Screen::Main
        && let Some((_, draft)) = &mut panel.changes
        && panel.editor.overlay(root, app, &mut draft.photo) {
        app.channel_settings.0 = Some(panel);
        return;
    }
    let body = super::window::body_rect(root);
    let ctx = root.ctx();
    let asking = panel.boost_reason.filter(|_| panel.boost.is_some());
    let id = egui::Id::unique(("channel-settings", panel.chat, panel.mode, panel.group.screen, panel.group.invite.layer(), asking));
    let title = panel.mode.title(panel.broadcast);
    let mut action = None;
    let modal = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .constrain_to(body)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
        )
        .frame(
            egui::Frame::new()
                .fill(color("boxBg"))
                .corner_radius(6.)
                .inner_margin(egui::Margin::same(
                    if matches!(panel.mode, Mode::Poll | Mode::Boost | Mode::Checklist | Mode::Invite | Mode::Manage) {
                        0
                    } else {
                        20
                    },
                )),
        )
        .backdrop_color(color("layerBg"))
        .show(ctx, |ui| {
            if let Some((reason, data)) = panel.boost_reason.zip(panel.boost.as_ref()) {
                ui.set_width(364.0_f32.min((body.width() - 20.).max(100.)));
                action = boost::show_request(ui, data, reason, panel.broadcast, body.height());
                return;
            }
            if panel.mode == Mode::Poll {
                ui.set_width(364.0_f32.min((body.width() - 20.).max(100.)));
                action = poll::show(ui, app, &mut panel, body.height());
                return;
            }
            if panel.mode == Mode::Checklist {
                ui.set_width(364.0_f32.min((body.width() - 20.).max(100.)));
                action = checklist::show(ui, app, &mut panel, body.height());
                return;
            }
            if panel.mode == Mode::Boost {
                ui.set_width(364.0_f32.min((body.width() - 20.).max(100.)));
                action = boost::show(ui, app, &mut panel, body.height());
                return;
            }
            if matches!(panel.mode, Mode::Manage | Mode::Invite) {
                ui.set_width(panel.group.preferred_width().min((body.width() - 20.).max(100.)));
                action = group::show(ui, app, &mut panel, body.height());
                return;
            }
            ui.set_width(352_f32.min((body.width() - 60.).max(100.)));
            ui.label(
                egui::RichText::new(title)
                    .font(semibold(16.))
                    .color(color("boxTitleFg")),
            );
            ui.add_space(10.);
            let available = !panel.pending.is_some();
            egui::ScrollArea::vertical()
                .max_height((body.height() - 142.).clamp(100., 510.))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.add_enabled_ui(available, |ui| {
                        action = match panel.mode {
                            Mode::Stories => unreachable!("handled by the archive layer"),
                            Mode::Boost => None,
                            Mode::Manage | Mode::Poll | Mode::Checklist | Mode::Invite => None,
                            Mode::Call | Mode::ScheduleCall => unreachable!("handled by calls::group"),
                            Mode::Rtmp => stream(ui, &mut panel),
                        };
                    });
                });
            if panel.pending.is_some() {
                ui.spinner();
            } else if let Some(error) = &panel.error {
                ui.colored_label(color("attentionButtonFg"), error);
                if panel.changes.is_none() && !matches!(panel.mode, Mode::Poll) {
                    if let Some(request) = panel.mode.load()
                        && button(ui, "Повторить", true)
                    {
                        action = Some(Action::Request(request));
                    }
                }
            }
            ui.add_space(8.);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if matches!(panel.mode, Mode::Manage | Mode::Poll) {
                    "Отмена"
                } else {
                    "Закрыть"
                };
                if button(ui, label, panel.pending.is_none()) {
                    action = Some(Action::Close);
                }
            });
        });

    // ModalResponse consumes Escape. Check it once, then dismiss the
    // uppermost editor, even when the first match guard doesn't apply.
    if asking.is_some() {
        if matches!(action, Some(Action::BoostStatistics)) {
            super::peer_info::show_boost_statistics(app, panel.chat);
            return;
        }
        if matches!(action, Some(Action::Close)) || modal.should_close() {
            if checking_ads { return; }
            panel.boost_reason = None;
            panel.boost = None;
        } else if let Some(Action::Notice(text)) = action {
            app.status_notice = Some((text, Instant::now()));
        }
        app.channel_settings.0 = Some(panel);
        return;
    }
    let dismiss_appearance = panel.group.choosing_emoji()
        && ctx.input(|input| input.key_pressed(egui::Key::Escape));
    let close = if panel.mode == Mode::Poll {
        let overlay = poll::overlay(root,app,&mut panel);
        !overlay && !panel.poll_form.fields.formatting_open() && modal.should_close()
    }else if panel.mode==Mode::Manage && panel.group.appearance_overlay(root, app, &mut panel.error) {
        // Escape from the emoji panel also dismisses EditPeerColorBox.
        // A click outside the panel only dismisses the panel.
        if dismiss_appearance && !panel.group.choosing_emoji() {
            panel.pending = None;
            action = Some(Action::GroupBack);
        }
        false
    }else{modal.should_close()};
    let close = close && !panel.group.handles_dismissal(close);
    match action {
        Some(Action::Request(Request::Poll(_)|Request::Checklist(_))) if panel.compose_target.is_some_and(|t|t.3)=>{
            let (poll,checklist)=super::chats::scheduled::forms(app,panel.chat);
            if (panel.mode==Mode::Poll && poll)||(panel.mode==Mode::Checklist&&checklist){
                panel.calendar=Some(super::forwarding::schedule::When::new(app,&[panel.chat]));
            }
        }
        Some(Action::Request(request)) => send(app, &mut panel, request),
        Some(Action::Connect) => {
            super::calls::group(app,panel.chat,panel.broadcast,false,false);
            return;
        }
        Some(Action::Exceptions) => channel_tools::show_exceptions(app, panel.chat),
        Some(Action::Removed) => channel_tools::show_removed(app, panel.chat),
        Some(Action::Members) => channel_tools::show_members(app, panel.chat, panel.broadcast),
        Some(Action::Welcome) => {
            if panel.changes.as_ref().and_then(|(data,_)|data.group.as_ref()).and_then(|group|group.welcome).is_some(){
                channel_tools::open_welcome(app,panel.chat);
                return;
            }
        }
        Some(Action::Section(mode)) => {
            channel_tools::open(app, panel.chat, mode);
            if mode == channel_tools::Mode::Log { return; }
        }
        Some(Action::JoinRequests) => {
            super::peer_info::join_requests::open(app,panel.chat,panel.broadcast);
            return;
        }
        Some(Action::InviteAuthor(id))=>{
            if let Some(chat)=app.chats.iter().chain(&app.archived_chats).find(|c| c.id==id).cloned(){
                super::peer_info::open_link(app,chat);
            }else{
                super::peer_info::open(app,id);
            }
            return;
        }
        Some(Action::CommunityProfile(peer))=>{
            let title=crate::telegram::peer_info::title(&peer);
            super::peer_info::open_link(app,crate::telegram::discovery_chat(&peer,title));
            return;
        }
        Some(Action::Linked(peer)) => {
            app.open_discovered_peer(&peer);
            return;
        }
        Some(Action::Premium) => {
            app.open_settings(super::SettingsPage::Premium);
            return;
        }
        Some(Action::Programs) => {
            if let Some((original, _)) = &panel.changes {
                super::settings_store::open_channel_programs(app, original.peer);
            }
        }
        Some(Action::Notice(message)) => {
            app.status_notice = Some((message, Instant::now()));
            app.context.request_repaint();
        }
        Some(Action::AppearanceWallpaper) => super::wallpapers::open_peer(app, panel.chat),
        Some(Action::AskBoost(reason)) => {
            if panel.pending.is_none() {
                send(app, &mut panel, Request::Boost);
                panel.boost_reason = panel.pending.map(|_| reason);
            }
        }
        Some(Action::BoostStatistics) => {
            super::peer_info::show_boost_statistics(app, panel.chat);
            return;
        }
        Some(Action::Vote) => {
            if let Some(chat) = app.chats.iter().chain(&app.archived_chats)
                .find(|chat| chat.id == panel.chat).cloned()
            {
                open(app, &chat, Mode::Boost);
                if let Some(boost) = &mut app.channel_settings.0 {
                    boost.parent = Some(Box::new(panel));
                }
                return;
            }
        }
        Some(Action::BoostBack) => {
            panel.boost_options = None;
            panel.boost_selected.clear();
            panel.error = None;
        }
        Some(Action::GroupBack) if panel.mode == Mode::Invite => {
            app.channel_settings.0 = panel.parent.take().map(|parent| *parent);
            return;
        }
        Some(Action::ShareLink(link)) => super::forwarding::share_link(app,link),
        Some(Action::InviteQr{link,with_peer})=>{
            let chat=with_peer.then(||app.chats.iter().chain(&app.archived_chats).find(|c|c.id==panel.chat)
                .cloned().or_else(||super::peer_info::linked_chat(app,panel.chat))).flatten();
            if let Some(chat)=chat{
                super::peer_qr::invitation(app,&chat,&link);
            }else if !app.ayu.streamer_mode {
                super::peer_qr::folder_invite(app,&link);
            }
        }
        Some(Action::GroupBack) => {
            panel.group = Default::default();
            panel.editor.refocus_title();
            panel.group_snapshot = None;
            panel.error = None;
        }
        None if close && panel.mode == Mode::Invite
            && panel.pending.is_none() && panel.group.close_link_overlay() => {
            panel.error = None;
        }
        None | Some(Action::Close)
            if (close || matches!(action, Some(Action::Close)))
                && panel.mode == Mode::Invite && panel.group.invite.link_open
                && panel.pending.is_none() => {
            close_invitation(app, &mut panel);
            return;
        }
        Some(Action::Close) => {
            app.channel_settings.0 = panel.parent.take().map(|parent| *parent);
            return;
        }
        None if close
            && panel.pending.is_none()
            && panel.mode != Mode::Invite
            && panel.group.has_subpage() => {
            if panel.group.close_link_overlay() {
                panel.error=None;
            }else{
                panel.group = Default::default();
                panel.editor.refocus_title();
                if let Some((_, draft)) = panel.changes.as_mut()
                    && let Some(snapshot) = panel.group_snapshot.take()
                {
                    *draft = snapshot;
                }
                panel.error = None;
            }
        }
        None if close
            && panel.pending.is_none()
            && panel.boost_options.is_some() =>
        {
            panel.boost_options = None;
            panel.boost_selected.clear();
            panel.error = None;
        }
        None if close
            && panel.pending.is_none()
            && (panel.mode != Mode::Poll
                || (0..panel.poll.answers.len()).all(|index| !panel.poll.answer_used(index))) =>
        {
            app.channel_settings.0 = panel.parent.take().map(|parent| *parent);
            return;
        }
        None => {}
    }
    app.channel_settings.0 = Some(panel);
}

fn button(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
    ui.add_enabled(
        enabled,
        egui::Button::new(
            egui::RichText::new(label)
                .font(semibold(14.))
                .color(color("lightButtonFg")),
        )
        .frame(false)
        .min_size(Vec2::new(20., 32.)),
    )
    .clicked()
}


fn stream(ui: &mut egui::Ui, panel: &mut Panel) -> Option<Action> {
    if panel.call.as_ref().is_some_and(|v|v.live) {
        return button(ui, "Присоединиться", true).then_some(Action::Connect);
    }
    let (url, key) = panel.stream_credentials.as_ref()?;
    ui.label("Скопируйте адрес сервера и ключ в программу для трансляций.");
    ui.label("Адрес сервера");
    ui.label(url);
    if button(ui, "Скопировать адрес", true) {
        ui.ctx().copy_text(url.clone());
    }
    ui.label("Ключ трансляции");
    if button(ui, "Скопировать ключ", true) {
        ui.ctx().copy_text(key.clone());
    }
    button(ui, "Начать трансляцию", true).then(|| {
        Action::Request(Request::StartCall {
            title: String::new(),
            date: None,
            nonce: panel.call_nonce,
            rtmp: true,
        })
    })
}
