//! Profile::UsernamesValue, public links and Fragment collectible usernames.
use super::*;
use crate::ui::{chats::ellipsize, theme::semibold};
use grammers_tl_types::types::fragment::CollectibleInfo;

pub(super) mod collectible;

#[derive(Default)]
pub(super) enum State {
    #[default]
    Idle,
    Loading {
        token: u64,
        name: String,
    },
    Missing(String),
    Card {
        name: String,
        data: Box<CollectibleInfo>,
        since: Instant,
    },
}

impl State {
    pub(super) fn loading(token: u64, name: String) -> Self {
        Self::Loading { token, name }
    }

    pub(super) fn pending(&self) -> Option<u64> {
        if let Self::Loading { token, .. } = self {
            Some(*token)
        } else {
            None
        }
    }

    pub(super) fn open(&self) -> bool {
        matches!(self, Self::Card { .. })
    }

    pub(super) fn receive(&mut self, token: u64, result: Result<Page, String>) {
        if self.pending() != Some(token) {
            return;
        }
        let Self::Loading { name, .. } = std::mem::take(self) else {
            return;
        };
        *self = match result {
            Ok(Page::CollectibleUsername(Some(data))) => Self::Card {
                name,
                data,
                since: Instant::now(),
            },
            Ok(Page::CollectibleUsername(None)) => Self::Missing(name),
            _ => Self::Idle,
        };
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice {
    Mention,
    Link,
    Share,
    Details,
}

fn primary_choice(private: bool, editable: bool) -> Choice {
    if !editable {
        Choice::Details
    } else if private {
        Choice::Mention
    } else {
        Choice::Link
    }
}

fn copy(app: &mut RAyugramApp, name: &str, link: bool) {
    let (value, notice) = if link {
        (format!("https://t.me/{name}"), "Ссылка скопирована")
    } else {
        (
            format!("@{name}"),
            "Имя пользователя скопировано в буфер обмена",
        )
    };
    app.context.copy_text(value);
    app.peer_info.contact_notice = Some((Instant::now(), notice.into()));
    app.context.request_repaint();
}

pub(super) fn apply(app: &mut RAyugramApp, chat: &Chat, name: String, choice: Choice) {
    if app.ayu.streamer_mode || chat.id != app.peer_info.chat.unwrap_or_default() {
        return;
    }
    let current = app.peer_info.result.as_ref().and_then(|r| r.as_ref().ok());
    let entry = current.and_then(|i| i.usernames.iter().find(|n| n.username == name));
    if entry.is_none() && primary_name(chat, current) != Some(name.as_str()) {
        return;
    }
    match choice {
        Choice::Details => {
            if entry.is_some_and(|n| !n.editable)
                && !matches!(&app.peer_info.public_name, State::Loading { name: previous, .. } if previous == &name)
            {
                request(app, chat.id, Request::CollectibleUsername(name));
            }
        }
        Choice::Share => {
            app.peer_info.public_name = State::Idle;
            crate::ui::forwarding::share_link(app, format!("https://t.me/{name}"));
        }
        Choice::Mention | Choice::Link => {
            app.peer_info.public_name = State::Idle;
            copy(app, &name, choice == Choice::Link);
        }
    }
}

pub(super) fn overlay(root: &egui::Ui, app: &mut RAyugramApp, chat: &Chat) -> bool {
    let state = &mut app.peer_info.public_name;
    if matches!(state, State::Idle) {
        return false;
    }
    if app.ayu.streamer_mode || app.peer_info.view != View::Details {
        *state = State::Idle;
        return false;
    }
    let name = match &*state {
        State::Missing(name) | State::Card { name, .. } | State::Loading { name, .. } => name,
        State::Idle => return false,
    };
    // A background refresh can revoke or transfer a name while the lookup is in flight.
    if !app
        .peer_info
        .result
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .is_some_and(|i| {
            i.usernames
                .iter()
                .any(|n| !n.editable && n.username == *name)
        })
    {
        *state = State::Idle;
        return false;
    }
    if matches!(state, State::Loading { .. }) {
        return false;
    }
    match std::mem::take(state) {
        State::Missing(name) => {
            copy(app, &name, true);
            false
        }
        State::Card { name, data, since } => {
            if !collectible::show(root, app, chat, &name, &data, since) {
                app.peer_info.public_name = State::Card { name, data, since };
            }
            true
        }
        _ => false,
    }
}

fn anchor(
    ui: &egui::Ui,
    chat: i64,
    at: Pos2,
    label: &str,
    name: &str,
    default: Choice,
    actions: &mut Vec<Action>,
) -> Rect {
    let ink = color("windowActiveTextFg");
    let rect = ui.painter().text(
        at,
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.),
        ink,
    );
    let hit = ui
        .interact(
            rect,
            ui.scope_id().with(("profile-public-name", chat, name)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.hovered() {
        ui.painter()
            .hline(rect.x_range(), rect.bottom() - 1., Stroke::new(1., ink));
    }
    if hit.clicked() {
        actions.push(Action::PublicName(name.to_owned(), default));
    }
    let options = [
        ("Копировать имя пользователя", Choice::Mention),
        ("Копировать ссылку", Choice::Link),
        ("Поделиться", Choice::Share),
    ];
    if let Some(choice) = fields::popup(&hit, &options) {
        actions.push(Action::PublicName(name.to_owned(), choice));
    }
    rect
}

fn measure(ui: &egui::Ui, text: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(text.into(), FontId::proportional(13.), color("windowFg"))
        .size()
        .x
}

pub(super) fn field(
    ui: &mut egui::Ui,
    chat: &Chat,
    info: Option<&Info>,
    actions: &mut Vec<Action>,
) {
    let Some(name) = primary_name(chat, info) else {
        return;
    };
    let names = info
        .map(|data| data.usernames.as_slice())
        .unwrap_or_default();
    let private = chat.kind == ChatKind::Private;
    let label = if private {
        format!("@{name}")
    } else {
        format!("t.me/{name}")
    };
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::hover());
    let left = row.left() + 23.;
    let right = (row.right() - 52.).max(left + 1.);
    let font = FontId::proportional(13.);
    let mut at = pos2(left, row.top() + 25.);
    let label = ellipsize(ui, &label, font.clone(), right - left);
    let choice = primary_choice(private, names.first().is_none_or(|n| n.editable));
    anchor(ui, chat.id, at, &label, name, choice, actions);
    if trailing(ui, row, "menu/qr_code", "QR-код", 0.).clicked() {
        actions.push(Action::ProfileQr);
    }
    at.y += 21.;
    let subtitle = if names.len() >= 2 {
        "а также "
    } else if private {
        "Имя пользователя"
    } else {
        "Ссылка"
    };
    let sub = color("windowSubTextFg");
    ui.painter()
        .text(at, Align2::LEFT_CENTER, subtitle, font.clone(), sub);
    at.x += measure(ui, subtitle);
    for (index, next) in names.iter().enumerate().skip(1) {
        let label = format!("@{}", next.username);
        if at.x + measure(ui, &label) > right {
            ui.add_space(18.);
            at = pos2(left, at.y + 18.);
        }
        let label = ellipsize(ui, &label, font.clone(), right - left);
        let choice = primary_choice(true, next.editable);
        at.x = anchor(ui, chat.id, at, &label, &next.username, choice, actions).right();
        if index + 1 < names.len() {
            ui.painter()
                .text(at, Align2::LEFT_CENTER, ", ", font.clone(), sub);
            at.x += measure(ui, ", ");
        }
    }
}

#[test]
fn noneditable_names_resolve_and_regular_names_copy_the_expected_form() {
    assert_eq!(primary_choice(false, false), Choice::Details);
    assert_eq!(primary_choice(true, false), Choice::Details);
    assert_eq!(primary_choice(false, true), Choice::Link);
    assert_eq!(primary_choice(true, true), Choice::Mention);
}
