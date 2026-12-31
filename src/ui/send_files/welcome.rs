//! Use the regular media confirmation UI, but never construct a send batch.
//! A welcome message cannot be scheduled, grouped or sent to a chat.
use super::*;
use crate::telegram::{
    group_admin::welcome::{File, Request},
    settings_security::labels::tr,
};

#[derive(Default)]
pub(in crate::ui) struct Attachment {
    loading: Option<Load>,
    form: Option<Box<Form>>,
}

fn target_for(app: &App, chat: i64) -> Target {
    Target {
        chat,
        account: app.account.id,
        generation: app.auth_generation,
        queue: false,
        author: None,
        direct: None,
        topic: None,
        reply: None,
    }
}

fn prepare(app: &App, form: &Form, sticker: bool) -> Result<Request, String> {
    if !form.welcome || form.target != target_for(app, form.target.chat) || app.signing_out {
        return Err("Получатель изменился.".into());
    }
    let [item] = form.items.as_slice() else {
        return Err(tr("lng_send_media_invalid_files", "Не удалось выбрать файл.").to_owned());
    };
    let text = if !sticker && item.caption_allowed(form.way) {
        form.emoji.outgoing(form.caption.trim())
    } else {
        Default::default()
    };
    let limit =
        crate::telegram::MAX_ATTACHMENT_CAPTION_UTF16 * if app.account.premium { 2 } else { 1 };
    if text.text.encode_utf16().count() > limit {
        return Err(format!("Сократите подпись до {limit} символов."));
    }
    if sticker && item.kind != Kind::Photo {
        return Err("Для стикера выберите одно изображение.".into());
    }
    let file = File::Local {
        item: item.clone(),
        way: form.way,
        sticker,
        invert: form.invert && !sticker && attachments::invert_allowed(&form.items, form.way),
    };
    Ok(Request::Send {
        text,
        file: Some(Box::new(file)),
        random_id: uuid::Uuid::new_v4().as_u64_pair().1 as i64,
    })
}

impl Attachment {
    pub(in crate::ui) fn active(&self) -> bool {
        self.loading.is_some() || self.form.is_some()
    }
    pub(in crate::ui) fn pick(
        &mut self,
        app: &App,
        chat: i64,
        paths: Option<Vec<PathBuf>>,
        photos: Option<bool>,
    ) {
        if self.active() {
            return;
        }
        let target = target_for(app, chat);
        // Native single-file picker. Explicit paths (paste/drop) are checked on return.
        let mut load = start(app, target, Task::Replace(0), paths, None);
        load.task = Task::Open(photos);
        self.loading = Some(load);
    }
    pub(in crate::ui) fn open(
        &mut self,
        app: &App,
        chat: i64,
        item: Item,
        photos: Option<bool>,
        draft: &str,
        marks: &DraftEmoji,
    ) {
        let mut form = Form::new(app, target_for(app, chat), vec![item], photos);
        form.welcome = true;
        form.caption = draft.to_owned();
        form.original.clear();
        form.emoji = marks.clone();
        self.form = Some(Box::new(form));
    }
    pub(in crate::ui) fn show(
        &mut self,
        root: &egui::Ui,
        app: &mut App,
        chat: i64,
        draft: &str,
        marks: &DraftEmoji,
    ) -> Option<Request> {
        let target = target_for(app, chat);
        if let Some(load) = self.loading.take().filter(|load| load.target == target) {
            match load.receiver.try_recv() {
                Ok(Ok(Loaded::Cancel)) => (),
                Ok(Ok(Loaded::Files(mut files))) if files.len() == 1 => {
                    let item = files.remove(0);
                    match load.task {
                        Task::Open(way) => self.open(app, chat, item, way, draft, marks),
                        Task::Replace(i) => {
                            if let Some(f) = self.form.as_mut() {
                                f.replace(i, item)
                            }
                        }
                        _ => (),
                    }
                }
                Ok(Ok(Loaded::Editor(image))) => {
                    if let (Some(f), Task::Edit(i)) = (&mut self.form, load.task) {
                        f.dialog = Some(Dialog::Editor(
                            i,
                            Box::new(editor::Editor::attachment(&app.context, &image)),
                        ));
                    }
                }
                Err(mpsc::TryRecvError::Empty) => self.loading = Some(load),
                other => {
                    let e = if let Ok(Err(e)) = other {
                        e
                    } else {
                        tr("lng_send_media_invalid_files", "Не удалось выбрать файл.").into()
                    };
                    if let Some(f) = self.form.as_mut() {
                        f.error = Some((e, Instant::now()))
                    } else {
                        app.status_notice = Some((e, Instant::now()))
                    }
                }
            }
        }
        let f = self.form.as_mut().filter(|f| f.target == target)?;
        let action = view::show(root, app, f, self.loading.is_some());
        if !matches!(action, Action::None) {
            root.ctx().request_repaint();
        }
        match action {
            Action::Cancel | Action::Remove(_) => *self = Self::default(),
            _ if self.loading.is_some() => (),
            Action::Load(task @ (Task::Edit(0) | Task::Replace(0))) => {
                let item = matches!(task, Task::Edit(0)).then(|| f.items[0].clone());
                self.loading = Some(start(app, target, task, None, item));
            }
            Action::Rename(0) => {
                let name = std::path::Path::new(&f.items[0].name)
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                f.dialog = Some(Dialog::Rename(0, name, true));
            }
            Action::Caption(0) => f.dialog = Some(Dialog::Caption(0, f.caption.clone(), true)),
            Action::Submit(_, sticker) => match prepare(app, f, sticker) {
                Err(err) => f.error = Some((err, Instant::now())),
                Ok(request) => {
                    let preferences = f.preferences(app.settings.send_files);
                    if preferences != app.settings.send_files {
                        app.settings.send_files = preferences;
                        app.settings_save_after = Some(Instant::now() + Duration::from_millis(150));
                    }
                    self.form = None;
                    return Some(request);
                }
            },
            _ => (),
        }
        None
    }
}

#[cfg(test)]
#[test]
fn welcome_preview_is_single_file_account_bound_and_preserves_the_caption() {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let chat = -5552877549;
    let photo = Item::from_image(image::RgbaImage::from_pixel(
        240,
        375,
        image::Rgba([10, 20, 90, 255]),
    ));
    let mut a = Attachment::default();
    a.open(
        &app,
        chat,
        photo.clone(),
        Some(true),
        "Подпись",
        &Default::default(),
    );
    let form = a.form.as_mut().unwrap();
    form.invert = true;
    assert!(
        matches!(prepare(&app,form,false).unwrap(),Request::Send{file:Some(file),text,..} if text.text=="Подпись" && matches!(*file,File::Local{invert:true,..}))
    );
    let r = prepare(&app, form, true).unwrap();
    assert!(
        matches!(r,Request::Send{file:Some(file),text,..} if text.text.is_empty() && matches!(*file,File::Local{sticker:true,invert:false,..}))
    );
    form.items.push(photo);
    assert!(prepare(&app, form, false).is_err());
    form.items.pop();
    app.auth_generation += 1;
    assert!(prepare(&app, form, false).is_err());
}
