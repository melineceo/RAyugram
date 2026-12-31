//! Folder actions shared by the vertical rail, strip and Settings::Folders.
use super::*;
use crate::telegram::filters::{ALL_CHATS_FILTER_ID, ChatFilter};
use crate::ui::{SettingsPage, chats, dialog_quick, history_menu};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Default)]
pub(crate) struct State {
    pub(crate) standalone: bool,
    pending: BTreeMap<i32, Removal>,
    submitting: HashMap<u64, i32>,
    suggestions: Option<(u64, Removal)>,
    confirm: Option<Confirm>,
    read_queue: VecDeque<i64>,
}

#[derive(Clone)]
struct Removal {
    filter: ChatFilter,
    list: Vec<i64>,
    selected: BTreeSet<i64>,
    defer: bool,
}

enum Confirm {
    Remove(Removal),
    Select(Removal),
    Read(i32, Vec<i64>),
    ReadArchive(Vec<i64>),
}

pub(crate) enum Action {
    Setup,
    Edit(i32),
    Mark(i32),
    Remove(i32),
    Restore(i32),
}

impl State {
    pub(crate) fn owns(&self, token: u64) -> bool {
        self.suggestions.as_ref().is_some_and(|(n, _)| *n == token)
            || self.submitting.contains_key(&token)
    }
    pub(crate) fn removed(&self, id: i32) -> bool {
        self.pending.contains_key(&id) || self.submitting.values().any(|v| *v == id)
    }
    pub(crate) fn can_restore(&self, id: i32) -> bool {
        self.pending.contains_key(&id)
    }
    pub(crate) fn modal(&self) -> bool {
        self.confirm.is_some()
    }
}

fn unread(app: &RAyugramApp, id: i32) -> impl Iterator<Item = (i64, i32)> + '_ {
    let filter = app.filters.iter().find(|f| f.id == id);
    app.chats
        .iter()
        .chain(app.archived_chats.iter().filter(move |_| id != 0))
        .filter_map(move |c| {
            let d = app.filter_dialogs.get(&c.id)?;
            if d.has_unread() || d.has_mention() {
                (id == 0 || filter?.contains(d)).then_some((c.id, d.unread_count.max(0)))
            } else {
                None
            }
        })
}

/// MarkAsReadMenu::AddChatListAction uses the archive's own unread state,
/// regardless of whether muted messages are included in the window badge.
pub(in crate::ui) fn mark_archive(app: &mut RAyugramApp) {
    if app.ayu.streamer_mode { return; }
    let peers = app.archived_chats.iter().filter_map(|chat| {
        let fields = app.filter_dialogs.get(&chat.id)?;
        (fields.has_unread() || fields.has_mention()).then_some(chat.id)
    }).collect::<Vec<_>>();
    if app.archive_unread.global_badge(true, true) > 1000 {
        app.folder_actions.confirm = Some(Confirm::ReadArchive(peers));
    } else {
        app.folder_actions.read_queue.extend(peers);
    }
}

pub(crate) fn menu(r: &egui::Response, app: &RAyugramApp, id: i32) -> Option<Action> {
    if app.ayu.streamer_mode || app.folder_actions.removed(id) {
        return None;
    }
    let popup_id = r.id.with(("filter-menu", app.account.id, id));
    let at = history_menu::context_anchor(r, popup_id)?;
    let has_unread = unread(app, id).next().is_some();
    let w = if has_unread { 244. } else { 178. };
    let h = 10. + (1 + usize::from(id != 0) + usize::from(has_unread)) as f32 * 34.;
    let area = r.ctx.content_rect();
    let x = if at.x + 5. + w <= area.right() {
        at.x + 5.
    } else {
        at.x - w - 5.
    };
    let pos = egui::pos2(
        x.max(area.left()),
        at.y.min(area.bottom() - h).max(area.top()),
    );
    let mut chosen = None;
    egui::Popup::context_menu(r)
        .id(popup_id)
        .at_position(pos)
        .align_alternatives(&[])
        .frame(history_menu::history_popup_frame())
        .style(history_menu::menu_style)
        .show(|ui| {
            ui.set_width(w.min(area.width()));
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let read = crate::ui::assets::load_adaptive_mask(
                ui.ctx(),
                "folder-read",
                crate::ui::channel_tools::resource!("menu/read"),
            );
            let mut add =
                |text: &str, icon: &egui::TextureHandle, action: Action, attention: bool| {
                    let ink = color(if attention {
                        "attentionButtonFg"
                    } else {
                        "windowFg"
                    });
                    let hit = chats::menu_row_with_padding(ui, Some(icon), text, ink, 13.);
                    if hit.clicked() || hit.secondary_clicked() {
                        chosen = Some(action);
                        ui.close();
                    }
                };
            if id != 0 {
                add(
                    "Настроить папку",
                    &app.assets.menu[&MenuIcon::Edit],
                    Action::Edit(id),
                    false,
                );
            }
            if has_unread {
                add("Пометить как прочитанное", &read, Action::Mark(id), false);
            }
            if id == 0 {
                add(
                    "Настроить папки",
                    &app.assets.menu[&MenuIcon::Edit],
                    Action::Setup,
                    false,
                );
            } else {
                add(
                    "Удалить",
                    &app.assets.menu[&MenuIcon::Delete],
                    Action::Remove(id),
                    true,
                );
            }
        });
    chosen
}

pub(crate) fn apply(app: &mut RAyugramApp, action: Action, defer: bool) {
    if app.ayu.streamer_mode {
        return;
    }
    match action {
        Action::Setup => app.open_settings(SettingsPage::Folders),
        Action::Edit(id) => {
            if id != 0
                && !app.folder_actions.removed(id)
                && let Some(f) = app.filters.iter().find(|f| f.id == id)
            {
                app.folder_editor = Editor {
                    draft: Some(FolderEdit::new(Some(f))),
                    ..Default::default()
                };
            }
        }
        Action::Mark(id) => {
            let data: Vec<_> = unread(app, id).collect();
            let count = data.iter().map(|(_, n)| i64::from(*n)).sum::<i64>();
            let peers = data.into_iter().map(|(id, _)| id).collect::<Vec<_>>();
            if count > 1000 {
                app.folder_actions.confirm = Some(Confirm::Read(id, peers));
            } else {
                app.folder_actions.read_queue.extend(peers);
            }
        }
        Action::Restore(id) => {
            app.folder_actions.pending.remove(&id);
        }
        Action::Remove(id) => {
            if id == ALL_CHATS_FILTER_ID || app.folder_actions.removed(id) {
                return;
            }
            let Some(filter) = app.filters.iter().find(|f| f.id == id).cloned() else {
                return;
            };
            let shared = matches!(filter.kind, FilterKind::Chatlist { .. });
            let list = if shared {
                filter
                    .pinned_peers
                    .iter()
                    .chain(&filter.include_peers)
                    .filter(|p| matches!(p.input, grammers_tl_types::enums::InputPeer::Channel(_)))
                    .map(|p| p.chat_id)
                    .collect()
            } else {
                Vec::new()
            };
            let removal = Removal {
                filter,
                list,
                selected: Default::default(),
                defer,
            };
            if shared && (defer || !removal.list.is_empty()) {
                let token = app.next_request_id();
                app.folder_actions.suggestions = Some((token, removal));
                app.send(Command::SaveFolder {
                    account: app.account.id,
                    generation: app.auth_generation,
                    token,
                    request: FolderRequest::Suggestions(id),
                });
            } else {
                check_removal(app, removal);
            }
        }
    }
}

fn check_removal(app: &mut RAyugramApp, removal: Removal) {
    if !removal.defer && removal.list.is_empty()
        || matches!(
            removal.filter.kind,
            FilterKind::Chatlist {
                has_my_invites: true
            }
        )
    {
        app.folder_actions.confirm = Some(Confirm::Remove(removal));
    } else {
        select(app, removal);
    }
}
fn select(app: &mut RAyugramApp, removal: Removal) {
    if !removal.list.is_empty() {
        app.folder_actions.confirm = Some(Confirm::Select(removal));
    } else {
        accept(app, removal);
    }
}
fn accept(app: &mut RAyugramApp, removal: Removal) {
    if removal.defer {
        app.folder_actions
            .pending
            .insert(removal.filter.id, removal);
    } else {
        submit(app, removal);
    }
}
fn submit(app: &mut RAyugramApp, removal: Removal) {
    if app.ayu.streamer_mode || removal.filter.id <= 0 || !app.filters.contains(&removal.filter) {
        return;
    }
    let token = app.next_request_id();
    app.folder_actions
        .submitting
        .insert(token, removal.filter.id);
    let request = FolderRequest::Remove(removal.filter, removal.selected.into_iter().collect());
    app.send(Command::SaveFolder {
        account: app.account.id,
        generation: app.auth_generation,
        token,
        request,
    });
}

pub(crate) fn advance(app: &mut RAyugramApp, leaving: bool) {
    if leaving {
        if app
            .folder_actions
            .suggestions
            .as_ref()
            .is_some_and(|(_, r)| r.defer)
        {
            app.folder_actions.suggestions = None;
        }
        for (_, removal) in std::mem::take(&mut app.folder_actions.pending) {
            submit(app, removal);
        }
    }
    if app.ayu.streamer_mode {
        app.folder_actions.read_queue.clear();
        return;
    }
    while app.dialog_quick_pending.len() < 4 {
        let Some(id) = app.folder_actions.read_queue.pop_front() else {
            break;
        };
        if app
            .filter_dialogs
            .get(&id)
            .is_some_and(|d| d.has_unread() || d.has_mention())
        {
            dialog_quick::shortcut(app, id, dialog_quick::Action::Read);
        }
    }
}

pub(crate) fn receive(app: &mut RAyugramApp, token: u64, result: Result<Outcome, String>) {
    if app.folder_actions.submitting.remove(&token).is_some() {
        match result {
            Err(error) => app.global_error = Some(error),
            Ok(Outcome::Deleted { left }) if !left.is_empty() => app.refresh_chats(),
            _ => {}
        }
        return;
    }
    if !app.folder_actions.owns(token) {
        return;
    }
    let Some((_, mut removal)) = app.folder_actions.suggestions.take() else {
        return;
    };
    if !app.filters.contains(&removal.filter) || app.ayu.streamer_mode {
        return;
    }
    if let Ok(Outcome::Suggestions(ids)) = result {
        removal
            .selected
            .extend(ids.into_iter().filter(|id| removal.list.contains(id)));
    } else if !removal.defer {
        removal.list.clear();
    }
    check_removal(app, removal);
}

pub(super) fn overlay(root: &egui::Ui, app: &mut RAyugramApp) -> bool {
    let Some(mut request) = app.folder_actions.confirm.take() else {
        return false;
    };
    if app.ayu.streamer_mode {
        return false;
    }
    let mut ok = false;
    let mut cancel = false;
    let id = egui::Id::unique((
        "folder-confirm",
        app.account.id,
        matches!(request, Confirm::Select(_)),
    ));
    let body = crate::ui::window::body_rect(root);
    let modal = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).constrain_to(body).anchor(Align2::CENTER_CENTER, Vec2::ZERO))
        .backdrop_color(color("layerBg"))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6))
        .show(root.ctx(),|ui|{
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.set_width((body.width()-16.).clamp(220., 364.));
            let (text,action,attention) = match &mut request {
                Confirm::ReadArchive(_)=>(crate::telegram::settings_security::labels::tr(
                    "lng_context_mark_read_archive_sure", "Вы уверены, что хотите пометить все чаты в архиве как прочитанные?"),"ОК",false),
                Confirm::Read(0,_)=>("Вы уверены, что хотите пометить все чаты как прочитанные?", "ОК",false),
                Confirm::Read(_,_)=>("Вы уверены, что хотите пометить все чаты в этой папке как прочитанные?", "ОК",false),
                Confirm::Remove(removal) if matches!(removal.filter.kind,FilterKind::Chatlist{has_my_invites:true})=>
                    ("Вы уверены, что хотите удалить эту папку? Все ссылки-приглашения, созданные для этой папки, перестанут работать.", "Удалить",true),
                Confirm::Remove(_)=>("Папка будет удалена. Чаты в ней останутся.", "Удалить",true),
                Confirm::Select(removal)=>{
                    (ok,cancel)=select_ui(ui,app,removal,body.height());
                    return;
                }
            };
            history_menu::confirmation_text(ui,text);
            let footer=row(ui,54.,Sense::hover()).0;
            let (yes,left)=crate::ui::channel_settings::footer_button_style(ui,footer,footer.right()-10.,action,true,attention);
            ok=yes;
            cancel=modal_footer_button(ui,footer,left-2.,"Отмена",true).0;
        });
    if !cancel && !modal.should_close() {
        if ok {
            match request {
                Confirm::Read(_, ids) | Confirm::ReadArchive(ids) => app.folder_actions.read_queue.extend(ids),
                Confirm::Remove(removal) => select(app, removal),
                Confirm::Select(removal) => accept(app, removal),
            }
        } else {
            app.folder_actions.confirm = Some(request);
        }
    }
    true
}

fn select_ui(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    removal: &mut Removal,
    height: f32,
) -> (bool, bool) {
    let header = row(ui, 48., Sense::hover()).0;
    ui.painter().text(
        header.left_center() + vec2(24., 0.),
        Align2::LEFT_CENTER,
        "Удалить папку",
        FontId::proportional(17.),
        color("boxTitleFg"),
    );
    let close = ui
        .interact(
            Rect::from_center_size(header.right_center() - vec2(24., 0.), Vec2::splat(40.)),
            ui.scope_id().with("exit"),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    paint_icon(
        ui.painter(),
        &app.assets.search_clear,
        Rect::from_center_size(close.rect.center(), Vec2::splat(24.)),
        color(if close.hovered() {
            "windowFg"
        } else {
            "windowSubTextFg"
        }),
    );
    let grammers_tl_types::enums::TextWithEntities::Entities(name) = &removal.filter.title;
    let question = format!("Вы также хотите выйти из чатов в папке «{}»?", name.text);
    history_menu::confirmation_text(ui, &question);
    let all = removal.selected.len() == removal.list.len();
    let bar = section(ui, &format!("Выбрано: {}", removal.selected.len()));
    let (toggle, _) = history_menu::footer_button(
        ui,
        bar,
        bar.right() - 8.,
        if all {
            "Снять выбор"
        } else {
            "Выбрать все"
        },
        false,
        true,
        true,
    );
    if toggle {
        if all {
            removal.selected.clear()
        } else {
            removal.selected.extend(&removal.list)
        }
    }
    scroll::vertical(ui, ("leave-folder", removal.filter.id), false)
        .max_height((height - 294.).clamp(64., 420.))
        .show(ui, |ui| {
            ui.set_width(header.width());
            for &id in &removal.list {
                let (r, hit) = row(ui, 58., Sense::click());
                shade(ui, r, &hit);
                let label = title(app, id);
                let selected = removal.selected.contains(&id);
                let at = r.left_center() + vec2(40., 0.);
                avatar(ui, app, id, &label, at, if selected { 36. } else { 42. });
                if selected {
                    picker::checked(ui, at, 44.);
                }
                paint_left_elided(
                    ui,
                    r,
                    &label,
                    semibold(13.),
                    color("windowFg"),
                    r.left() + 74.,
                    r.right() - 20.,
                );
                hit.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::CheckBox, true, selected, &label)
                });
                if hit.clicked() && !removal.selected.remove(&id) {
                    removal.selected.insert(id);
                }
            }
        });
    let footer = row(ui, 64., Sense::hover()).0;
    let area = footer.shrink2(vec2(16., 10.));
    let apply = ui
        .interact(area, ui.scope_id().with("apply"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let label = match removal.selected.len() {
        0 => "Удалить папку и оставить чаты",
        1 => "Удалить папку и чат",
        _ => "Удалить папку и чаты",
    };
    ui.painter().rect_filled(
        area,
        6.,
        color(if apply.hovered() {
            "activeButtonBgOver"
        } else {
            "activeButtonBg"
        }),
    );
    ui.painter().text(
        area.center(),
        Align2::CENTER_CENTER,
        label,
        semibold(14.),
        color("activeButtonFg"),
    );
    apply.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    (
        apply.clicked() || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)),
        close.clicked(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::{
        TelegramHandle,
        filters::{FilterRules, test_filter_dialog},
    };
    use grammers_tl_types as tl;

    fn sample(shared: bool) -> ChatFilter {
        let mut f = ChatFilter::default_filter();
        f.id = 3;
        f.kind = FilterKind::Rules(FilterRules {
            groups: true,
            ..Default::default()
        });
        if !shared {
            return f;
        }
        let channel = |id| {
            tl::enums::InputPeer::Channel(tl::types::InputPeerChannel {
                channel_id: id,
                access_hash: 1,
            })
        };
        ChatFilter::from_tl(
            tl::types::DialogFilterChatlist {
                has_my_invites: false,
                id: 3,
                title_noanimate: false,
                title: f.title,
                emoticon: None,
                color: None,
                pinned_peers: vec![],
                include_peers: vec![channel(1), channel(2)],
            }
            .into(),
            8,
        )
    }

    #[test]
    fn folder_list_remove_and_restore_only_commit_on_section_exit() {
        let mut app = RAyugramApp::isolated(&egui::Context::default());
        let (worker, mut events) = TelegramHandle::capture();
        app.worker = Some(worker);
        app.filters.push(sample(false));
        apply(&mut app, Action::Remove(0), true);
        assert!(!app.folder_actions.removed(0));
        apply(&mut app, Action::Remove(3), true);
        assert!(app.folder_actions.can_restore(3));
        advance(&mut app, false);
        apply(&mut app, Action::Restore(3), true);
        advance(&mut app, true);
        assert!(events.try_recv().is_err());
        apply(&mut app, Action::Remove(3), true);
        advance(&mut app, true);
        assert!(
            matches!(events.try_recv(), Ok(Command::SaveFolder{request:FolderRequest::Remove(f,peers),..}) if f.id==3 && peers.is_empty())
        );
        advance(&mut app, true);
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn shared_folder_suggestions_are_scoped_and_never_imply_consent_to_leave() {
        let mut app = RAyugramApp::isolated(&egui::Context::default());
        let (worker, mut events) = TelegramHandle::capture();
        app.worker = Some(worker);
        let f = sample(true);
        let first = f.include_peers[0].chat_id;
        app.filters.push(f);
        apply(&mut app, Action::Remove(3), true);
        let Ok(Command::SaveFolder {
            token,
            request: FolderRequest::Suggestions(3),
            ..
        }) = events.try_recv()
        else {
            panic!()
        };
        receive(&mut app, token + 1, Ok(Outcome::Suggestions(vec![first])));
        assert!(!app.folder_actions.modal());
        receive(&mut app, token, Ok(Outcome::Suggestions(vec![first, 4321])));
        let Some(Confirm::Select(mut removal)) = app.folder_actions.confirm.take() else {
            panic!()
        };
        assert_eq!(removal.selected, BTreeSet::from([first]));
        assert!(!app.folder_actions.removed(3));
        removal.selected.clear();
        accept(&mut app, removal);
        assert!(events.try_recv().is_err());
        advance(&mut app, true);
        assert!(
            matches!(events.try_recv(), Ok(Command::SaveFolder{request:FolderRequest::Remove(_,peers),..}) if peers.is_empty())
        );
    }

    #[test]
    fn folder_mark_read_archive_scope_and_confirmation() {
        for n in [1000, 1001] {
            let mut app = RAyugramApp::isolated(&egui::Context::default());
            let (worker, mut events) = TelegramHandle::capture();
            app.worker = Some(worker);
            app.account.id = 7;
            app.auth_generation = 1;
            for (id, count) in [(48, 3000), (-55,n), (-56,0)] {
                let mut chat = crate::app::test_dialog(id);
                chat.unread = count;
                let mut d = test_filter_dialog(id);
                d.unread_count = count;
                d.unread_mark = false;
                d.unread_mentions_count = 0;
                d.folder_id = Some(i32::from(id < 0));
                if id < 0 {app.archived_chats.push(chat);} else {app.chats.push(chat);}
                app.filter_dialogs.insert(id,d);
            }
            app.rebuild_filter();
            mark_archive(&mut app);
            advance(&mut app,true);
            if n > 1000 {
                assert!(matches!(app.folder_actions.confirm.take(),Some(Confirm::ReadArchive(ids)) if ids==vec![-55]));
            } else {
                assert!(matches!(events.try_recv(), Ok(Command::DialogQuick(r)) if r.chat == -55));
            }
            assert!(events.try_recv().is_err());
        }
    }

    #[test]
    fn folder_mark_read_scope_and_large_count_confirmation() {
        let mut app = RAyugramApp::isolated(&egui::Context::default());
        let (worker, mut events) = TelegramHandle::capture();
        app.worker = Some(worker);
        app.account.id = 8;
        app.auth_generation = 1;
        app.filters = vec![ChatFilter::default_filter(), sample(false)];
        for (id, count) in [(-42, 1001), (-43, 0), (45, 2)] {
            let mut d = test_filter_dialog(id);
            d.unread_count = count;
            d.folder_id = Some(0);
            d.unread_mark = false;
            if id == 45 {
                d.class = crate::telegram::filters::PeerClass::Contact;
            }
            app.chats.push(crate::app::test_dialog(id));
            app.filter_dialogs.insert(id, d);
        }
        apply(&mut app, Action::Mark(3), false);
        advance(&mut app, true);
        assert!(events.try_recv().is_err());
        assert!(
            matches!(app.folder_actions.confirm.take(),Some(Confirm::Read(3,ids)) if ids==vec![-42])
        );
        app.filter_dialogs.get_mut(&-42).unwrap().unread_count = 1000;
        apply(&mut app, Action::Mark(3), false);
        advance(&mut app, true);
        assert!(matches!(events.try_recv(),Ok(Command::DialogQuick(req)) if req.chat == -42));
        assert!(events.try_recv().is_err());
    }
}

#[cfg(test)]
#[test]
fn rail_context_menu_does_not_push_a_fake_parent() {
    for button in [egui::PointerButton::Primary,egui::PointerButton::Secondary] {
        let ctx=egui::Context::default();
        let mut app=RAyugramApp::isolated(&ctx);
        let mut count=0;
        history_menu::exercise_context_menu(&ctx,"Настроить папки",button,|r|{
            if let Some(action)=menu(r,&app,ALL_CHATS_FILTER_ID) {
                assert!(matches!(action, Action::Setup));
                apply(&mut app, action, false);
                count+=1;
            }
        });
        assert_eq!(count,1);
        assert!(app.show_settings && app.settings_page==SettingsPage::Folders && app.folder_actions.standalone);
        app.open_settings(SettingsPage::Main);
        app.open_settings(SettingsPage::Folders);
        assert!(!app.folder_actions.standalone);
    }
}
