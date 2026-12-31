//! Advanced / Connection type. Like ProxiesBoxController the list includes
//! temporarily deleted entries until the box closes, while the transport
//! receives only committed, non-deleted entries.
use super::{
    appearance,
    calls::join,
    channel_settings::modal_footer_button as button,
    theme::{color, semibold},
};
use crate::{
    app::{
        RAyugramApp as App,
        connection::{Checks, Status},
    },
    telegram::settings_security::labels::tr,
};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2, vec2};
use rayugram_connection::{Field, Kind, Mode, Preferences, Proxy};
use std::time::{Duration, Instant};

macro_rules! icon {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/.upstream/AyuGramDesktop/Telegram/Resources/icons/",
            $name,
            ".png"
        ))
        .as_slice()
    };
}

mod edit;
mod offer;
pub(crate) use offer::offer;
pub(super) mod view;

pub(crate) struct Panel {
    offer:Option<offer::Offer>,
    list: List,
    checks: Option<Checks>,
    edit: Option<edit::Edit>,
    notice: Option<(String, Instant)>,
    error: Option<String>,
}

#[derive(Clone, Default)]
struct List {
    rows: Vec<Proxy>,
    removed_selection: Option<(Proxy, bool)>,
}

#[derive(PartialEq, Debug)]
enum Action {
    Nothing,
    Close,
    Edit(Option<usize>),
    Delete(Option<usize>),
    Restore(usize),
    Select(usize),
    Share(Option<usize>),
    Qr(usize),
    Import,
    Mode(Mode),
    Ipv6,
    Rotate,
    Timeout(u32),
}

fn candidates(text: &str) -> impl Iterator<Item = &str> {
    static URL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)(?:^|[\s(<\x22])((?:https?://|tg://|(?:www\.)?(?:t\.me|telegram\.me|telegram\.dog)/)[^\s]+)").unwrap()
    });
    URL.captures_iter(text)
        .filter_map(|c| c.get(1).map(|v| v.as_str()))
        .take(256)
}
fn one_proxy(text: &str) -> Option<Proxy> {
    let mut all = candidates(text);
    let one = all.next()?;
    all.next()
        .is_none()
        .then(|| Proxy::from_link(one).ok())
        .flatten()
}

impl List {
    fn new(p: &Preferences) -> Self {
        Self {
            rows: p.list.clone(),
            removed_selection: None,
        }
    }
    fn index(&self, p: &Preferences, i: usize) -> Option<usize> {
        let row = self.rows.get(i)?;
        p.list.iter().position(|proxy| proxy == row)
    }
    fn remove(&mut self, p: &mut Preferences, i: usize) {
        let Some(index) = self.index(p, i) else {
            return;
        };
        if p.selected == Some(index) {
            self.removed_selection = Some((self.rows[i].clone(), p.mode == Mode::Custom));
        }
        p.remove(index);
    }
    fn restore(&mut self, p: &mut Preferences, i: usize) -> usize {
        if let Some(index) = self.index(p, i) {
            return index;
        }
        let position = (i + 1..self.rows.len())
            .find_map(|k| self.index(p, k))
            .unwrap_or(p.list.len());
        let row = self.rows[i].clone();
        p.insert(position, row.clone());
        if p.selected.is_none()
            && self
                .removed_selection
                .as_ref()
                .is_some_and(|(proxy, _)| proxy == &row)
        {
            p.selected = Some(position);
            if self.removed_selection.take().is_some_and(|(_, used)| used) {
                p.mode = Mode::Custom;
            }
        }
        position
    }
    fn save(&mut self, p: &mut Preferences, i: Option<usize>, proxy: Proxy) {
        if let Some(existing) = self.rows.iter().position(|other| other == &proxy) {
            if let Some(old) = i.filter(|&id| id != existing) {
                self.remove(p, old);
                self.rows.remove(old);
            }
            let index = self.rows.iter().position(|other| other == &proxy).unwrap();
            let pos = self.restore(p, index);
            p.select(pos);
        } else if let Some(index) = i {
            let pos = self.restore(p, index);
            self.rows[index] = proxy.clone();
            p.list[pos] = proxy;
            p.select(pos);
        } else {
            self.rows.push(proxy.clone());
            let pos = p.add(proxy);
            p.select(pos);
        }
    }

    fn paste(&mut self, p: &mut Preferences, text: &str) -> Result<Option<bool>, Field> {
        let mut status = Err(Field::Host);
        let mut links = candidates(text).peekable();
        let mut count = 0;
        while let Some(line) = links.next() {
            let proxy = match Proxy::from_link(line) {
                Ok(proxy) => proxy,
                Err(error) => {
                    if status.is_err() {
                        status = Err(error)
                    }
                    continue;
                }
            };
            count += 1;
            let known = self.rows.contains(&proxy);
            if !known {
                self.save(p, None, proxy);
            }
            status = Ok((count == 1 && links.peek().is_none()).then_some(known));
        }
        status
    }

    fn change(&mut self, p: &mut Preferences, action: Action) -> bool {
        match action {
            Action::Mode(mode) => return p.change_mode(mode),
            Action::Ipv6 => p.ipv6 = !p.ipv6,
            Action::Rotate => p.rotate = !p.rotate,
            Action::Timeout(value) => p.rotate_after = value,
            Action::Select(i) => {
                if let Some(pos) = self.index(p, i) {
                    p.select(pos);
                }
            }
            Action::Delete(Some(i)) => self.remove(p, i),
            Action::Delete(None) => {
                for i in 0..self.rows.len() {
                    self.remove(p, i)
                }
            }
            Action::Restore(i) => {
                self.restore(p, i);
            }
            _ => (),
        }
        true
    }
}

pub(crate) fn open(app: &mut App) {
    let settings = app.settings.connection.preferences();
    app.connection_ui = Some(Panel {
        offer:None,
        list: settings.map(List::new).unwrap_or_default(),
        checks: None,
        edit: None,
        notice: None,
        error: app
            .settings
            .connection
            .preferences()
            .err()
            .map(|e| e.to_string()),
    });
}

pub(crate) fn row(ui: &mut egui::Ui, app: &mut App) {
    let active = app
        .settings
        .connection
        .preferences()
        .ok()
        .and_then(Preferences::active);
    let transport = match active.map(|p| p.kind) {
        Some(Kind::Http) => "HTTP",
        _ => "TCP",
    };
    let label = match (active.is_some(), app.network.monitor.connected()) {
        (true, true) => tr("lng_connection_proxy", "через прокси ({transport})"),
        (true, false) => tr(
            "lng_connection_proxy_connecting",
            "через прокси (подключение…)",
        ),
        (false, true) => tr("lng_connection_auto", "по умолчанию ({transport})"),
        (false, false) => tr(
            "lng_connection_auto_connecting",
            "по умолчанию (подключение…)",
        ),
    }
    .replace("{transport}", transport);
    if appearance::source_settings_row(
        ui,
        icon!("menu/network"),
        "Тип соединения",
        Some(&label),
        true,
    )
    .clicked()
    {
        open(app);
    }
}

fn clipboard() -> zeroize::Zeroizing<String> {
    let text = arboard::Clipboard::new()
        .and_then(|mut clipboard| clipboard.get_text())
        .unwrap_or_default();
    zeroize::Zeroizing::new(text)
}

fn share(ui: &egui::Ui, proxy: &Proxy) -> Option<String> {
    let internal = ui.input(|i| i.modifiers.ctrl || i.modifiers.alt || i.modifiers.shift);
    if let Some(link) = proxy.link(internal) {
        ui.ctx().copy_text(link);
        return Some("Ссылка скопирована в буфер обмена.".to_owned());
    }
    None
}

pub(crate) fn overlay(root: &egui::Ui, app: &mut App) {
    let Some(mut panel) = app.connection_ui.take() else {
        return;
    };
    if app.peer_qr.is_some() {
        app.connection_ui=Some(panel);
        return;
    }
    if let Some(mut incoming)=panel.offer.take(){
        if !incoming.show(root,app){
            panel.offer=Some(incoming);
            app.connection_ui=Some(panel);
        }
        return;
    }
    let stored = &app.settings.connection;
    let mut p = stored.preferences().cloned().unwrap_or_default();
    if panel
        .checks
        .as_ref()
        .is_none_or(|c| !c.snapshot.same_snapshot(stored))
    {
        if p.list.iter().any(|proxy| !panel.list.rows.contains(proxy)) {
            panel.list = List::new(&p);
        }
        panel.checks = Some(Checks::start(
            root.ctx(),
            stored,
            app.network.monitor.endpoint,
            false,
        ));
    }
    let checks = panel.checks.as_mut().unwrap();
    checks.poll();
    let mut action = view::list(
        root,
        &panel.list,
        &p,
        &checks.results,
        app.network.monitor.connected(),
        app.connection_failed,
    );
    let mut pasted = None;
    if action == Action::Nothing
        && panel.edit.is_none()
        && panel.error.is_none()
        && !egui::Popup::is_any_open(root.ctx())
    {
        root.input_mut(|input| {
            input.events.retain(|event| match event {
                egui::Event::Copy => {
                    action = Action::Share(None);
                    false
                }
                egui::Event::Paste(text) => {
                    action = Action::Import;
                    pasted = Some(zeroize::Zeroizing::new(text.clone()));
                    false
                }
                _ => true,
            })
        });
    }
    let mut new = None;
    let mut message = None;
    if let Some(form) = panel.edit.as_mut() {
        action = Action::Nothing;
        match form.show(root) {
            edit::Decision::Wait => (),
            edit::Decision::Dismiss => panel.edit = None,
            edit::Decision::Share(proxy) => message = share(root, &proxy),
            edit::Decision::Commit(proxy) => new = Some((form.index, proxy)),
        }
    }
    if let Some(error) = panel.error.as_ref() {
        action = Action::Nothing;
        if view::inform(root, error) {
            panel.error = None;
        }
    }
    let mut list = None;
    if let Some((index, proxy)) = new {
        let mut rows = panel.list.clone();
        rows.save(&mut p, index, proxy);
        list = Some(rows);
    } else {
        match action {
            Action::Nothing => (),
            Action::Close => return,
            Action::Edit(i) => panel.edit = Some(edit::Edit::new(i, &panel.list)),
            Action::Import => {
                let mut rows = panel.list.clone();
                match rows.paste(&mut p, &pasted.unwrap_or_else(clipboard)) {
                    Ok(existing) => {
                        list = Some(rows);
                        message = existing.map(|known| {
                            if known {
                                tr(
                                    "lng_proxy_add_from_clipboard_existing_toast",
                                    "Этот прокси уже есть в списке.",
                                )
                            } else {
                                tr(
                                    "lng_proxy_add_from_clipboard_good_toast",
                                    "Прокси добавлен из буфера обмена.",
                                )
                            }
                            .to_owned()
                        });
                    }
                    Err(Field::Unsupported) => {
                        panel.error = Some(
                            tr(
                                "lng_proxy_unsupported",
                                "Неподдерживаемый тип прокси или неверная ссылка.",
                            )
                            .replace("**", ""),
                        )
                    }
                    Err(Field::Secret) => {
                        panel.error = Some(
                            tr(
                                "lng_proxy_incorrect_secret",
                                "В ссылке указан неправильный ключ.",
                            )
                            .replace("**", ""),
                        )
                    }
                    Err(_) => {
                        message = Some(
                            tr(
                                "lng_proxy_add_from_clipboard_failed_toast",
                                "Это не ссылка на прокси.",
                            )
                            .to_owned(),
                        )
                    }
                }
            }
            Action::Share(Some(i)) => message = share(root, &panel.list.rows[i]),
            Action::Share(None) => {
                let links = p
                    .list
                    .iter()
                    .filter_map(|proxy| proxy.link(false))
                    .collect::<Vec<_>>()
                    .join("\n\n");
                if !links.is_empty() {
                    root.ctx().copy_text(links);
                    message = Some(
                        tr(
                            "lng_proxy_edit_share_list_toast",
                            "Список прокси скопирован в буфер обмена.",
                        )
                        .into(),
                    );
                }
            }
            Action::Qr(i) => {
                if let Some(link) = panel.list.rows[i].link(true) {
                    if !super::peer_qr::proxy(app, &link) {
                        panel.error = Some("Не удалось создать QR-код.".into());
                    }
                }
            }
            change => {
                let mut rows = panel.list.clone();
                if rows.change(&mut p, change) {
                    list = Some(rows);
                } else {
                    panel.edit = Some(edit::Edit::new(None, &panel.list));
                }
            }
        }
    }
    if let Some(rows) = list {
        let save = if app
            .settings
            .connection
            .preferences()
            .is_ok_and(|old| *old == p)
        {
            Ok(())
        } else {
            app.store_connection(p)
        };
        match save {
            Ok(()) => {
                panel.list = rows;
                panel.edit = None;
            }
            Err(error) => {
                message = None;
                panel.error = Some(error.to_string());
            }
        }
    }
    if let Some(text) = message {
        panel.notice = Some((text, Instant::now()));
    }
    if let Some((text, since)) = &panel.notice {
        let elapsed = since.elapsed();
        if elapsed < Duration::from_millis(1800) {
            view::notice(root, text);
            root.ctx()
                .request_repaint_after(Duration::from_millis(1800) - elapsed);
        } else {
            panel.notice = None;
        }
    }
    app.connection_ui = Some(panel);
}

#[cfg(test)]
mod tests {
    use super::*;
    const ONE: &str = "tg://socks?server=192.0.2.1&port=1080";
    const TWO: &str = "https://t.me/socks?server=192.0.2.2&port=1080";
    fn row(id: u8) -> Proxy {
        Proxy::new(Kind::Socks5, &format!("192.0.2.{id}"), 1080, "", "").unwrap()
    }
    #[test]
    fn remove_and_restore_keeps_order_rotation_and_selected_proxy() {
        let mut p = Preferences::default();
        let mut ui = List::new(&p);
        assert!(!ui.change(&mut p, Action::Mode(Mode::Custom)));
        for i in 1..=4 {
            ui.save(&mut p, None, row(i));
        }
        ui.change(&mut p, Action::Select(1));
        ui.change(&mut p, Action::Rotate);
        assert!(p.can_rotate());
        ui.change(&mut p, Action::Delete(Some(0)));
        assert_eq!(p.active(), Some(&row(2)));
        ui.change(&mut p, Action::Delete(None));
        assert_eq!(p.mode, Mode::System);
        assert!(p.list.is_empty() && !p.can_rotate() && p.valid());
        assert_eq!(ui.rows.len(), 4);
        for i in [3, 0, 2, 1] {
            ui.change(&mut p, Action::Restore(i));
            assert!(p.valid());
        }
        assert_eq!(p.active(), Some(&row(2)));
        assert_eq!(p.list, ui.rows);
        assert!(p.can_rotate() && p.rotate);
    }
    #[test]
    fn clipboard_links_are_detected_once_and_deduplicated_on_merge() {
        let mut p = Preferences::default();
        let mut ui = List::new(&p);
        assert_eq!(one_proxy(&format!("Socks {ONE}")), Some(row(1)));
        assert_eq!(one_proxy(&format!("{ONE} {TWO}")), None);
        assert!(one_proxy("evil.t.me/socks?server=192.0.2.1&port=1080").is_none());
        assert_eq!(ui.paste(&mut p, &format!("{ONE}\r\n\r\n{TWO}")), Ok(None));
        assert_eq!(ui.paste(&mut p, ONE), Ok(Some(true)));
        assert_eq!(p.list, vec![row(1), row(2)]);
        assert_eq!(p.active(), Some(&row(2)));
        ui.save(&mut p, Some(0), row(2));
        assert_eq!(p.list, vec![row(2)]);
        assert_eq!(p.list, ui.rows);
        ui.save(&mut p, Some(0), row(3));
        assert_eq!(p.list, vec![row(3)]);
        assert_eq!(p.active(), Some(&row(3)));
        assert!(ui.paste(&mut p, "this isn't a proxy").is_err());
        assert!(p.valid());
    }
    #[test]
    fn undo_removing_inactive_does_not_route_traffic_or_change_other_selection() {
        let mut p = Preferences::default();
        let mut ui = List::new(&p);
        ui.paste(&mut p, ONE).unwrap();
        ui.change(&mut p, Action::Mode(Mode::Direct));
        ui.remove(&mut p, 0);
        ui.restore(&mut p, 0);
        assert_eq!(p.selected(), Some(&row(1)));
        assert!(p.active().is_none());
        ui.remove(&mut p, 0);
        ui.save(&mut p, None, row(2));
        ui.restore(&mut p, 0);
        assert_eq!(p.active(), Some(&row(2)));
        assert!(p.valid());
    }
}
