use super::{Arc, Duration, Instant, Item, RAyugramApp, egui};
use crate::config::DownloadFolder;
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    sync::mpsc,
};

#[derive(Default)]
pub(super) struct State {
    worker: Option<mpsc::Receiver<io::Result<Option<PathBuf>>>>,
    feedback: Option<(String, Instant)>,
}

fn download(folder: &Path, name: &str, data: &[u8]) -> io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    for n in 0..10000 {
        let suffix = if n == 0 {
            String::new()
        } else {
            format!(" ({n})")
        };
        let path = folder.join(format!("{name}{suffix}.jpg"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut f) => {
                let result = f.write_all(data).and_then(|_| f.flush());
                if let Err(err) = result {
                    drop(f);
                    let _ = std::fs::remove_file(&path);
                    return Err(err);
                }
                return Ok(path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

impl State {
    pub(super) fn save(&mut self, app: &RAyugramApp, p: &Item, bytes: Arc<[u8]>, ask: bool) {
        if self.worker.is_some() {
            return;
        }
        let prefs = &app.settings.downloads;
        let ask = ask || prefs.ask;
        let temp = matches!(prefs.folder, DownloadFolder::Temporary);
        let folder = if temp {
            app.downloads.as_ref().map(|m| m.temporary().to_path_buf())
        } else {
            prefs.folder.directory()
        };
        let name = crate::telegram::clock::local_time(i64::from(p.date)).map_or_else(
            || format!("photo_{}", p.id),
            |time| time.format("photo_%Y-%m-%d_%H-%M-%S").to_string(),
        );
        let (tx, rx) = mpsc::channel();
        let ctx = app.context.clone();
        match std::thread::Builder::new()
            .name("profile-photo-save".into())
            .spawn(move || {
                let _ = tx.send((|| {
                    if ask {
                        let mut dlg = rfd::FileDialog::new()
                            .set_title("Сохранить как...")
                            .set_file_name(format!("{name}.jpg"))
                            .add_filter("JPEG", &["jpg", "jpeg"]);
                        if let Some(dir) = folder.filter(|d| d.is_dir()) {
                            dlg = dlg.set_directory(dir);
                        }
                        let Some(path) = dlg.save_file() else {
                            return Ok(None);
                        };
                        std::fs::write(&path, &*bytes)?;
                        return Ok(Some(path));
                    }
                    let dir = folder
                        .filter(|d| d.is_absolute())
                        .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
                    if temp {
                        crate::storage::downloads::check_folder(&dir)?;
                    }
                    download(&dir, &name, &bytes).map(Some)
                })());
                ctx.request_repaint();
            }) {
            Ok(_) => {
                self.worker = Some(rx);
                self.feedback = None;
            }
            Err(e) => self.feedback = Some((e.to_string(), Instant::now())),
        }
    }
    pub(super) fn poll(&mut self, ctx: &egui::Context) {
        if let Some(receiver) = self.worker.as_ref() {
            let result = match receiver.try_recv() {
                Ok(v) => v,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => Err(io::ErrorKind::Interrupted.into()),
            };
            self.worker = None;
            let text = match result {
                Ok(Some(_)) => "Фотография сохранена".to_owned(),
                Err(e) => format!("Не удалось сохранить фотографию. {e}"),
                Ok(None) => return,
            };
            self.feedback = Some((text, Instant::now()));
        }
        if let Some((_, t)) = &self.feedback {
            let left = Duration::from_secs(3).saturating_sub(t.elapsed());
            if left.is_zero() {
                self.feedback = None;
            } else {
                ctx.request_repaint_after(left);
            }
        }
    }
    pub(super) fn feedback(&self) -> Option<&str> {
        self.feedback.as_ref().map(|p| p.0.as_str())
    }
}
#[test]
fn automatic_download_preserves_existing_photos() {
    let dir = std::env::temp_dir().join(format!(
        "rayugram-gallery-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let a = download(&dir, "photo", b"a").unwrap();
    let b = download(&dir, "photo", b"b").unwrap();
    assert_ne!(a, b);
    assert_eq!(std::fs::read(&a).unwrap(), b"a");
    assert_eq!(std::fs::read(&b).unwrap(), b"b");
    std::fs::remove_file(a).unwrap();
    std::fs::remove_file(b).unwrap();
    std::fs::remove_dir(&dir).unwrap();
}
