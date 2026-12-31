//! One Telegram worker, event queue and UI state per opened session.
//! Slot zero keeps the original on-disk layout. Only successful logins become
//! selectable, and switching never sends auth.logOut.
use super::{AppPaths, RAyugramApp, Screen, ui};
use crate::{model::Account, storage::atomic::write_atomic};
use anyhow::{Context, Result, ensure};
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub slot: u32,
    pub id: i64,
    pub name: String,
    pub premium: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct Index {
    active: u32,
    entries: Vec<Entry>,
}

impl Index {
    fn path(base: &AppPaths) -> PathBuf {
        base.session.with_file_name("accounts.json")
    }

    fn load(base: &AppPaths) -> Result<Self> {
        let path = Self::path(base);
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        let saved: Self = serde_json::from_slice(&fs::read(path)?)?;
        for (i, row) in saved.entries.iter().enumerate() {
            ensure!(
                row.id > 0
                    && !saved.entries[..i]
                        .iter()
                        .any(|other| other.id == row.id || other.slot == row.slot),
                "Ошибка в списке аккаунтов"
            );
        }
        ensure!(
            saved.entries.is_empty() || saved.entries.iter().any(|row| row.slot == saved.active),
            "Активный аккаунт не найден"
        );
        Ok(saved)
    }

    fn save(&self, base: &AppPaths) -> Result<()> {
        write_atomic(&Self::path(base), &serde_json::to_vec(self)?)?;
        Ok(())
    }

    fn paths(base: &AppPaths, slot: u32) -> AppPaths {
        let mut paths = base.clone();
        if slot != 0 {
            let dir = base
                .session
                .with_file_name("accounts")
                .join(slot.to_string());
            paths.session = dir.join("session.sqlite3");
            paths.ayu_database = dir.join("ayudata.db");
            paths.ayu_media = dir.join("ayu_media");
        }
        paths
    }

    fn reserve(&self, base: &AppPaths) -> Result<u32> {
        let parent = base.session.with_file_name("accounts");
        fs::create_dir_all(&parent)?;
        // A cancelled or interrupted login must never cause the next user to
        // inherit a previously authorised database.
        for slot in 1..u32::MAX {
            if self.entries.iter().any(|e| e.slot == slot) {
                continue;
            }
            match fs::create_dir(parent.join(slot.to_string())) {
                Ok(()) => return Ok(slot),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
        anyhow::bail!("Не удалось создать папку аккаунта")
    }

    fn register(&mut self, slot: u32, account: &Account) -> bool {
        let entry = Entry {
            slot,
            id: account.id,
            name: account.name.clone(),
            premium: account.premium,
        };
        let changed = self.active != slot;
        self.active = slot;
        if let Some(old) = self.entries.iter_mut().find(|e| e.slot == slot) {
            if *old == entry {
                return changed;
            }
            *old = entry;
        } else {
            self.entries.push(entry);
        }
        true
    }
}

enum Request {
    Add,
    Activate(u32),
    JumpToDownload { account:i64, chat:i64, message:i32 },
    Cancel,
}

#[derive(Default)]
pub(crate) struct Selector {
    pub rows: Vec<Entry>,
    pub avatars: BTreeMap<i64, egui::TextureHandle>,
    pub unread: BTreeMap<i64, usize>,
    pub session_ended: bool,
    pub(crate) downloads: Vec<crate::storage::downloads::Manager>,
    pub can_return: bool,
    request: Option<Request>,
}

impl Selector {
    #[cfg(test)]
    pub(crate) fn adding(&self) -> bool {
        matches!(self.request, Some(Request::Add))
    }

    pub fn can_add(&self) -> bool {
        let premium = self.rows.iter().filter(|e| e.premium).count();
        self.rows.len() < (100 + premium).min(200)
    }
    pub fn add(&mut self) {
        if self.can_add() {
            self.request = Some(Request::Add);
        }
    }
    pub(crate) fn jump_to_download(&mut self,account:i64,chat:i64,message:i32){
        self.request=Some(Request::JumpToDownload{account,chat,message});
    }
    pub fn activate(&mut self, slot: u32) {
        self.request = Some(Request::Activate(slot));
    }
    pub fn cancel(&mut self) {
        self.request = Some(Request::Cancel);
    }
    pub(super) fn known_ids(&self) -> Vec<i64> {
        self.rows.iter().map(|row| row.id).collect()
    }
}

#[cfg(windows)]
mod restore;
mod locked;
pub(crate) use locked::Application;

pub(crate) struct Domain {
    base: Option<AppPaths>,
    index: Index,
    slot: u32,
    current: Box<RAyugramApp>,
    background: BTreeMap<u32, Box<RAyugramApp>>,
}

impl Domain {
    fn update_presence(&mut self, ctx:&egui::Context, unlocked:bool) {
        // All chat, article and call windows belong to the current session.
        // Never infer presence for another account from its last open chat.
        let focused=unlocked && ctx.input(|i|{
            i.viewport().minimized!=Some(true) && i.viewport().focused.unwrap_or(i.focused)
                || i.raw.viewports.iter().any(|(id,v)|*id!=egui::ViewportId::ROOT
                    && v.focused==Some(true) && v.minimized!=Some(true))
        });
        let last=focused.then(|| {
            let now = Instant::now();
            if self.current.voice.recording.is_some() {
                return Some(now);
            }
            crate::security::Lock::last_input(now, ctx)
                .max(self.current.media_viewer.as_ref().and_then(|v| v.last_video_activity()))
                .max(self.current.story_view.last_video_activity())
        }).flatten();
        let permissions=|id:i64|{
            let ghost=self.current.ayu.ghost_profile(id as u64);
            (ghost.send_online_packets(),ghost.send_offline_packet_after_online())
        };
        for other in self.background.values_mut() {
            let (allow,after)=permissions(other.account.id);
            other.sync_activity(false,None,allow,after);
        }
        let (allow,after)=permissions(self.current.account.id);
        self.current.sync_activity(focused,last,allow,after);
    }

    fn new(ctx: &egui::Context, base: AppPaths, passcode: crate::security::Lock) -> Self {
        let (base, index, error) = match Index::load(&base) {
            Ok(index) => (Some(base), index, None),
            // Never overwrite an unreadable registry with a single account.
            Err(err) => (None, Index::default(), Some(err.to_string())),
        };
        let slot = index.active;
        let paths = base.as_ref().map(|p| Index::paths(p, slot));
        let mut current = Box::new(RAyugramApp::with_paths(ctx, paths, error, passcode));
        current.accounts.rows.clone_from(&index.entries);
        current.accounts.can_return = index.entries.iter().any(|e| e.slot != slot);
        Self {
            base,
            index,
            slot,
            current,
            background: Default::default(),
        }
    }

    fn sync_index(&mut self) -> Result<()> {
        self.current.accounts.rows.clone_from(&self.index.entries);
        if let Some(base) = &self.base {
            self.index
                .save(base)
                .context("Не удалось сохранить список аккаунтов")?;
        }
        Ok(())
    }

    fn switch(&mut self, target: u32, keep: bool) -> Result<()> {
        if target == self.slot {
            return Ok(());
        }
        let ctx = self.current.context.clone();
        let old = &mut self.current;
        if old.settings_save_after.is_some() {
            old.persist_app_settings();
        }
        if old.ayu_save_after.is_some() {
            old.persist_ayu_settings();
        }
        ui::media_view::close(old);
        #[cfg(windows)] old.tonsite.close();
        old.connection_ui=None;
        #[cfg(windows)]
        old.autoplay.clear();
        ui::stories::close(old);
        old.media_settings.leave();
        old.pending_media_send = None;
        old.voice.cleanup(None, false);
        old.voice.stop_notes();
        old.extras.music = Default::default();
        old.show_menu = false;
        old.show_settings = false;
        old.forwarding.close_picker();
        old.storage_ui.close();
        old.accounts.downloads.clear();
        old.privacy.leave();
        old.privacy_overview.leave();
        old.devices.close();
        old.accounts.avatars.clear();
        old.accounts.unread.clear();
        old.accounts.request = None;
        // egui caches popups, selections, input field undo stacks and previews
        // by widget id. Those ids are not globally unique across sessions.
        ctx.memory_mut(|m| {
            m.data.clear();
            if let Some(focus) = m.focused() {
                m.surrender_focus(focus);
            }
        });
        let mut next = if let Some(next) = self.background.remove(&target) {
            next
        } else {
            let base = self
                .base
                .as_ref()
                .context("Системная папка приложения недоступна")?;
            Box::new(RAyugramApp::with_paths(
                &ctx,
                Some(Index::paths(base, target)),
                None,
                old.passcode.clone(),
            ))
        };
        next.share_connection(&old.settings.connection);
        next.settings = old.settings.clone();
        let was_filtering_blocked = next.ayu.filters_enabled && next.ayu.hide_from_blocked;
        next.ayu = old.ayu.clone();
        if !was_filtering_blocked {
            ui::settings_privacy::Overview::load_blocked_for_filters(&mut next);
        }
        next.interface_scale = old.interface_scale;
        next.fallback_avatars.clear();
        next.fallback_avatar_order.clear();
        ui::refresh_corners(&next);
        next.filter_dirty = true;
        next.accounts.rows.clone_from(&self.index.entries);
        next.accounts.can_return = self.index.entries.iter().any(|e| e.slot != target);
        let previous = std::mem::replace(old, next);
        if keep {
            self.background.insert(self.slot, previous);
        }
        self.slot = target;
        ctx.request_repaint();
        Ok(())
    }

    fn reconcile(&mut self) -> Result<()> {
        let request = self.current.accounts.request.take();
        if self.current.screen == Screen::Main && self.current.account.id > 0 {
            self.current.accounts.can_return = false;
            let account = &self.current.account;
            // The phone login path can resolve to an already open user too.
            if let Some(existing) = self
                .index
                .entries
                .iter()
                .find(|e| e.id == account.id && e.slot != self.slot)
            {
                return self.switch(existing.slot, false);
            }
            if self.index.register(self.slot, account) {
                self.sync_index()?;
            }
            match request {
                Some(Request::Add) if self.current.accounts.can_add() => {
                    let slot = self.index.reserve(
                        self.base
                            .as_ref()
                            .context("Системная папка приложения недоступна")?,
                    )?;
                    self.switch(slot, true)?;
                }
                Some(Request::JumpToDownload{account,chat,message})=>{
                    // Never activate a recycled slot or reopen a logged-out session.
                    let target=self.background.iter().find(|(_,other)|
                        other.screen==Screen::Main && !other.accounts.session_ended
                        && other.account.id==account
                        && other.downloads.as_ref().is_some_and(|d|d.account()==account))
                        .map(|(slot,_)|*slot);
                    if let Some(target)=target{
                        self.switch(target,true)?;
                        self.current.open_search_message(chat,message);
                    }
                }
                Some(Request::Activate(slot))
                    if self.index.entries.iter().any(|e| e.slot == slot) =>
                {
                    self.switch(slot, true)?;
                }
                _ => {}
            }
        } else if self.current.accounts.session_ended
            && self.index.entries.iter().any(|e| e.slot == self.slot)
        {
            self.index.entries.retain(|e| e.slot != self.slot);
            let fallback = self.index.entries.first().map(|e| e.slot);
            self.index.active = fallback.unwrap_or(self.slot);
            self.sync_index()?;
            if let Some(slot) = fallback {
                self.switch(slot, false)?;
            } else {
                self.current.accounts.can_return = false;
            }
        } else if matches!(request, Some(Request::Cancel)) && self.current.accounts.can_return {
            if let Some(target) = self
                .index
                .entries
                .iter()
                .filter(|e| e.slot != self.slot)
                .min_by_key(|e| e.slot != self.index.active)
                .map(|e| e.slot)
            {
                self.current.stop_qr();
                self.switch(target, false)?;
            }
        }
        Ok(())
    }
}

impl eframe::App for Domain {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        self.current.clear_color(visuals)
    }
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.current.logic(ctx, frame);
        let online=self.background.values().any(|other|other.network.monitor.connected());
        self.current.rotate_connection(ctx,online);
        for other in self.background.values_mut(){
            other.share_connection(&self.current.settings.connection);
        }
        if let Err(e) = self.reconcile() {
            self.current.global_error = Some(e.to_string());
        }
        let deadline = Instant::now() + Duration::from_millis(2);
        self.current.accounts.downloads.clear();
        let in_downloads=self.current.screen==Screen::Main && !self.current.ayu.streamer_mode;
        let mut expired = false;
        self.background.retain(|slot, other| {
            for _ in 0..16 {
                if Instant::now() >= deadline {
                    ctx.request_repaint();
                    break;
                }
                let Ok(event) = other.event_receiver.try_recv() else {
                    break;
                };
                // Keep history and counters up to date without treating the
                // last selected dialog or forum as visible in this account.
                other.handle_session_event(event, false);
            }
            if other.accounts.session_ended {
                self.index.entries.retain(|e| e.slot != *slot);
                if self.index.active == *slot {
                    self.index.active = self.index.entries.first().map_or(self.slot, |e| e.slot);
                }
                expired = true;
                return false;
            }
            let id = other.account.id;
            if in_downloads && other.screen==Screen::Main && id>0 && !other.ayu.streamer_mode
                && let Some(manager)=other.downloads.as_ref().filter(|manager|manager.account()==id){
                self.current.accounts.downloads.push(manager.clone());
            }
            if let Some(texture) = other.avatars.get(&id) {
                self.current.accounts.avatars.insert(id, texture.clone());
            }
            self.current
                .accounts
                .unread
                .insert(id, other.folder_unread(super::ALL_CHATS_FILTER_ID));
            true
        });
        if let Some(target)=ui::notifications::present(&mut self.current,&mut self.background){
            if !target.belongs(&self.current)
                && let Some(slot)=self.background.iter().find(|(_,session)|target.belongs(session)).map(|(slot,_)|*slot)
                && let Err(error)=self.switch(slot,true){
                self.current.global_error=Some(error.to_string());
            }
            target.open(&mut self.current);
        }
        if expired {
            self.current.accounts.can_return =
                self.index.entries.iter().any(|e| e.slot != self.slot);
            if let Err(e) = self.sync_index() {
                self.current.global_error = Some(e.to_string());
            }
        }
        self.update_presence(ctx,true);
    }
    fn ui(&mut self, root: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.current.ui(root, frame);
        if self.current.accounts.request.is_some() {
            root.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: i64) -> Account {
        Account {
            id,
            name: format!("User {id}"),
            ..Default::default()
        }
    }

    #[test]
    fn registry_keeps_legacy_paths_skips_stale_slots_and_rejects_duplicates() -> Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "rayu-index-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&dir)?;
        let base = AppPaths {
            session: dir.join("session.sqlite3"),
            settings: dir.join("settings.toml"),
            ayu_database: dir.join("ayudata.db"),
            ayu_media: dir.join("ayu_media"),
            ayu_settings: dir.join("ayu_settings.json"),
        };
        let mut index = Index::load(&base)?;
        assert_eq!(Index::paths(&base, 0).session, base.session);
        index.register(0, &account(10));
        index.register(1, &account(20));
        assert_eq!(index.reserve(&base)?, 2);
        assert_eq!(index.reserve(&base)?, 3);
        let secondary = Index::paths(&base, 2);
        assert_ne!(secondary.session, base.session);
        assert_ne!(secondary.ayu_database, base.ayu_database);
        assert_ne!(secondary.ayu_media, base.ayu_media);
        index.save(&base)?;
        let saved = Index::load(&base)?;
        assert_eq!(saved.entries, index.entries);
        assert_eq!(saved.active, 1);
        index.entries[0].id = 20;
        index.save(&base)?;
        assert!(Index::load(&base).is_err());
        fs::remove_file(Index::path(&base))?;
        for child in ["accounts/2", "accounts/3", "accounts", ""] {
            fs::remove_dir(dir.join(child))?;
        }
        Ok(())
    }

    #[test]
    fn cap_tracks_premium_accounts_and_never_exceeds_two_hundred() {
        let mut selector = Selector::default();
        for slot in 0..100 {
            assert!(selector.can_add());
            selector.rows.push(Entry {
                slot,
                id: i64::from(slot) + 1,
                name: String::new(),
                premium: false,
            });
        }
        selector.add();
        assert!(selector.request.is_none());
        for slot in 100..200 {
            selector.rows[(slot - 100) as usize].premium = true;
            assert!(selector.can_add());
            selector.rows.push(Entry {
                slot,
                id: i64::from(slot) + 1,
                name: String::new(),
                premium: true,
            });
        }
        assert!(!selector.can_add());
    }

    #[test]
    fn hidden_session_keeps_the_last_open_dialog_unread() {
        let mut session = RAyugramApp::isolated(&egui::Context::default());
        session.account = account(10);
        session.screen = Screen::Main;
        session.selected_chat = Some(100);
        let mut chat = super::super::test_dialog(100);
        chat.top_message = 1;
        chat.unread = 0;
        session.chats.push(chat.clone());
        for (id, active, expected) in [(2, false, 1), (3, false, 2), (4, true, 0)] {
            chat.top_message = id;
            session.handle_session_event(
                crate::telegram::Event::NewMessage {
                    chat: chat.clone(),
                    message: super::super::history_test_message(id),
                    notification: None,
                },
                active,
            );
            assert_eq!(session.chats[0].unread, expected);
            assert!(session.message(100, id).is_some());
        }
    }

    #[test]
    fn switching_cancel_duplicate_and_logout_keep_sessions_isolated() -> Result<()> {
        let ctx = egui::Context::default();
        let session = |id| {
            let mut app = Box::new(RAyugramApp::isolated(&ctx));
            app.account = account(id);
            app.screen = Screen::Main;
            app.drafts.insert(100, format!("draft {id}"));
            app
        };
        let mut state = Domain {
            base: None,
            index: Index::default(),
            slot: 0,
            current: session(10),
            background: Default::default(),
        };
        state.reconcile()?;
        state.background.insert(1, session(20));
        state.switch(1, true)?;
        state.reconcile()?;
        assert_eq!(state.index.active, 1);
        assert_eq!(state.current.window_title(), state.current.account.name);
        state.current.settings.window_title.hide_account_name = true;
        assert_eq!(state.current.window_title(), "RAyugram");
        assert_eq!(state.current.accounts.known_ids(), [10, 20]);
        state.current.accounts.activate(0);
        state.reconcile()?;
        state.reconcile()?;
        assert_eq!(state.current.drafts[&100], "draft 10");
        assert_eq!(state.background[&1].drafts[&100], "draft 20");
        state
            .background
            .insert(2, Box::new(RAyugramApp::isolated(&ctx)));
        state.switch(2, true)?;
        state.current.accounts.cancel();
        state.reconcile()?;
        assert_eq!(state.slot, 0);
        state.background.insert(3, session(20));
        state.switch(3, true)?;
        state.reconcile()?;
        assert_eq!(state.slot, 1);
        assert_eq!(state.index.entries.len(), 2);
        state.current.accounts.session_ended = true;
        state.current.screen = Screen::Login;
        state.reconcile()?;
        assert_eq!(state.current.accounts.known_ids(), [10]);
        assert_eq!(state.current.drafts[&100], "draft 10");
        Ok(())
    }
    #[test]
    fn presence_follows_focus_not_background_accounts_and_honors_per_account_ghost() {
        use crate::telegram::{Command, TelegramHandle};
        let ctx = egui::Context::default();
        let session = |id| {
            let mut app = Box::new(RAyugramApp::isolated(&ctx));
            app.account = account(id);
            app.auth_generation = id as u64 + 1;
            app.connecting = false;
            app.connection_failed = false;
            app.screen = Screen::Main;
            let (worker, rx) = TelegramHandle::capture();
            app.worker = Some(worker);
            (app, rx)
        };
        let (first, mut a) = session(10);
        let (other, mut b) = session(22);
        let mut domain = Domain {
            base: None, index: Index::default(), slot: 0, current: first,
            background: [(1,other)].into_iter().collect(),
        };
        domain.current.ayu.use_global_ghost_mode = false;
        domain.current.ayu.set_ghost_mode_enabled(22, true);
        let draw = |d: &mut Domain, main: bool, child: bool, unlocked: bool| {
            let mut raw = egui::RawInput { focused: main, ..Default::default() };
            raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().focused = Some(main);
            if child {
                raw.viewports.insert(egui::ViewportId::from_hash_of("movie"),
                    egui::ViewportInfo { focused: Some(true), ..Default::default() });
            }
            ctx.run_ui(raw, |_| d.update_presence(&ctx, unlocked)).textures_delta.clear();
        };
        draw(&mut domain,true,false,true);
        assert!(matches!(a.try_recv(), Ok(Command::Presence(i)) if i.focused && i.allow && i.account == 10 && i.generation == 11));
        assert!(matches!(b.try_recv(), Ok(Command::Presence(i)) if !i.focused && !i.allow && i.offline_after));
        draw(&mut domain,false,false,true);
        assert!(matches!(a.try_recv(), Ok(Command::Presence(i)) if !i.focused));
        draw(&mut domain,false,true,true);
        assert!(matches!(a.try_recv(), Ok(Command::Presence(i)) if i.focused));
        draw(&mut domain,false,true,false);
        assert!(matches!(a.try_recv(), Ok(Command::Presence(i)) if !i.focused));
        domain.current.ayu.set_ghost_mode_enabled(10,true);
        draw(&mut domain,true,false,true);
        assert!(matches!(a.try_recv(), Ok(Command::Presence(i)) if i.focused && !i.allow && i.offline_after));
        assert!(b.try_recv().is_err());
    }
}
