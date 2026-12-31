//! Local crash review. There is no compatible minidump service for this fork.
//! Never record panic text, paths, usernames, arguments, or request data.
use eframe::egui;
use std::sync::{
    OnceLock,
    atomic::{AtomicBool, Ordering},
};
static ENABLED: AtomicBool = AtomicBool::new(false);
static INSTALLED: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();

fn report(line: u32, col: u32) -> String {
    format!(
        "RAyugram {}\n{} {}\nRust panic ({line},{col})\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}
pub(crate) fn update(root: &egui::Ui, enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
    let key = egui::Id::unique("previous-crash");
    INSTALLED.get_or_init(|| {
        let path = crate::config::AppPaths::discover()
            .ok()?
            .settings
            .with_file_name("last-panic.txt");
        if let Ok(bytes) = std::fs::read(&path) {
            if enabled
                && bytes.len() < 1024
                && let Ok(data) = String::from_utf8(bytes)
            {
                root.data_mut(|d| d.insert_temp(key, data));
            }
            let _ = std::fs::remove_file(&path);
        }
        let target = path.clone();
        let old = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if ENABLED.load(Ordering::Relaxed) {
                let (line, col) = info
                    .location()
                    .map(|l| (l.line(), l.column()))
                    .unwrap_or_default();
                let _ = std::fs::write(&target, report(line, col));
            }
            old(info);
        }));
        Some(path)
    });
    if let Some(data) = root.data(|d| d.get_temp::<String>(key)) {
        let modal = egui::Modal::new(key).show(root.ctx(), |ui| {
            ui.heading("RAyugram завершил работу с ошибкой");
            ui.monospace(&data);
            ui.horizontal(|ui| {
                if ui.button("Сохранить отчёт").clicked() {
                    let Some(path) = rfd::FileDialog::new()
                        .set_file_name("RAyugram.txt")
                        .save_file()
                    else {
                        return false;
                    };
                    if std::fs::write(path, &data).is_ok() {
                        return true;
                    }
                }
                ui.button("Закрыть").clicked()
            })
            .inner
        });
        if modal.should_close() || modal.inner {
            root.data_mut(|d| d.remove::<String>(key));
        }
    }
}
#[test]
fn report_only_contains_diagnostics() {
    let text = report(34, 15);
    assert!(text.ends_with("Rust panic (34,15)\n"));
    assert_eq!(text.lines().count(), 3);
    assert!(!text.contains(['@', '/', '\\']));
}
