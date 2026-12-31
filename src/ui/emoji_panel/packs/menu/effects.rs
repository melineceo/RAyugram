//! Small effect strip attached to a sticker send menu. The catalogue belongs
//! to the signed-in account. Hover, filters and the animation belong to one menu.
use super::*;
use crate::{
    ayu::settings::ContextMenuVisibility,
    telegram::effects::{Effect, Request as Fetch},
    ui::{
        emoji_panel::{EmojiSearch, avatar},
        power,
    },
};
use std::sync::Arc;
use tokio::sync::oneshot;

mod grid;
mod preview;
#[cfg(test)]
mod tests;

type Receiver<T> = oneshot::Receiver<Result<T, String>>;

#[derive(Default)]
pub(in crate::ui::emoji_panel::packs) struct State {
    owner: Option<(i64, u64)>,
    rows: Vec<Arc<Effect>>,
    pending: Option<Receiver<Vec<Effect>>>,
    refresh: Option<Instant>,
    panel: Option<Panel>,
}

pub(super) fn visible(app: &App, keys: egui::Modifiers) -> bool {
    match app.ayu.show_reactions_panel_in_context_menu {
        ContextMenuVisibility::Hidden => false,
        ContextMenuVisibility::Visible => true,
        ContextMenuVisibility::VisibleWithModifier => keys.shift || keys.ctrl,
    }
}

fn request(app: &App, request: Fetch) {
    app.send(Command::StickerEffects {
        account: app.account.id,
        generation: app.auth_generation,
        request: Box::new(request),
    });
}

impl State {
    pub(in crate::ui::emoji_panel::packs) fn load(&mut self, app: &App) {
        let owner = (app.account.id, app.auth_generation);
        if self.owner != Some(owner) {
            *self = Self {
                owner: Some(owner),
                ..Self::default()
            };
        }
        if app.account.id <= 0
            || app.worker.is_none()
            || app.signing_out
            || app.connecting
            || app.connection_failed
            || self.pending.is_some()
            || self.refresh.is_some_and(|r| r > Instant::now())
            || app.ayu.show_reactions_panel_in_context_menu == ContextMenuVisibility::Hidden
        {
            return;
        }
        let (tx, rx) = oneshot::channel();
        self.pending = Some(rx);
        request(app, Fetch::List(tx));
    }

    pub(in crate::ui::emoji_panel::packs) fn close(&mut self) {
        self.panel = None;
    }

    pub(super) fn prepare(&mut self, app: &mut App, eligible: bool) -> Option<&mut Panel> {
        if !eligible || app.signing_out || app.ayu.streamer_mode {
            self.close();
            return None;
        }
        self.load(app);
        if let Some(pending) = &mut self.pending {
            match pending.try_recv() {
                Ok(Ok(rows)) => {
                    self.pending = None;
                    self.rows = rows
                        .into_iter()
                        .filter(|row| emoji::find(&row.emoji).is_some())
                        .map(Arc::new)
                        .collect();
                    self.refresh = Some(Instant::now() + Duration::from_secs(3600));
                }
                Ok(Err(_)) | Err(oneshot::error::TryRecvError::Closed) => {
                    self.pending = None;
                    self.refresh = Some(Instant::now() + Duration::from_secs(30));
                }
                Err(oneshot::error::TryRecvError::Empty) => {}
            }
        }
        if self.rows.is_empty() {
            return None;
        }
        if self.panel.is_none() {
            let premium = app.account.premium
                || app.ayu.local_premium
                || app
                    .store_settings
                    .premium
                    .as_ref()
                    .is_none_or(|p| !p.purchase_blocked);
            let panel = Panel::from_rows(&self.rows, premium);
            if panel.regular.is_empty() {
                return None;
            }
            // Use the same local keywords and real category icons as emoji search.
            app.emoji_panel.request_catalog(app.worker.is_some());
            self.panel = Some(panel);
        }
        self.panel.as_mut()
    }
}

const CELL: f32 = 32.;
const SKIP: f32 = 7.;
const MIN_MENU_COLUMNS: usize = 7;
const EXTRA: f32 = 21. + 39.;
const TOP: f32 = 49. + 20.;
const GRID_HEIGHT: f32 = 278. + 4. + 8. + 1.;

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub menu: Rect,
    selector: Rect,
    columns: usize,
    above: bool,
}

pub(super) struct Panel {
    regular: Vec<Arc<Effect>>,
    stickers: Vec<Arc<Effect>>,
    opened: Option<Instant>,
    search: EmojiSearch,
    revision: u64,
    preview: Option<preview::Preview>,
}

pub(super) enum Action {
    Premium,
    Send(Arc<Effect>, Option<schedule::Choice>),
}
#[derive(Default)]
pub(super) struct ResultFrame {
    pub action: Option<Action>,
    pub outside: bool,
}

impl Panel {
    fn from_rows(rows: &[Arc<Effect>], premium_possible: bool) -> Self {
        let (regular, stickers) = rows
            .iter()
            .filter(|e| !e.premium || premium_possible)
            .cloned()
            .partition(|e| e.around.is_some());
        Self {
            regular,
            stickers,
            search: EmojiSearch::default(),
            revision: 0,
            opened: None,
            preview: None,
        }
    }

    pub(super) fn base_menu(&self) -> bool {
        !self.expanded() && self.preview.is_none()
    }
    pub(super) fn expanded(&self) -> bool {
        self.opened.is_some()
    }
    pub(super) fn dismiss_submenu(&mut self) -> bool {
        self.preview
            .as_mut()
            .is_some_and(|p| p.sub.take().is_some())
    }

    // Selector::countWidth / AdjustMenuGeometryForSelector: the two margins
    // are asymmetric. Force the menu to align to the selector's cell grid.
    pub(super) fn layout(&self, r: Rect, anchor: Pos2, screen: Rect) -> Layout {
        let screen = screen.shrink(5.);
        let desired =
            (((r.width() + EXTRA - 2. * SKIP) / CELL).ceil() as usize).max(MIN_MENU_COLUMNS);
        let possible =
            (((screen.width().min(300. + EXTRA) - 2. * SKIP) / CELL).floor() as usize).max(1);
        let columns = desired.min(possible).min(self.regular.len());
        let width = (2. * SKIP + columns as f32 * CELL)
            .max(r.width() + EXTRA)
            .min(screen.width());
        let w = (width - EXTRA).max(r.width().min(screen.width()));
        let x = if anchor.x + w + 5. > screen.right() {
            anchor.x - w - 5.
        } else {
            anchor.x + 5.
        };
        let x = x
            .max(screen.left())
            .min((screen.right() - w).max(screen.left()));
        let expanded_height = GRID_HEIGHT.min(screen.height());
        let above = anchor.y + r.height().max(expanded_height - TOP) > screen.bottom()
            && anchor.y > screen.center().y;
        let min_y = screen.top() + TOP;
        let max_y = screen.bottom() - r.height();
        let y = (if above {
            anchor.y - r.height()
        } else {
            anchor.y
        })
        .min(max_y)
        .max(min_y.min(max_y));
        let menu = Rect::from_min_size(pos2(x, y), vec2(w, r.height()));
        let left = (x - 20.).min(screen.right() - width).max(screen.left());
        let top = (y - TOP).max(screen.top());
        let top = if above {
            (menu.bottom() - expanded_height).min(top).max(screen.top())
        } else {
            top.min(screen.bottom() - expanded_height).max(screen.top())
        };
        let selector =
            Rect::from_min_size(pos2(left, top), vec2((width - 2.).max(1.), expanded_height));
        Layout {
            menu,
            selector,
            columns,
            above,
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        app: &mut App,
        layout: Layout,
        entries: &[Entry],
    ) -> ResultFrame {
        let mut frame = ResultFrame::default();
        let screen = ui.ctx().content_rect();
        let expanded = self.expanded();
        let base = if expanded {
            layout.selector
        } else {
            Rect::from_min_size(
                pos2(layout.selector.left(), layout.menu.top() - TOP),
                vec2(layout.selector.width(), 60.),
            )
        };
        let mut under = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("message-effects")
                .max_rect(screen),
        );
        if self.preview.is_some() {
            under.disable();
        }
        let pick = if expanded {
            self.grid(&mut under, app, base, layout)
        } else {
            self.strip(&mut under, app, base, layout.columns)
        };
        let outside = ui.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !base.contains(p) && (expanded || !layout.menu.contains(p)))
        });
        if let Some(preview) = &mut self.preview {
            let mut close = false;
            frame = preview.show(ui, app, layout.selector, entries, &mut close);
            if close {
                self.preview = None;
            }
        } else if let Some((row, point)) = pick {
            self.preview = Some(preview::Preview::new(app, row, point));
        } else {
            frame.outside = outside;
        }
        frame
    }
}

type Pick = Option<(Arc<Effect>, Pos2)>;
