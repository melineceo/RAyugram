use super::*;
use crate::{storage::downloads::Origin, ui::media_view::saved::Notice};
use std::path::PathBuf;

#[derive(Default)]
pub(super) struct State {
    pending: HashMap<(i64, i32), (u64, bool)>,
    pub(super) notice: Option<Notice>,
}
pub(super) fn begin(app: &mut RAyugramApp, key: (i64, i32), always_ask: bool) {
    let view = &app.story_view;
    let Some(c) = view.content.as_ref().filter(|v| v.can_download) else {
        return;
    };
    if view.queue.get(view.index) != Some(&key) || view.saving.pending.contains_key(&key) {
        return;
    }
    let Some(manager) = app
        .downloads
        .as_ref()
        .filter(|m| m.account() == app.account.id && app.worker.is_some())
    else {
        app.story_view.saving.notice = Some(Notice::error("Загрузчик файлов недоступен".into()));
        return;
    };
    let mut preferences = app.settings.downloads.clone();
    preferences.ask |= always_ask;
    let media_id = c.media_id;
    let video = matches!(c.media, StoryMedia::Video(_));
    let ticket = manager.start(Origin {
        chat: key.0,
        message: 0,
        media: media_id,
        can_forward: false,
        caption: false,
    });
    let target = target(app, key);
    app.story_view
        .saving
        .pending
        .insert(key, (target.token, video));
    app.send(Command::SaveStory {
        target,
        media_id,
        preferences,
        ticket,
    });
}

pub(crate) fn saved(
    app: &mut RAyugramApp,
    target: Target,
    result: Result<Option<(PathBuf, Option<String>)>, String>,
) {
    let key = (target.peer, target.id);
    let view = &mut app.story_view;
    let Some(&(token, video)) = view.saving.pending.get(&key) else {
        return;
    };
    if target.token != token {
        return;
    }
    view.saving.pending.remove(&key);
    let here = view.matches(target);
    match result {
        Err(e) if here => view.saving.notice = Some(Notice::error(e)),
        Err(e) => app.global_error = Some(e),
        Ok(None) => (),
        Ok(Some((path, warning))) => {
            if here {
                view.saving.notice = Some(Notice::saved(path, video));
            } else {
                app.status_notice = Some(("История сохранена".into(), Instant::now()));
            }
            if let Some(w) = warning {
                app.global_error = Some(w);
            }
        }
    }
}
