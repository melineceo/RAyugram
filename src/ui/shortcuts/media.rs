//! Desktop playback and viewer commands are scoped to the active window.
//! No system-wide media keys are registered.
use super::{Action, ENTRIES, MediaKey, Overrides, RAyugramApp, chord};
use eframe::egui::{self, Event};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ViewerAction {
    Fullscreen,
    Playback(MediaKey),
}

fn take_key(input: &mut egui::InputState, keys: &Overrides, accept: impl Fn(ViewerAction) -> bool) -> Option<ViewerAction> {
    if input.events.iter().any(|e|matches!(e,Event::Ime(_))) {return None;}
    let (pos,action)=input.events.iter().enumerate().find_map(|(pos,event)|{
        let Event::Key{key,modifiers,pressed:true,repeat:false,..}=event else{return None;};
        if modifiers.ctrl && modifiers.alt && input.events.iter().any(|e|matches!(e,Event::Text(_))){return None;}
        let name=chord(*key,*modifiers)?;
        ENTRIES.iter().filter_map(|entry|{
            let action=match entry.action {
                Action::Fullscreen=>ViewerAction::Fullscreen,
                Action::Media(key)=>ViewerAction::Playback(key),
                _=>return None,
            };
            (accept(action) && entry.keys(keys).contains(&name)).then_some((pos,action))
        }).next()
    })?;
    if let Event::Key{key,modifiers,..}=input.events.remove(pos)
        && modifiers.shift && !modifiers.ctrl && !modifiers.alt {
        input.events.retain(|e|!matches!(e,Event::Text(t) if t.eq_ignore_ascii_case(key.symbol_or_name())));
    }
    Some(action)
}

pub(crate) fn viewer_action(ui:&egui::Ui, keys:&Overrides, video:bool, playable:bool) -> Option<ViewerAction> {
    ui.input_mut(|input|take_key(input,keys, |action|match action {
        ViewerAction::Fullscreen=>video,
        ViewerAction::Playback(MediaKey::Previous|MediaKey::Next)=>true,
        ViewerAction::Playback(_)=>playable,
    }))
}

fn active(app:&RAyugramApp)->bool{
    #[cfg(windows)] if app.voice.round.is_some(){return true;}
    app.voice.pending.is_some() || app.voice.playing.is_some() || app.extras.music.active()
}
pub(super) fn player_keys(ui:&egui::Ui,app:&mut RAyugramApp) {
    if !active(app) || app.voice.recording.is_some(){return;}
    let result=ui.input_mut(|i|take_key(i,&app.settings.shortcuts, |action|matches!(action,ViewerAction::Playback(_))));
    if let Some(ViewerAction::Playback(key))=result {perform(app,key);}
}

pub(super) fn perform(app:&mut RAyugramApp, key:MediaKey) -> bool {
    if app.voice.recording.is_some(){return false;}
    if app.voice.active_note().is_some() {
        return crate::ui::voice::player::shortcut(app,key);
    }
    crate::ui::extras::music::shortcut(app,key)
}

// Windows exposes distinct PLAY and PAUSE commands in addition to the
// play/pause toggle understood by winit. Leave the latter to winit to avoid
// toggling twice. The window procedure only queues these two commands.
#[cfg(windows)]
pub(crate) fn native_button(app:&mut RAyugramApp, name:&str) {
    use super::{state_id, Editor, save};
    if app.passcode.locked() || app.show_logout || app.show_read_all {return;}
    if app.show_settings && app.settings_page==crate::ui::SettingsPage::Shortcuts
        && let Some(mut state)=app.context.data(|d|d.get_temp::<Editor>(state_id()))
        && let Some((entry,slot))=state.recording.take() {
        state.assign(&mut app.settings.shortcuts,entry,slot,Some(name.to_owned()));
        app.context.data_mut(|d|d.insert_temp(state_id(),state));
        save(app);
        return;
    }
    if crate::ui::media_view::is_modal(app) {return;}
    let Some(action) = ENTRIES.iter().find(|e|e.keys(&app.settings.shortcuts).iter().any(|s|s==name)).map(|e|e.action) else{return;};
    if let Action::Media(key)=action {
        if active(app) {perform(app,key);}
    } else if !app.show_settings && !app.show_menu && app.context.input(|i|i.focused) {
        // These commands normally arrive before an egui Ui exists. Dispatch
        // in the same interactive frame and never carry it into a new chat.
        let ctx=&app.context;
        let token=(ctx.cumulative_frame_nr(),action);
        ctx.data_mut(|d|d.insert_temp(egui::Id::unique("native-media-command"),Some(token)));
        ctx.request_repaint();
    }
}

#[cfg(windows)]
pub(super) fn take_native(ctx:&egui::Context)->Option<Action>{
    if ctx.viewport_id()!=egui::ViewportId::ROOT{return None;}
    let (frame,action)=ctx.data_mut(|d|d.remove_temp::<Option<(u64,Action)>>(egui::Id::unique("native-media-command")))??;
    (ctx.cumulative_frame_nr()<=frame+1).then_some(action)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context,Key,Modifiers,RawInput};
    fn event(key:Key)->Event{
        Event::Key{key,pressed:true,repeat:false,physical_key:None,modifiers:Modifiers::NONE}
    }
    #[test]
    fn viewer_shortcuts_consume_only_applicable_keys_once() {
        let ctx=Context::default();
        let mut keys=Overrides::new();
        let entry=ENTRIES.iter().find(|e|e.action==Action::Fullscreen).unwrap();
        keys.insert(entry.id.clone(),vec!["F9".into()]);
        let mut actions=Vec::new();
        let mut out=ctx.run_ui(RawInput{events:vec![event(Key::F9),event(Key::MediaPlayPause),event(Key::MediaTrackPrevious)],..Default::default()},|ui|{
            while let Some(a)=viewer_action(ui,&keys,false,true){actions.push(a);}
            if let Some(a)=viewer_action(ui,&keys,true,true){actions.push(a);}
        });
        out.textures_delta.clear();
        assert_eq!(actions,[ViewerAction::Playback(MediaKey::PlayPause),ViewerAction::Playback(MediaKey::Previous),ViewerAction::Fullscreen]);
    }
    #[test]
    fn media_stop_cancels_pending_voice_and_respects_rebinding() {
        let ctx=Context::default();
        let mut app=RAyugramApp::isolated(&ctx);
        app.voice.pending=Some((33,51,10));
        app.settings.shortcuts.insert("media_stop".into(),vec!["F10".into()]);
        for (key,pending) in [(Key::MediaStop,true),(Key::F10,false)] {
            let mut out=ctx.run_ui(RawInput{events:vec![event(key)],..Default::default()},|ui|super::super::dispatch(ui,&mut app));
            out.textures_delta.clear();
            assert_eq!(app.voice.pending.is_some(),pending);
        }
    }
}
