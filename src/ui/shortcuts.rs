use crate::{app::RAyugramApp, model::ARCHIVE_ROW_ID, telegram::filters::ALL_CHATS_FILTER_ID};
use eframe::egui::{self, Key, Modifiers};
use std::{
    collections::BTreeMap,
    sync::LazyLock,
    time::{Duration, Instant},
};

mod editor;
mod media;
pub(crate) use media::{ViewerAction, viewer_action};
#[cfg(windows)]
pub(crate) use media::native_button;
pub(super) use editor::{editor, pinned_search};

pub type Overrides = BTreeMap<String, Vec<String>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Close,
    Minimize,
    Quit,
    Lock,
    Search,
    Previous,
    Next,
    First,
    Last,
    Saved,
    Pinned(usize),
    Folder(usize),
    FolderNext,
    FolderPrevious,
    Archive,
    Voice,
    Send,
    Silent,
    Read,
    ArchiveChat,
    Menu,
    Contacts,
    Reopen,
    Account(usize),
    Preview,
    Scheduled,
    Schedule,
    ApplyTone,
    RichEditor,
    LinkPreview,
    Round,
    AdminLog,
    Fullscreen,
    Media(MediaKey),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MediaKey {
    Play, Pause, PlayPause, Stop, Previous, Next,
}

impl Action {
    fn begins_section(self) -> bool {
        use Action::*;
        matches!(self, Search | Previous | Pinned(0) | Account(0) | Folder(0) | Read | Send
            | ApplyTone | Voice | AdminLog | Fullscreen | Media(MediaKey::Play))
    }
}

struct Entry {
    id: String,
    label: String,
    action: Action,
    defaults: Vec<String>,
}
impl Entry {
    fn previous_id(&self)->Option<&'static str>{
        match self.id.as_str(){
            "message_scheduled"=>Some("schedule_message"),
            "ai_compose_apply"=>Some("ai_apply"),
            "show_rich_editor"=>Some("rich_editor"),
            "toggle_webpage_preview"=>Some("toggle_link_preview"),
            "media_viewer_video_fullscreen"=>Some("media_fullscreen"),
            "show_admin_log"=>Some("admin_log"),
            _=>None,
        }
    }
    fn keys<'a>(&'a self, overrides: &'a Overrides) -> &'a [String] {
        overrides
            .get(&self.id)
            .or_else(||self.previous_id().and_then(|id|overrides.get(id)))
            .map_or(&self.defaults, Vec::as_slice)
    }
}

// core/shortcuts.cpp: Manager::fillDefaults and dialogs_inner_widget.cpp:setupShortcuts.
static ENTRIES: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    use Action::*;
    let mut entries = Vec::new();
    let mut add = |id: &str, label: &str, action, keys: &[&str]| {
        entries.push(Entry {
            id: id.into(),
            label: label.into(),
            action,
            defaults: keys.iter().map(|s| (*s).to_owned()).collect(),
        })
    };
    add("close", "Закрытие окна", Close, &["Ctrl+W", "Ctrl+F4"]);
    add("lock_telegram", "Блокировка приложения", Lock, &["Ctrl+L"]);
    add("minimize", "Сворачивание окна", Minimize, &["Ctrl+M"]);
    add("quit", "Выход из приложения", Quit, &["Ctrl+Q"]);
    add("reopen_closed_window","Возврат закрытого окна",Reopen,&["Ctrl+Shift+T"]);
    add("search", "Поиск сообщений", Search, &["Search","Find","Ctrl+F"]);
    add(
        "previous_chat",
        "Предыдущий чат",
        Previous,
        &["Ctrl+PageUp", "Alt+Up"],
    );
    add(
        "next_chat",
        "Следующий чат",
        Next,
        &["Ctrl+PageDown", "Alt+Down"],
    );
    add("first_chat", "Первый чат", First, &["Ctrl+Alt+Home"]);
    add("last_chat", "Последний чат", Last, &["Ctrl+Alt+End"]);
    add("self_chat", "Избранное", Saved, &["Ctrl+0"]);
    for i in 1..=8 {
        add(
            &format!("pinned_chat{i}"),
            &format!("Закреплённый чат №{i}"),
            Pinned(i - 1),
            &[&format!("Ctrl+{i}")],
        );
    }
    for i in 1..=6 {
        add(&format!("account{i}"), &format!("Аккаунт №{i}"), Account(i - 1), &[]);
    }
    for i in 0..8 {
        let (id, label) = match i {
            0 => ("all_chats".into(), "Папка «Все чаты»".into()),
            7 => ("last_folder".into(), "Последняя папка".into()),
            _ => (format!("folder{i}"), format!("Папка №{i}")),
        };
        add(&id, &label, Folder(i), &[&format!("Ctrl+{}", i + 1)]);
    }
    add(
        "next_folder",
        "Следующая папка",
        FolderNext,
        &["Ctrl+Shift+Down"],
    );
    add(
        "previous_folder",
        "Предыдущая папка",
        FolderPrevious,
        &["Ctrl+Shift+Up"],
    );
    add("show_archive", "Архив чатов", Archive, &["Ctrl+9"]);
    add("show_contacts", "Список контактов", Contacts, &["Ctrl+J"]);
    add("read_chat", "Автопрочтение чата", Read, &["Ctrl+R"]);
    add("archive_chat", "Добавление чата в архив", ArchiveChat, &[]);
    add("show_scheduled", "Отложенные сообщения", Scheduled, &[]);
    add("show_chat_menu", "Меню чата", Menu, &["Ctrl+Backslash"]);
    add("show_chat_preview", "Предпросмотр чата", Preview, &["Ctrl+CloseBracket"]);
    add("message", "Отправка сообщения", Send, &[]);
    add("message_silently", "Беззвучная отправка", Silent, &[]);
    add("message_scheduled","Отложенная отправка",Schedule,&[]);
    add("ai_compose_apply","Применение ИИ-стиля",ApplyTone,&[]);
    add("show_rich_editor","Расширенный редактор",RichEditor,&[]);
    add("toggle_webpage_preview","Предпросмотр для ссылки",LinkPreview,&[]);
    add("record_voice","Запись голосового сообщения",Voice,&["Ctrl+R"]);
    add("record_round","Запись видеосообщения",Round,&[]);
    add("show_admin_log","Недавние действия группы/канала",AdminLog,&[]);
    add("media_viewer_video_fullscreen","Полноэкранный режим видео",Fullscreen,&[]);
    add("media_play","Воспроизведение медиафайла",Media(MediaKey::Play),&["Media Play"]);
    add("media_pause","Пауза при воспроизведении",Media(MediaKey::Pause),&["Media Pause"]);
    add("media_play_pause","Запуск/пауза",Media(MediaKey::PlayPause),&["Toggle Media Play/Pause"]);
    add("media_stop","Остановка воспроизведения",Media(MediaKey::Stop),&["Media Stop"]);
    add("media_previous","Предыдущий медиафайл",Media(MediaKey::Previous),&["Media Previous"]);
    add("media_next","Следующий медиафайл",Media(MediaKey::Next),&["Media Next"]);
    entries
});

#[derive(Clone, Default)]
struct Editor {
    query: String,
    recording: Option<(usize, usize)>,
    // Keep displaced shortcuts visible until this section is left. Dispatch
    // always reads the active map and never executes a struck out shortcut.
    displaced: BTreeMap<usize, Vec<(usize, String)>>,
}
fn state_id() -> egui::Id {
    egui::Id::unique("shortcut-editor")
}
pub fn open(ctx: &egui::Context, app: &mut RAyugramApp) {
    ctx.data_mut(|d| d.insert_temp(state_id(), Editor::default()));
    app.open_settings(super::SettingsPage::Shortcuts);
}
pub(super) fn ai_key(app:&RAyugramApp)->Option<String>{
    ENTRIES.iter().find(|e|e.action==Action::ApplyTone)?.keys(&app.settings.shortcuts)
        .first().map(|s|editor::display(s))
}
pub(super) fn edit_ai_key(app:&mut RAyugramApp){
    open(&app.context.clone(),app);
    if let Some(entry)=ENTRIES.iter().find(|e|e.action==Action::ApplyTone){
        super::settings_search::locate(&app.context,&entry.label);
    }
}
pub(super) fn is_modifier(key: Key) -> bool {
    matches!(
        key,
        Key::ControlLeft | Key::ControlRight | Key::ShiftLeft | Key::ShiftRight
            | Key::AltLeft | Key::AltRight | Key::SuperLeft | Key::SuperRight
    )
}

fn chord(key: Key, m: Modifiers) -> Option<String> {
    // Like settings_shortcuts.cpp's ShortcutOverride filter, wait for the
    // actual key. Windows can deliver the modifier press in an earlier frame.
    if is_modifier(key) {
        return None;
    }
    let mut parts = Vec::new();
    if m.ctrl {
        parts.push("Ctrl");
    }
    if m.alt {
        parts.push("Alt");
    }
    if m.shift {
        parts.push("Shift");
    }
    if m.mac_cmd {
        parts.push("Meta");
    }
    parts.push(match key {
        Key::BrowserSearch => "Search",
        Key::MediaPlayPause => "Toggle Media Play/Pause",
        Key::MediaTrackPrevious => "Media Previous",
        Key::MediaTrackNext => "Media Next",
        Key::MediaStop => "Media Stop",
        _ => key.name(),
    });
    Some(parts.join("+"))
}
fn set_keys(overrides: &mut Overrides, entry: &Entry, keys: Vec<String>) {
    if let Some(id)=entry.previous_id(){overrides.remove(id);}
    if keys == entry.defaults {
        overrides.remove(&entry.id);
    } else {
        overrides.insert(entry.id.clone(), keys);
    }
}
fn save(app: &mut RAyugramApp) {
    app.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
}
fn execute(ui: &egui::Ui, app: &mut RAyugramApp, action: Action) -> bool {
    use Action::*;
    match action {
        Lock => {
            if !app.passcode.lock_now(){return false;}
            ui.ctx().request_repaint();
        }
        #[cfg(windows)]
        Quit => super::extras::tray::quit(ui.ctx()),
        #[cfg(not(windows))]
        Quit => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
        Close => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
        Minimize => ui
            .ctx()
            .send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
        Reopen => return app.reopen_peer_window(),
        Account(index) => {
            let Some(row)=app.accounts.rows.get(index) else{return false;};
            if app.account.id!=row.id {app.accounts.activate(row.slot);}
        }
        AdminLog => {
            let Some(chat)=app.selected_chat else{return false;};
            if super::channel_tools::admin_access(app,chat)!=crate::telegram::channel_tools::AdminAccess::Log{return false;}
            super::channel_tools::open(app,chat,super::channel_tools::Mode::Log);
        }
        Contacts => super::directory::open(app, super::directory::Page::Contacts),
        Media(key) => return media::perform(app, key),
        Preview => return super::chats::preview::keyboard(ui,app),
        Menu => {
            let Some(chat) = app.selected_chat else {
                return super::chats::entry_menu::keyboard(ui,app);
            };
            let Some(button) = ui
                .ctx()
                .read_response(egui::Id::unique(("chat-menu-toggle", chat)))
            else {
                return false;
            };
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&button));
        }
        Search if app.show_archive && (app.selected_chat.is_none() || app.archive_panel.search.is_some()) => {
            super::archive_preferences::begin_search(app);
        }
        Search => {
            let dialogs = egui::Id::unique("chat-search");
            if app.channel_tools.log_open() {
                // AdminLog::Widget handles Search only while the journal has focus.
                // Don't divert Ctrl+F from the dialogs field or a layer over the log.
                return ui.memory(|m| m.has_focus(dialogs))
                    || super::channel_tools::log::focus_search(app);
            }
            let id = if let Some(chat) = app.selected_chat {
                app.chat_search_active = true;
                super::chats::search_input_id(ui.ctx(), app, chat)
            } else {
                dialogs
            };
            ui.memory_mut(|m| m.request_focus(id));
        }
        Saved if app.account.id != 0 => app.select_chat(app.account.id),
        Archive if !app.archived_chats.is_empty() || app.archive_story_counts().0 > 0 => {
            if !app.show_archive {
                app.select_chat(ARCHIVE_ROW_ID);
            }
        }
        Folder(_) | FolderNext | FolderPrevious => {
            if !app.filters.iter().any(|f| f.id != ALL_CHATS_FILTER_ID) {
                return false;
            }
            let folders: Vec<_> = app
                .filters
                .iter()
                .map(|f| f.id)
                .filter(|id| *id != ALL_CHATS_FILTER_ID || !app.ayu.hide_all_chats_folder)
                .collect();
            if folders.is_empty() {
                return false;
            }
            let current = folders
                .iter()
                .position(|id| *id == app.active_filter_id)
                .unwrap_or(0);
            let last = folders.len() - 1;
            let index = match action {
                Folder(7) => last,
                Folder(n) => n.min(last),
                FolderNext if current < last => current + 1,
                FolderPrevious if current > 0 => current - 1,
                _ => return false,
            };
            app.select_filter(folders[index]);
        }
        Pinned(n) => {
            let filter = app
                .filters
                .iter()
                .find(|f| f.id == app.active_filter_id && f.id != ALL_CHATS_FILTER_ID);
            let id = app
                .visible_chats
                .iter()
                .copied()
                .filter(|id| {
                    filter.map_or_else(
                        || {
                            app.chats
                                .iter()
                                .chain(&app.archived_chats)
                                .any(|c| c.id == *id && c.pinned)
                        },
                        |f| f.pinned_index(*id).is_some(),
                    )
                })
                .nth(n);
            let Some(id) = id else { return false };
            app.select_chat(id);
        }
        Read | ArchiveChat => {
            let target = super::dialog_quick::hovered(ui.ctx()).or(app.selected_chat);
            let Some(chat) = target else { return false };
            if action == Read
                && !app.filter_dialogs.get(&chat).is_some_and(|d| {
                    d.unread_count > 0 || d.unread_mentions_count > 0 || d.unread_mark
                })
            {
                return false;
            }
            return super::dialog_quick::shortcut(
                app,
                chat,
                if action == Read {
                    super::dialog_quick::Action::Read
                } else {
                    super::dialog_quick::Action::Archive
                },
            );
        }
        Previous | Next | First | Last => {
            let rows = &app.visible_chats;
            let current = app
                .selected_chat
                .and_then(|id| rows.iter().position(|v| *v == id));
            let target = match action {
                First => rows.first(),
                Last => rows.last(),
                Previous => current
                    .and_then(|i| i.checked_sub(1))
                    .and_then(|i| rows.get(i)),
                _ => rows.get(current.map_or(0, |i| i + 1)),
            };
            let Some(&target) = target else { return false };
            app.select_chat(target);
        }
        RichEditor=>return super::article::shortcut(app),
        Scheduled=>return super::chats::scheduled::shortcut(app),
        Schedule|Send|Silent if app.selected_chat.is_some_and(|chat|app.scheduled.active(chat))=>{
            return app.selected_chat.is_some_and(|chat|super::chats::planned::shortcut(app,chat));
        }
        ApplyTone=>return super::chats::field::style::shortcut(ui,app),
        LinkPreview=>return super::chats::draft_page::toggle(app),
        Schedule=>return app.selected_chat.is_some_and(|chat|super::chats::planned::shortcut(app,chat)),
        Voice | Round | Send | Silent => {
            let Some(chat) = app.selected_chat else {
                return false;
            };
            if !app
                .chats
                .iter()
                .chain(&app.archived_chats)
                .find(|c| c.id == chat)
                .is_some_and(|c| app.can_publish(c))
            {
                return false;
            }
            if app.voice.has_draft()
                || app.sending.contains(&chat)
                || app.chat_search_active
            {
                return false;
            }
            let text = app.composer_draft(chat).to_owned();
            if matches!(action,Voice|Round) {
                if !app.ayu.show_microphone_button_in_message_field
                    || !text.is_empty()
                    || app.compose_message.is_some()
                {
                    return false;
                }
                super::voice::begin(ui.ctx(),app,chat,action==Round,true);
            } else {
                if text.trim().is_empty()&&!super::forwarding::has_draft(app,chat)
                    || (action == Silent
                        && app
                            .compose_message
                            .as_ref()
                            .is_some_and(|(_, _, mode)| *mode == crate::app::ComposeMode::Edit))
                {
                    return false;
                }
                if super::forwarding::has_draft(app,chat){
                    app.set_composer_draft(chat,String::new());
                    super::forwarding::send_with_options(app,chat,text,super::forwarding::Options{
                        silent:(action==Silent).then_some(true),..Default::default()
                    });
                }else{
                    app.send_text_with_sound_option(chat, text, action == Silent);
                }
            }
        }
        _ => return false,
    }
    true
}

// core/application.cpp installs these before any section-specific dispatcher.
// Ignore repeats and IME/AltGr text; let the shortcut editor capture bindings.
fn window_action(ctx:&egui::Context,app:&RAyugramApp)->Option<Action>{
    if app.show_settings && app.settings_page==super::SettingsPage::Shortcuts &&
        ctx.data(|d|d.get_temp::<Editor>(state_id())).is_some_and(|e|e.recording.is_some()){
        return None;
    }
    ctx.input_mut(|i|{
        if i.events.iter().any(|e|matches!(e,egui::Event::Ime(_))){return None;}
        let (pos,action)=i.events.iter().enumerate().find_map(|(pos,event)|{
            let egui::Event::Key{key,modifiers,pressed:true,repeat:false,..}=event else{return None;};
            if !modifiers.any() && !key.name().strip_prefix('F').is_some_and(|n|n.parse::<u8>().is_ok()){return None;}
            if modifiers.ctrl&&modifiers.alt&&i.events.iter().any(|e|matches!(e,egui::Event::Text(_))){return None;}
            let name=chord(*key,*modifiers)?;
            ENTRIES.iter().filter(|e|matches!(e.action,Action::Quit|Action::Close|Action::Minimize|Action::Lock))
                .filter(|e|e.action!=Action::Lock||app.passcode.enabled()&&!app.passcode.locked())
                .find(|e| e.keys(&app.settings.shortcuts).contains(&name))
                .map(|e|(pos,e.action))
        })?;
        i.events.remove(pos);
        Some(action)
    })
}

/// Returns whether to lock the active session.
pub(crate) fn window_shortcuts(ctx:&egui::Context,app:&RAyugramApp)->bool{
    match window_action(ctx,app) {
        Some(Action::Lock)=>return true,
        #[cfg(windows)]
        Some(Action::Quit)=>super::extras::tray::quit(ctx),
        #[cfg(not(windows))]
        Some(Action::Quit)=>ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        Some(Action::Close)=>ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        Some(Action::Minimize)=>ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
        _=>{}
    }
    false
}

pub fn dispatch(ui: &egui::Ui, app: &mut RAyugramApp) {
    let ctx = ui.ctx();
    #[cfg(windows)]
    let native = media::take_native(ctx);
    if ui.memory(|m| m.top_modal_layer().is_some()) || egui::Popup::is_any_open(ctx) {
        return;
    }
    let edit = app.show_settings && app.settings_page == super::SettingsPage::Shortcuts;
    let recording = edit
        .then(|| ctx.data(|d| d.get_temp::<Editor>(state_id())))
        .flatten()
        .and_then(|e| e.recording);
    if recording.is_none() && !app.show_logout && !app.show_read_all {
        media::player_keys(ui, app);
    }
    if recording.is_none()
        && (app.show_settings
            || app.show_menu
            || app.show_logout
            || app.show_read_all
            || app.peer_info.chat.is_some()
            || app.saved.open
            || app.emoji_panel.open)
    {
        return;
    }
    if ui.input(|input| {
        input
            .events
            .iter()
            .any(|e| matches!(e, egui::Event::Ime(_)))
    }) {
        return;
    }
    if recording.is_none()
        && app.selected_chat.is_some_and(|id| {
            ui.data(|d| {
                d.get_temp::<bool>(super::chats::compose_field_id(id).with("compose-ime"))
                    .unwrap_or(false)
            })
        })
    {
        return;
    }
    #[cfg(windows)]
    if recording.is_none() && let Some(action)=native {
        execute(ui,app,action);
    }
    let presses = ui.input(|input| {
        input
            .events
            .iter()
            .filter_map(|event| match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } => Some((*key, *modifiers, *repeat)),
                _ => None,
            })
            .collect::<Vec<_>>()
    });
    for (key, mods, repeat) in presses {
        let Some(name) = chord(key, mods) else { continue };
        if let Some((entry, slot)) = recording {
            if repeat {
                continue;
            }
            let bare = !mods.any();
            let remove = bare && matches!(key, Key::Delete | Key::Backspace);
            let valid = remove || !bare || matches!(key,Key::BrowserSearch|Key::MediaPlayPause|Key::MediaTrackPrevious|Key::MediaTrackNext|Key::MediaStop) || key.name().strip_prefix('F')
                .is_some_and(|rest| rest.parse::<u8>().is_ok());
            let mut state = ctx.data(|d| d.get_temp::<Editor>(state_id())).unwrap_or_default();
            if valid {
                state.assign(&mut app.settings.shortcuts, entry, slot, (!remove).then_some(name));
                save(app);
            }
            state.recording = None;
            ctx.data_mut(|d| d.insert_temp(state_id(), state));
            ui.input_mut(|i| {
                i.events
                    .retain(|e| !matches!(e, egui::Event::Text(_) | egui::Event::Key { .. }))
            });
            return;
        }
        if mods.ctrl
            && mods.alt
            && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(_))))
        {
            continue;
        }
        // Desktop checks folder commands first when Ctrl+1..8 also names a pinned chat.
        let mut actions: Vec<_> = ENTRIES
            .iter()
            .filter(|entry| entry.keys(&app.settings.shortcuts).contains(&name))
            .map(|entry| entry.action)
            .collect();
        actions.sort_by_key(|action| !matches!(action, Action::Folder(_) | Action::Voice));
        for action in actions {
            if repeat
                && !matches!(
                    action,
                    Action::Previous | Action::Next | Action::First | Action::Last
                )
            {
                continue;
            }
            if execute(ui, app, action) {
                ui.input_mut(|i| {
                    i.events.retain(|event| match event {
                        egui::Event::Key {
                            key: pressed,
                            pressed: true,
                            modifiers,
                            ..
                        } => *pressed != key || *modifiers != mods,
                        egui::Event::Text(text) if mods.shift && !mods.ctrl && !mods.alt => {
                            !text.eq_ignore_ascii_case(key.symbol_or_name())
                        }
                        _ => true,
                    })
                });
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;
    use egui::{Event, Pos2, RawInput, Rect, Vec2};

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }
    fn frame(ctx: &egui::Context, app: &mut RAyugramApp, events: Vec<Event>) -> Option<Pos2> {
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(440., 500.))),
                events,
                ..Default::default()
            },
            |ui| {
                dispatch(ui, app);
                if app.show_settings {
                    editor(ui, app);
                }
            },
        );
        let pos = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == "Следующий чат" => {
                    Some(t.pos + t.galley.size() / 2.)
                }
                _ => None,
            });
        output.textures_delta.clear();
        pos
    }
    #[test]
    fn shortcut_capture_waits_for_the_non_modifier_key_even_across_frames() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.show_settings = true;
        app.settings_page = super::super::SettingsPage::Shortcuts;
        let i = ENTRIES.iter().position(|e| e.action == Action::Scheduled).unwrap();
        let recording = || ctx.data(|d| d.get_temp::<Editor>(state_id()).unwrap().recording);
        let start = || ctx.data_mut(|d| d.insert_temp(state_id(), Editor {
            recording: Some((i, 0)),
            ..Default::default()
        }));
        let combo = Modifiers::CTRL | Modifiers::SHIFT;
        start();
        for (k, m) in [
            (Key::AltLeft, Modifiers::ALT), (Key::AltRight, Modifiers::ALT),
            (Key::ShiftRight, Modifiers::SHIFT), (Key::ControlRight, Modifiers::CTRL),
            (Key::SuperLeft, Modifiers::NONE), (Key::SuperRight, Modifiers::NONE),
            (Key::ControlLeft, Modifiers::CTRL), (Key::ShiftLeft, combo),
        ] {
            frame(&ctx, &mut app, vec![key(k, m)]);
            assert_eq!(recording(), Some((i, 0)));
            assert!(app.settings.shortcuts.is_empty());
        }
        frame(&ctx, &mut app, vec![key(Key::F9, combo)]);
        assert_eq!(recording(), None);
        assert_eq!(app.settings.shortcuts["show_scheduled"], ["Ctrl+Shift+F9"]);

        start();
        frame(&ctx, &mut app, vec![
            key(Key::ControlRight, Modifiers::CTRL),
            key(Key::ShiftRight, combo),
            key(Key::F8, combo),
        ]);
        assert_eq!(app.settings.shortcuts["show_scheduled"], ["Ctrl+Shift+F8"]);
        start();
        frame(&ctx, &mut app, vec![key(Key::Backspace, Modifiers::NONE)]);
        assert!(app.settings.shortcuts.is_empty());
    }

    #[test]
    fn window_commands_survive_settings_popups_but_respect_recording_and_user_bindings(){
        let ctx=egui::Context::default();
        let mut app=RAyugramApp::isolated(&ctx);
        let pressed=|app:&RAyugramApp,events:Vec<Event>|{
            let mut action=None;
            let mut output=ctx.run_ui(RawInput{events,..Default::default()},|ui|{
                if action.is_none(){action=window_action(ui.ctx(),app);}
                assert!(window_action(ui.ctx(),app).is_none());
            });
            output.textures_delta.clear();
            action
        };
        app.show_settings=true;
        app.settings_page=crate::ui::SettingsPage::Notifications;
        assert!(pressed(&app,vec![key(Key::Q,Modifiers::CTRL)])==Some(Action::Quit));
        assert!(pressed(&app,vec![key(Key::W,Modifiers::CTRL)])==Some(Action::Close));
        assert!(pressed(&app,vec![key(Key::M,Modifiers::CTRL)])==Some(Action::Minimize));
        app.settings.shortcuts.insert("quit".into(),vec!["Ctrl+J".into()]);
        assert!(pressed(&app,vec![key(Key::Q,Modifiers::CTRL)]).is_none());
        assert!(pressed(&app,vec![key(Key::J,Modifiers::CTRL)])==Some(Action::Quit));
        assert!(pressed(&app,vec![Event::Ime(egui::ImeEvent::Preedit{text:"т".into(),active_range_chars:None}),key(Key::J,Modifiers::CTRL)]).is_none());
        open(&ctx,&mut app);
        ctx.data_mut(|d|d.insert_temp(state_id(),Editor{recording:Some((0,0)),..Default::default()}));
        assert!(pressed(&app,vec![key(Key::J,Modifiers::CTRL)]).is_none());
    }

    #[test]
    fn click_capture_persist_and_dispatch_a_reassigned_next_chat() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        open(&ctx, &mut app);
        ctx.data_mut(|d| {
            d.insert_temp(
                state_id(),
                Editor {
                    query: "Следующий чат".into(),
                    ..Editor::default()
                },
            )
        });
        frame(&ctx, &mut app, vec![]);
        let pos = frame(&ctx, &mut app, vec![]).unwrap();
        for pressed in [true, false] {
            frame(
                &ctx,
                &mut app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        assert!(
            ctx.data(|d| d.get_temp::<Editor>(state_id()))
                .unwrap()
                .recording
                .is_some()
        );
        frame(&ctx, &mut app, vec![key(Key::F8, Modifiers::NONE)]);
        let encoded = toml::to_string(&app.settings).unwrap();
        app.settings = toml::from_str::<Settings>(&encoded).unwrap();
        assert_eq!(app.settings.shortcuts["next_chat"], ["F8", "Alt+Down"]);
        app.show_settings = false;
        app.visible_chats = vec![15, 33];
        app.selected_chat = Some(15);
        frame(&ctx, &mut app, vec![key(Key::PageDown, Modifiers::CTRL)]);
        assert_eq!(app.selected_chat, Some(15));
        frame(&ctx, &mut app, vec![key(Key::F8, Modifiers::NONE)]);
        assert_eq!(app.selected_chat, Some(33));
        app.settings.shortcuts.clear();
        app.selected_chat = Some(15);
        frame(&ctx, &mut app, vec![key(Key::PageDown, Modifiers::CTRL)]);
        assert_eq!(app.selected_chat, Some(33));
    }

    #[test]
    fn conflict_reassignment_additional_binding_and_removal_round_trip() {
        let mut overrides = Overrides::new();
        let next = ENTRIES
            .iter()
            .position(|e| e.action == Action::Next)
            .unwrap();
        let previous = ENTRIES
            .iter()
            .position(|e| e.action == Action::Previous)
            .unwrap();
        let mut state = Editor::default();
        state.assign(&mut overrides, next, 2, Some("Alt+Up".into()));
        assert!(
            !ENTRIES[previous]
                .keys(&overrides)
                .iter()
                .any(|s| s == "Alt+Up")
        );
        assert_eq!(ENTRIES[next].keys(&overrides).len(), 3);
        state.assign(&mut overrides, next, 2, None);
        assert!(overrides.is_empty());
        assert!(!overrides.contains_key("next_chat"));
    }
}
