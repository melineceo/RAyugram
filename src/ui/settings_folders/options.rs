//! Settings::BuildTagsSection, BuildViewSection and BuildTabsModeSection.
use super::*;
use crate::config::FolderTabMode;
use crate::ui::{SettingsPage, appearance, window};

#[derive(Default)]
pub(crate) struct Options {
    pub(super) arrangement: arrangement::State,
    server_tags: bool,
    desired_tags: Option<(bool, Instant)>,
    sending: Option<(u64, bool)>,
}

impl Options {
    pub(crate) fn owns(&self, token: u64) -> bool {
        self.arrangement.owns(token) || self.sending.is_some_and(|(id, _)| id == token)
    }

    pub(crate) fn snapshot(&mut self, value: bool) -> bool {
        if self.sending.is_none() {
            self.server_tags = value;
        }
        self.desired_tags
            .map(|v| v.0)
            .or_else(|| self.sending.map(|v| v.1))
            .unwrap_or(value)
    }

    fn change_tags(&mut self, value: bool, now: Instant) {
        let in_progress = self.sending.map_or(self.server_tags, |v| v.1);
        self.desired_tags =
            (value != in_progress).then_some((value, now + Duration::from_millis(500)));
    }
}

pub(crate) fn sync(app: &mut RAyugramApp, leaving: bool) {
    manage::advance(app, leaving);
    if leaving {
        app.folder_editor.intro_since = None;
    }
    let Some((value, deadline)) = app.folder_options.desired_tags else {
        return;
    };
    if !app.account.premium || app.ayu.streamer_mode {
        app.folder_options.desired_tags = None;
        app.filter_tags_enabled = app.folder_options.server_tags;
        return;
    }
    if app.folder_options.sending.is_some() {
        return;
    }
    if !leaving && deadline > Instant::now() {
        app.context
            .request_repaint_after(deadline.saturating_duration_since(Instant::now()));
        return;
    }
    app.folder_options.desired_tags = None;
    if app.folder_options.server_tags != value {
        let token = app.next_request_id();
        app.folder_options.sending = Some((token, value));
        app.send(Command::SaveFolder {
            account: app.account.id,
            generation: app.auth_generation,
            token,
            request: FolderRequest::ToggleTags(value),
        });
    }
}

pub(crate) fn finish(app: &mut RAyugramApp, token: u64, result: Result<Outcome, String>) {
    if app.folder_options.arrangement.owns(token) {
        arrangement::receive(app, token, result);
        return;
    }
    let state = &mut app.folder_options;
    if !state.owns(token) {
        return;
    }
    state.sending = None;
    match result {
        Ok(Outcome::Tags(value)) => state.server_tags = value,
        Err(error) => app.global_error = Some(error),
        _ => {}
    }
    app.filter_tags_enabled = state.desired_tags.map_or(state.server_tags, |v| v.0);
}

pub(super) fn show(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    ui.add_space(6.);
    divide(ui);
    ui.add_space(6.);
    let premium = app.account.premium;
    let mut value = app.filter_tags_enabled && premium;
    if appearance::lockable_toggle_row(
        ui,
        "Теги для чатов",
        &mut value,
        !app.ayu.streamer_mode,
        !premium,
    ) {
        if premium {
            app.folder_options.change_tags(value, Instant::now());
            app.filter_tags_enabled = value;
            ui.ctx().request_repaint();
        } else {
            app.open_settings(SettingsPage::Premium);
        }
    }
    ui.add_space(6.);
    let hint = "Названия папок рядом с каждым чатом в списке.";
    if premium {
        appearance::divider_text(ui, hint);
    } else if appearance::divider_text_with_link(ui, hint, "Telegram Premium") {
        app.open_settings(SettingsPage::Premium);
    }
    let mut horizontal = app.settings.horizontal_folders;
    let mut mode = app.settings.folder_tab_mode;
    if ui.ctx().content_rect().width() >= window::WINDOW_MIN_WIDTH + window::WINDOW_FILTERS_WIDTH {
        ui.add_space(6.);
        subsection_title(ui, "Расположение вкладок");
        for (value, label) in [(false, "Слева от чатов"), (true, "Над чатами")]
        {
            if appearance::radio_row(ui, label, horizontal == value) {
                horizontal = value;
            }
        }
    }
    ui.add_space(6.);
    subsection_title(ui, "Отображение вкладок");
    for (value, label) in [
        (FolderTabMode::Default, "По умолчанию"),
        (FolderTabMode::TextOnly, "Только названия"),
        (FolderTabMode::TextAndIcons, "Названия и значки"),
        (FolderTabMode::IconsOnly, "Только значки"),
    ] {
        if appearance::radio_row(ui, label, mode == value) {
            mode = value;
        }
    }
    ui.add_space(12.);
    app.set_folder_layout(horizontal, mode);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_click_respects_premium_and_streamer_rights_before_any_write() {
        use egui::{
            Event,
            PointerButton::{Primary, Secondary},
            RawInput, Rect, Vec2, pos2,
        };
        for (premium, streamer, button, open, change) in [
            (false, false, Secondary, false, false),
            (false, false, Primary, true, false),
            (false, true, Primary, false, false),
            (true, true, Primary, false, false),
            (true, false, Primary, false, true),
        ] {
            let ctx = egui::Context::default();
            let mut app = RAyugramApp::isolated(&ctx);
            app.filter_tags_enabled = false;
            app.account.premium = premium;
            app.ayu.streamer_mode = streamer;
            app.settings_page = SettingsPage::Folders;
            app.show_settings = true;
            let pos = pos2(356., 39.);
            for click in [None, Some(true), Some(false)] {
                let mut events = vec![Event::PointerMoved(pos)];
                if let Some(pressed) = click {
                    events.push(Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers: Default::default(),
                    });
                }
                let mut out = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), Vec2::new(392., 600.))),
                        events,
                        ..RawInput::default()
                    },
                    |ui| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        show(ui, &mut app);
                    },
                );
                out.textures_delta.clear();
            }
            assert_eq!(
                app.settings_page == SettingsPage::Premium,
                open,
                "premium {premium}, streamer {streamer}, {button:?}"
            );
            assert_eq!(app.filter_tags_enabled, change);
            assert_eq!(app.folder_options.desired_tags.is_some(), change);
            assert!(app.folder_options.sending.is_none());
        }
    }

    #[test]
    fn tag_writes_are_coalesced_and_a_stale_snapshot_does_not_cancel_the_choice() {
        let now = Instant::now();
        let mut state = Options::default();
        assert!(!state.snapshot(false));
        state.change_tags(true, now);
        assert!(state.snapshot(false));
        assert_eq!(
            state.desired_tags,
            Some((true, now + Duration::from_millis(500)))
        );
        state.change_tags(false, now);
        assert!(state.desired_tags.is_none());
        state.sending = Some((12, true));
        state.change_tags(false, now);
        assert!(!state.snapshot(true));
        assert!(state.owns(12) && !state.owns(13));
    }

    #[test]
    fn folder_tag_request_is_premium_only_and_rolls_back_only_matching_failure() {
        let mut app = RAyugramApp::isolated(&egui::Context::default());
        let (worker, mut events) = crate::telegram::TelegramHandle::capture();
        app.worker = Some(worker);
        app.account.id = 42;
        app.account.premium = false;
        app.folder_options.change_tags(true, Instant::now());
        sync(&mut app, true);
        assert!(events.try_recv().is_err());
        assert!(!app.filter_tags_enabled);
        app.account.premium = true;
        app.filter_tags_enabled = true;
        app.folder_options.change_tags(true, Instant::now());
        sync(&mut app, false);
        assert!(events.try_recv().is_err());
        sync(&mut app, true);
        let Ok(Command::SaveFolder {
            account: 42,
            token,
            request: FolderRequest::ToggleTags(true),
            ..
        }) = events.try_recv()
        else {
            panic!("expected toggle")
        };
        finish(&mut app, token + 1, Err("stale".into()));
        assert!(app.filter_tags_enabled);
        finish(&mut app, token, Err("failed".into()));
        assert!(!app.filter_tags_enabled);
        assert_eq!(app.global_error.as_deref(), Some("failed"));
        sync(&mut app, true);
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn folder_placement_survives_settings_roundtrip_and_default_depends_on_axis() {
        let mut settings = crate::config::Settings::default();
        assert!(!settings.horizontal_folders);
        assert!(!settings.folder_tab_mode.icons(true));
        assert!(settings.folder_tab_mode.icons(false));
        for mode in [
            FolderTabMode::Default,
            FolderTabMode::TextOnly,
            FolderTabMode::TextAndIcons,
            FolderTabMode::IconsOnly,
        ] {
            for horizontal in [true, false] {
                settings.folder_tab_mode = mode;
                settings.horizontal_folders = horizontal;
                let restored: crate::config::Settings =
                    serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
                assert_eq!(
                    (restored.folder_tab_mode, restored.horizontal_folders),
                    (mode, horizontal)
                );
            }
        }
    }
}
