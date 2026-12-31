use crate::app::RAyugramApp as App;
use crate::telegram::name_color::gifts;
use crate::ui::{
    SettingsPage, appearance, assets, calls::join, channel_tools::resource, paint_icon,
    theme::semibold,
};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};
pub(super) mod gallery;
mod picker;
mod sample;
#[cfg(test)]
mod tests;
mod view;
pub(in crate::ui) use sample::{name_palette, palette as swatch_colors};
pub(in crate::ui) use view::{color_grid, heading as color_heading, primary as apply_style};

use crate::{
    model::PeerNameColor,
    telegram::name_color::{Catalog, Change, Current, Tab},
};

use super::theme::{Embedded, color};

// Telegram supplies only the index for the original seven name colors.
pub(super) const BASIC: [&str; 7] = [
    "historyPeer1NameFg",
    "historyPeer8NameFg",
    "historyPeer5NameFg",
    "historyPeer2NameFg",
    "historyPeer7NameFg",
    "historyPeer4NameFg",
    "historyPeer6NameFg",
];

// ChatStyle::computeColorIndexValues uses themed selection roles only
// for the original seven indices. Server-defined colors keep their hue.
const BASIC_SELECTED: [&str; 7] = [
    "historyPeer1NameFgSelected",
    "historyPeer8NameFgSelected",
    "historyPeer5NameFgSelected",
    "historyPeer2NameFgSelected",
    "historyPeer7NameFgSelected",
    "historyPeer4NameFgSelected",
    "historyPeer6NameFgSelected",
];

#[derive(Default)]
pub struct Selector {
    catalog: Option<Catalog>,
    visible: bool,
    loading: bool,
    pending: bool,
    error: Option<String>,
    editor: Option<Editor>,
}

struct Editor {
    tab: Tab,
    name: Draft,
    profile: Draft,
    gifts: gallery::Gallery,
    picker: Option<Pos2>,
}

#[derive(Default)]
struct Draft {
    value: Current,
    selected: Option<gifts::Gift>,
    series: Option<i64>,
    reset: bool,
}

impl Editor {
    fn new(c: &Catalog) -> Self {
        let mut name = c.current_name.clone();
        name.color = initial(c, &name, Tab::Name);
        let mut profile = c.current_profile.clone();
        if profile.gift.is_some() {
            profile.color = None;
        }
        Self {
            tab: Tab::Profile,
            name: Draft {
                value: name,
                ..Default::default()
            },
            profile: Draft {
                reset: profile.color.is_some(),
                value: profile,
                ..Default::default()
            },
            gifts: Default::default(),
            picker: None,
        }
    }
    fn active(&mut self) -> &mut Draft {
        if self.tab == Tab::Name {
            &mut self.name
        } else {
            &mut self.profile
        }
    }
    fn change(&mut self, c: &Catalog) -> Option<Change> {
        let tab = self.tab;
        let previous = match tab {
            Tab::Name => &c.current_name,
            Tab::Profile => &c.current_profile,
        };
        let value = &self.active().value;
        if initial(c, previous, tab) == value.color
            && previous.background_emoji == value.background_emoji
            && previous.gift_id() == value.gift_id()
            || (tab == Tab::Profile
                && previous.gift.is_some()
                && value.gift_id() == previous.gift_id())
        {
            return None;
        }
        Some(Change {
            tab,
            previous: previous.clone(),
            next: value.clone(),
        })
    }
}

impl Draft {
    fn choose_color(&mut self, tab: Tab, color: Option<i32>) {
        let clear_emoji = color.is_none() || self.value.collectible.is_some();
        self.value = Current {
            color,
            background_emoji: if clear_emoji {
                None
            } else {
                self.value.background_emoji
            },
            ..Default::default()
        };
        self.selected = None;
        self.reset = tab == Tab::Profile && color.is_some();
    }
    fn choose_gift(&mut self, tab: Tab, gift: &gifts::Gift) {
        self.value = match tab {
            Tab::Profile => Current {
                gift: Some(gift.cover.clone()),
                ..Default::default()
            },
            Tab::Name => match &gift.name {
                Some(value) => value.clone(),
                None => return,
            },
        };
        self.selected = Some(gift.clone());
        self.reset = tab == Tab::Profile;
    }
    fn choose_emoji(&mut self, c: &Catalog, tab: Tab, emoji: Option<i64>) {
        if self.value.gift.is_some() || self.value.color.is_none() {
            let first = match tab {
                Tab::Name => Some(c.default_name),
                Tab::Profile => c.profile.iter().find(|o| !o.hidden).map(|o| o.id),
            };
            if emoji.is_some() {
                self.choose_color(tab, first);
            }
        }
        self.value.background_emoji = emoji;
    }
}

impl Selector {
    pub fn open(&mut self) -> bool {
        self.visible = true;
        self.editor = None;
        self.error = None;
        if self.loading || self.pending {
            return false;
        }
        self.loading = true;
        true
    }

    pub(super) fn close(&mut self) {
        self.visible = false;
        self.editor = None;
        self.error = None;
    }

    pub fn loaded(&mut self, result: Result<Catalog, String>) {
        self.loading = false;
        match result {
            Ok(catalog) => {
                if self.visible {
                    self.editor = Some(Editor::new(&catalog));
                }
                self.catalog = Some(catalog);
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub fn updated(&mut self, result: Result<Change, String>) {
        self.pending = false;
        match result {
            Ok(change) => {
                if let Some(catalog) = &mut self.catalog {
                    let current = match change.tab {
                        Tab::Name => &mut catalog.current_name,
                        Tab::Profile => &mut catalog.current_profile,
                    };
                    *current = change.next;
                }
                self.close();
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub(super) fn visible_documents(&self, ids: &mut Vec<i64>) {
        if let Some(c) = &self.catalog
            && let Some(g) = &c.current_profile.gift
        {
            ids.push(g.model);
        }
        if self.visible
            && let Some(e) = &self.editor
        {
            let v = if e.tab == Tab::Name {
                &e.name.value
            } else {
                &e.profile.value
            };
            ids.extend(v.background_emoji);
            if let Some(g) = &v.gift {
                ids.extend([g.pattern, g.model]);
            }
        }
    }

    pub fn peer_color(&self, value: &PeerNameColor, dark: bool) -> Option<Color32> {
        match *value {
            PeerNameColor::Palette(id) => self.color(id, dark),
            PeerNameColor::Collectible {
                light,
                dark: shaded,
            } => Some(rgb(if dark { shaded.unwrap_or(light) } else { light })),
        }
    }

    pub fn color(&self, id: i32, dark: bool) -> Option<Color32> {
        self.palette_color(id, dark, false)
    }

    pub(super) fn history_color(
        &self,
        value: Option<&PeerNameColor>,
        peer: i64,
        selected: bool,
    ) -> Color32 {
        let dark = is_dark();
        match value {
            Some(PeerNameColor::Palette(id)) => self.palette_color(*id, dark, selected),
            Some(collectible) => self.peer_color(collectible, dark),
            None => None,
        }
        .unwrap_or_else(|| {
            let index = super::theme::avatar_color_index(peer);
            color(if selected { BASIC_SELECTED[index] } else { BASIC[index] })
        })
    }

    fn palette_color(&self, id: i32, dark: bool, selected: bool) -> Option<Color32> {
        let keys = if selected { &BASIC_SELECTED } else { &BASIC };
        if let Some(key) = keys.get(id as usize) {
            return Some(color(key));
        }
        self.catalog
            .as_ref()
            .and_then(|catalog| catalog.name.iter().find(|option| option.id == id))
            .and_then(|option| option.colors(dark).first().copied())
            .map(rgb)
            .or_else(|| {
                (0..64)
                    .contains(&id)
                    .then(|| color(keys[id as usize % keys.len()]))
            })
    }

    pub(super) fn account_background_emoji(&self) -> Option<i64> {
        self.catalog.as_ref()?.current_name.background_emoji
    }

    pub(super) fn reply_colors(&self, value: Option<&PeerNameColor>, own: bool) -> Vec<Color32> {
        let Some(catalog) = &self.catalog else {
            return Vec::new();
        };
        let id = if let Some(PeerNameColor::Palette(id)) = value {
            *id
        } else if own {
            let Some(id) = catalog.current_name.color else {
                return Vec::new();
            };
            id
        } else {
            return Vec::new();
        };
        let Some(palette) = catalog.name.iter().find(|option| option.id == id) else {
            return Vec::new();
        };
        palette
            .colors(is_dark())
            .iter()
            .copied()
            .take(3)
            .map(rgb)
            .collect()
    }

    pub fn account_name_color(&self, dark: bool) -> Option<Color32> {
        let current = &self.catalog.as_ref()?.current_name;
        current
            .collectible
            .as_ref()
            .and_then(|color| self.peer_color(color, dark))
            .or_else(|| current.color.and_then(|id| self.color(id, dark)))
    }

    pub fn account_color_sample(&self) -> Option<(Color32, bool)> {
        let catalog = self.catalog.as_ref()?;
        let dark = is_dark();
        let id = initial(catalog, &catalog.current_name, Tab::Name);
        let color = self
            .account_name_color(dark)
            .or_else(|| self.color(id?, dark))?;
        let circle = id.is_none_or(|id| id >= 7)
            || catalog.current_profile.color.is_some()
            || catalog.current_profile.gift.is_some();
        Some((color, circle))
    }
}

pub fn is_dark() -> bool {
    matches!(Embedded::current(), Embedded::Night | Embedded::NightGreen)
}

pub(super) fn rgb(value: i32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

pub(super) fn paint_swatch(painter: &egui::Painter, rect: egui::Rect, colors: &[Color32]) {
    let Some(&first) = colors.first() else { return };
    let center = rect.center();
    let size = rect.width();
    let radius = size / 2.0;
    painter.circle_filled(center, radius, first);
    if let Some(second) = colors.get(1) {
        let points = (0..=16)
            .map(|i| {
                let angle = (i as f32 / 16.0 - 0.25) * std::f32::consts::PI;
                center + Vec2::angled(angle) * radius
            })
            .collect();
        painter.add(egui::Shape::convex_polygon(
            points,
            *second,
            egui::Stroke::NONE,
        ));
    }
    if let Some(third) = colors.get(2) {
        painter.rect_filled(
            egui::Rect::from_center_size(center, Vec2::splat(size * 0.3)),
            size * 0.1,
            *third,
        );
    }
}

fn space(ui: &mut Ui, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover())
        .0
}

fn hit(ui: &Ui, r: Rect, id: impl std::hash::Hash + std::fmt::Debug) -> egui::Response {
    ui.interact(r, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn show(root: &Ui, app: &mut App) {
    if !app.name_color.visible {
        return;
    }
    app.emoji_panel.media.mark_inline_grid_visible();
    let queued = app.emoji_panel.media.commands.len();
    let mut state = std::mem::take(&mut app.name_color);
    let action = view::show(root, app, &mut state);
    let commands = &mut app.emoji_panel.media.commands;
    for cmd in commands.split_off(queued.min(commands.len())) {
        app.send(cmd);
    }
    match action {
        view::Action::Close | view::Action::Premium | view::Action::Topup(_) => state.close(),
        view::Action::Apply(_) => {
            state.pending = true;
            state.error = None;
        }
        _ => (),
    }
    app.name_color = state;
    match action {
        view::Action::Apply(change) => app.request_name_color(Some(change)),
        view::Action::Retry => {
            if app.name_color.open() {
                app.request_name_color(None)
            }
        }
        view::Action::Premium => app.open_settings(SettingsPage::Premium),
        view::Action::Topup(stars) => {
            app.store_settings.required_stars = Some(stars);
            app.open_settings(SettingsPage::Topup);
        }
        _ => (),
    }
}

pub(super) use sample::indicator;
fn initial(catalog: &Catalog, current: &Current, tab: Tab) -> Option<i32> {
    current.color.or_else(|| {
        (tab == Tab::Name && current.collectible.is_none()).then_some(catalog.default_name)
    })
}
