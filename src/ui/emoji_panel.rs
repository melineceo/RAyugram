//! Emoji tab of the tabbed selector above the compose field.
//!
//! Ported from `SourceFiles/chat_helpers/`:
//! - panel size/rounding: `emojiPanWidth: 345px`, `emojiPanMinHeight: 278px`,
//!   `emojiPanMaxHeight: 640px`, `emojiPanHeightRatio: 0.75`,
//!   `emojiPanRadius: 8px` (`chat_helpers.style:510-519`);
//! - list margins/padding and cell size: `margin: margins(7px, 0px, 7px, 0px)`,
//!   `padding: margins(7px, 0px, 4px, 7px)`, `desiredSize: 37px`,
//!   `verticalSizeSub: 1px`, `footer: 36px`, `iconSkip: 3px`,
//!   `iconWidth: 30px`, `iconArea: 28px` (`chat_helpers.style:780-794`);
//! - grid cells and hover: `countDesiredHeight()`/`setSingleSize()` and the
//!   `34x32` hover pill with `emojiPanRadius` rounding
//!   (`emoji_list_widget.cpp:1854-1867`, `1814-1827`, `2548-2557`);
//! - category tabs: `StickersListFooter` selection pill
//!   (`stickers_list_footer.cpp:314`, `1145-1151`, `paintSelectionBg`),
//!   icons from `emoji_list_widget.style`-owned `defaultEmojiPan.icons`
//!   (`chat_helpers.style:715-730`), `emojiCategoryIconTop: 6px`;
//! - inserting: the selector emits the emoji text to the compose field
//!   (`tabbed_selector` -> `field->insertEmoji`), reproduced with
//!   `egui::Event::Text` on the compose field id.

use crate::ui::theme::color as palette_color;
#[path = "emoji/mod.rs"]
pub(crate) mod emoji;
mod avatar;
pub(crate) mod favorites;
pub(in crate::ui) mod reaction_preview;
pub(crate) mod recent;
pub(crate) mod input;
mod tones;
pub(crate) mod packs;
mod grid;
pub(crate) mod status;

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Vec2};

#[path = "gif_search.rs"]
mod gif_search;
#[path = "sticker_selector.rs"]
pub(super) mod sticker_selector;
use self::emoji::EMOJI_SIZE_LARGE;
use crate::telegram::emoji_keywords::Words;
use crate::telegram::{
    Command,
    forum::{IconGroup, IconPack, IconQuery, IconSearch},
    stickers::{Item, Shelf},
};
use sticker_selector::{Library, Tab};
use crate::reactions::model::ReactionId;

/// `st::emojiPanWidth` (`chat_helpers.style:510`).
const PANEL_WIDTH: f32 = 345.0;
/// `st::emojiPanMinHeight` / `st::emojiPanMaxHeight` (`:511-512`).
const PANEL_MIN_HEIGHT: f32 = 278.0;
const PANEL_MAX_HEIGHT: f32 = 640.0;
/// `st::emojiPanHeightRatio` (`:513`).
const PANEL_HEIGHT_RATIO: f32 = 0.75;
/// `st::emojiPanRadius` (`:519`).
const PANEL_RADIUS: f32 = 8.0;
/// `EmojiPan::margin` / `EmojiPan::padding` (`:781-782`).
const MARGIN_X: f32 = 7.0;
const PADDING_LEFT: f32 = 7.0;
const PADDING_RIGHT: f32 = 4.0;
const PADDING_BOTTOM: f32 = 7.0;
/// `EmojiPan::desiredSize`, `verticalSizeSub`, `header`, `footer` (`:784-791`).
const GRID_CELL: f32 = 37.0;
const VERTICAL_SIZE_SUB: f32 = 1.0;
const HEADER_HEIGHT: f32 = 33.0;
const FOOTER_HEIGHT: f32 = 36.0;
/// `st::emojiPanArea` (`:518`).
const AREA: Vec2 = Vec2::new(34.0, 32.0);
/// `EmojiPan::iconSkip`, `iconArea` and `emojiCategoryIconTop` (`:792-794`, `:506`).
const ICON_SKIP: f32 = 3.0;
const ICON_AREA: f32 = 28.0;
pub(super) const REACTION_CELL: f32 = 32.;
// FrameSizeFromTag(Large) = SafeRound(GetSizeLarge() * 1.12).
const REACTION_FRAME: f32 = (EMOJI_SIZE_LARGE * 1.12).round();
pub(super) const REACTION_PICKER_WIDTH: f32 = 334.;
const REACTION_PACK_BAR: f32 = 36.;

/// State of the selector. Lives in `RAyugramApp::emoji_panel`.
#[derive(Default)]
pub struct EmojiPanelState {
    /// Set by the composer when the smile button is clicked; consumed on the next frame.
    pub pending_toggle: bool,
    tab: Tab,
    pub media: Library,
    pub(crate) large:crate::ui::chats::custom_emoji::Cache,
    recent_scope: Option<(i64,u64)>,
    custom_requested: bool,
    premium: bool,
    /// Selector is expanded above the compose field.
    pub open: bool,
    pub docked: bool,
    added_width: f32,
    awaiting_resize: Option<(f32, std::time::Instant)>,
    hovering: bool,
    suppress_hover: bool,
    clicked_smile: Option<Rect>,
    hover_until: Option<std::time::Instant>,
    catalog_requested: bool,
    catalog_revision:u64,
    retry_catalog:Option<std::time::Instant>,
    input: input::State,
    words: Words,
    // Shared across viewports, unlike their cursors and open drop-downs.
    max_word: usize,
    dictionary_generation: u64,
    packs: Vec<IconPack>,
    groups: Vec<IconGroup>,
    search: EmojiSearch,
    reaction_picker: Option<ReactionPicker>,
    reaction_preview: Option<reaction_preview::Preview>,
    pub(crate) favorites: favorites::State,
    avatar_search: Option<EmojiSearch>,
    field_picker: FieldPicker,
    article_pickers: std::collections::HashMap<i64, FieldPicker>,
    status: status::State,
    custom_recents: Vec<Item>,
    custom_choice: Option<Item>,
    tones: tones::State,
    pub(crate) manager:packs::State,
    jump_to: Option<usize>,
    /// Active category (`Section::Recent` .. `Section::Symbols`).
    pub section: usize,
}

/// Per-viewport controls. Sticker files, the catalog and preview textures
/// remain shared by all chats of the same account.
#[derive(Default)]
pub(crate) struct WindowState {
    open: bool,
    docked: bool,
    pending_toggle: bool,
    added_width: f32,
    awaiting_resize: Option<(f32, std::time::Instant)>,
    hovering: bool,
    suppress_hover: bool,
    clicked_smile: Option<Rect>,
    hover_until: Option<std::time::Instant>,
    input: input::State,
    reaction_picker: Option<ReactionPicker>,
    reaction_preview: Option<reaction_preview::Preview>,
    jump_to: Option<usize>,
    tab: Tab,
    section: usize,
}

impl WindowState {
    pub(crate) fn exchange(&mut self, panel: &mut EmojiPanelState) {
        std::mem::swap(&mut self.open, &mut panel.open);
        std::mem::swap(&mut self.docked, &mut panel.docked);
        std::mem::swap(&mut self.pending_toggle, &mut panel.pending_toggle);
        std::mem::swap(&mut self.added_width, &mut panel.added_width);
        std::mem::swap(&mut self.awaiting_resize, &mut panel.awaiting_resize);
        std::mem::swap(&mut self.hovering, &mut panel.hovering);
        std::mem::swap(&mut self.suppress_hover, &mut panel.suppress_hover);
        std::mem::swap(&mut self.clicked_smile, &mut panel.clicked_smile);
        std::mem::swap(&mut self.hover_until, &mut panel.hover_until);
        std::mem::swap(&mut self.input, &mut panel.input);
        std::mem::swap(&mut self.reaction_picker, &mut panel.reaction_picker);
        std::mem::swap(&mut self.reaction_preview, &mut panel.reaction_preview);
        std::mem::swap(&mut self.jump_to, &mut panel.jump_to);
        std::mem::swap(&mut self.tab, &mut panel.tab);
        std::mem::swap(&mut self.section, &mut panel.section);
    }
}

#[derive(Default)]
struct EmojiSearch {
    stickers: bool,
    pack: Option<Shelf>,
    query: String,
    group: Option<usize>,
    requested: Option<IconQuery>,
    search: Vec<Item>,
    search_packs: Vec<IconPack>,
    search_next: Option<i32>,
    plain_results: Vec<u32>,
    sticker_keys: Vec<u32>,
    plain_matches:std::collections::HashSet<u32>,
    rank:Vec<u32>,
    search_error: Option<String>,
    search_after: Option<std::time::Instant>,
    loading: Option<std::time::Instant>,
    avatar: Option<avatar::Results>,
    ordered: Option<OrderedResults>,
}

struct OrderedResults {
    revision: (u64,usize,usize,bool,bool),
    recents: Vec<i64>,
    filtered_count: usize,
    items: Vec<Item>,
    shortcuts: Vec<IconPack>,
}

impl EmojiSearch {
    fn active(&self) -> bool {
        !self.query.is_empty() || self.group.is_some() || self.pack.is_some()
    }
}

pub(super) struct ReactionPicker {
    pub chat: i64,
    pub message: i32,
    pub anchor: Pos2,
    width:f32,
    pub choices: Vec<ReactionId>,
    pub selected: Vec<ReactionId>,
    pub custom: bool,
    search: EmojiSearch,
    focus_search: bool,
    settings: bool,
    search_generation: u64,
    section: Option<Shelf>,
}

impl ReactionPicker {
    pub(in crate::ui) fn admin(chat: i64, choices: Vec<ReactionId>, broadcast: bool) -> Self {
        let mut picker = Self::new(chat, 0, Pos2::ZERO, PANEL_WIDTH, choices, Vec::new(), broadcast);
        picker.focus_search = false;
        picker.settings = true;
        picker
    }

    pub(in crate::ui) fn search_response(&mut self, query: &IconQuery, result: &Result<IconSearch, String>) {
        if self.search.requested.as_ref() == Some(query) {
            self.search.receive(query, result.clone());
        }
    }

    /// Same FullReactions / RecentReactions grids as the message picker.
    /// Selecting here changes only the administrator's draft.
    pub(in crate::ui) fn admin_grid(&mut self, ui: &mut egui::Ui, app: &mut crate::app::RAyugramApp, rect: Rect, inline: &mut Vec<i64>) -> Option<ReactionId> {
        let connected = app.worker.is_some();
        let panel = &mut app.emoji_panel;
        if self.custom {
            panel.request_catalog(connected);
            if self.search_generation != panel.dictionary_generation {
                self.search_generation = panel.dictionary_generation;
                self.search.refresh_plain_results(&panel.words, &panel.groups);
            }
        }
        grid::reactions::show(ui, panel, self, rect, connected, inline)
    }

    pub(super) fn new(
        chat: i64,
        message: i32,
        anchor: Pos2,
        width:f32,
        choices: Vec<ReactionId>,
        selected: Vec<ReactionId>,
        custom: bool,
    ) -> Self {
        Self {
            chat,
            message,
            anchor,
            width,
            choices,
            selected,
            custom,
            search: EmojiSearch::default(),
            focus_search: custom,
            settings: false,
            search_generation: 0,
            section: None,
        }
    }
}

pub(super) fn open_reaction_picker(state: &mut EmojiPanelState, picker: ReactionPicker) {
    state.reaction_picker = Some(picker);
    state.media.reaction_picker_visible(true);
}

pub(super) fn close_reaction_picker_on_escape(ui: &egui::Ui, state: &mut EmojiPanelState) {
    if state.reaction_picker.is_some()
        && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        state.reaction_picker = None;
        state.media.reaction_picker_visible(false);
    }
}

pub(super) fn show_reaction_picker(
    ui: &mut egui::Ui,
    app: &mut crate::app::RAyugramApp,
    inline_emoji: &mut Vec<i64>,
) {
    let Some(mut picker) = app.emoji_panel.reaction_picker.take() else {
        return;
    };
    if app.selected_chat != Some(picker.chat)
        || !app.message(picker.chat,picker.message).is_some_and(|m|!m.local_deleted)
    {
        app.emoji_panel.media.reaction_picker_visible(false);
        return;
    }
    let state = &mut app.emoji_panel;
    let connected = app.worker.is_some();
    if picker.custom {
        state.request_catalog(connected);
    }
    let viewport = ui.ctx().content_rect().shrink(4.);
    let width = picker.width.min(REACTION_PICKER_WIDTH).min(viewport.width());
    let columns = ((width - 14.) / REACTION_CELL).floor().max(1.) as usize;
    let height = if picker.custom {
        332.
    } else {
        (picker.choices.len().div_ceil(columns) as f32 * REACTION_CELL + 14.).min(PANEL_MIN_HEIGHT)
    }.min(viewport.height());
    let pos = egui::pos2(
        picker.anchor.x.clamp(viewport.left(), viewport.right() - width),
        picker.anchor.y.clamp(viewport.top(), viewport.bottom() - height),
    );
    let rect = Rect::from_min_size(pos, egui::vec2(width, height));
    if ui.input(|input| input.pointer.any_pressed() && input.pointer.interact_pos().is_some_and(|point| !rect.contains(point)))
    {
        state.media.reaction_picker_visible(false);
        return;
    }
    let response = egui::Area::new(egui::Id::unique(("reaction-picker", picker.chat, picker.message)))
        .order(egui::Order::Foreground)
        .movable(false)
        .fixed_pos(pos)
        .default_size(rect.size())
        .show(ui.ctx(), |ui| {
            ui.set_min_size(rect.size());
            ui.shrink_clip_rect(rect);
            ui.painter().rect_filled(rect, PANEL_RADIUS, palette_color("emojiPanBg"));
            grid::reactions::show(ui, state, &mut picker, rect, connected, inline_emoji)
        });
    if let Some(reaction) = response.inner {
        state.media.reaction_picker_visible(false);
        if matches!(reaction, ReactionId::CustomEmoji(_)) && !app.account.premium
            && !picker.choices.contains(&reaction)
        {
            app.status_notice = Some(("Кастомные реакции доступны с Telegram Premium".into(), std::time::Instant::now()));
        } else {
            app.toggle_reaction(picker.chat, picker.message, reaction);
        }
    } else {
        app.emoji_panel.reaction_picker = Some(picker);
    }
}

pub(super) fn reaction_cell(
    ui: &egui::Ui,
    slot: Rect,
    reaction: &ReactionId,
    selected: bool,
    compact: bool,
    custom: impl FnOnce(i64, Rect),
) -> bool {
    let response = ui.interact(slot, ui.scope_id().with(("reaction", reaction)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() || selected {
        ui.painter().rect_filled(slot.shrink(1.), 8., palette_color("windowBgRipple"));
    }
    let icon = Rect::from_center_size(slot.center(), Vec2::splat(EMOJI_SIZE_LARGE));
    match reaction {
        ReactionId::Emoji(value) => {
            if let Some(entry) = emoji::find(value) {
                emoji::paint_emoji(ui.painter(), entry.index, icon, Color32::WHITE);
            }
        }
        ReactionId::CustomEmoji(id) => custom(*id, icon),
        ReactionId::Paid => crate::ui::settings_store::affiliate_star(ui,icon),
    }
    // In AyuGram the compact strip accepts a matching right release,
    // whereas EmojiListWidget (the expanded grid) selects only on left.
    response.clicked() || (compact && response.secondary_clicked())
}

impl EmojiPanelState {
    pub(super) fn reaction_picker_open(&self) -> bool {
        self.reaction_picker.is_some()
    }

    pub(crate) fn invalidate_shelf(&mut self,shelf:Shelf){
        self.media.invalidate(shelf);
        if shelf==Shelf::Installed{
            self.media.invalidate(Shelf::FeaturedEmoji);
            self.catalog_requested=false;
            self.retry_catalog=None;
            self.catalog_revision=self.catalog_revision.wrapping_add(1);
        }
    }
    pub(crate) fn catalog_response(&mut self,revision:u64,packs:Option<Vec<IconPack>>,dictionaries:Option<(Words,Vec<IconGroup>)>){
        if revision!=self.catalog_revision{return;}
        let packs=packs.unwrap_or_else(||{
            // A transient failure isn't an empty response. Keep the current
            // tabs usable until the next refresh.
            self.retry_catalog=Some(std::time::Instant::now()+std::time::Duration::from_secs(15));
            self.catalog_requested=false;
            std::mem::take(&mut self.packs)
        });
        let (words,groups)=dictionaries.unwrap_or_else(||(std::mem::take(&mut self.words),std::mem::take(&mut self.groups)));
        self.set_catalog(words,packs,groups);
    }
    pub(crate) fn set_catalog(
        &mut self,
        words: Words,
        packs: Vec<IconPack>,
        groups: Vec<IconGroup>,
    ) {
        for old in &self.packs{
            if packs.iter().any(|p|p.set.id==old.set.id && p.set.hash!=old.set.hash){
                self.media.invalidate(Shelf::Set(old.set.id,old.set.access_hash));
            }
        }
        self.max_word = words.0.values().flat_map(|p| p.keys())
            .map(|key| key.encode_utf16().count()).max().unwrap_or_default();
        self.dictionary_generation = self.dictionary_generation.wrapping_add(1);
        self.words = words;
        self.packs = packs;
        self.media.composer_group_ids = groups.iter().map(|group| group.id).collect();
        self.groups = groups;
        if self.max_word == 0 {
            self.catalog_requested = false;
            self.retry_catalog = Some(std::time::Instant::now() + std::time::Duration::from_secs(15));
        }
        self.status.catalog_changed();
        self.search.refresh_plain_results(&self.words, &self.groups);
        for picker in std::iter::once(&mut self.field_picker).chain(self.article_pickers.values_mut()) {
            picker.search.refresh_plain_results(&self.words, &self.groups);
        }
        self.media.refresh_sticker_matches(&self.words);
        if let Some(search) = &mut self.avatar_search {
            // The keyboard can already be in use while the catalog is loading.
            search.avatar = None;
        }
        if let Some(picker) = &mut self.favorites.picker {
            picker.search.refresh_plain_results(&self.words, &self.groups);
        }
        if let Some(picker) = &mut self.reaction_picker {
            picker.search.refresh_plain_results(&self.words, &self.groups);
        }
    }

    pub(crate) fn set_search(&mut self, query: IconQuery, result: Result<IconSearch, String>) {
        if let Some(picker) = &mut self.favorites.picker
            && picker.search.requested.as_ref() == Some(&query)
        {
            picker.search.receive(&query, result.clone());
        }
        if let Some(picker) = &mut self.reaction_picker
            && picker.search.requested.as_ref() == Some(&query)
        {
            picker.search.receive(&query, result.clone());
        }
        if let Some(search) = &mut self.avatar_search && search.requested.as_ref() == Some(&query) {
            search.receive(&query, result.clone());
        }
        for picker in std::iter::once(&mut self.field_picker).chain(self.article_pickers.values_mut()) {
            if picker.search.requested.as_ref() == Some(&query) {
                picker.search.receive(&query,result.clone());
            }
        }
        self.status.search_response(&query,&result);
        self.manager.search_response(&query,&result);
        if self.media.sticker_query.requested.as_ref()==Some(&query){
            self.media.sticker_query.receive(&query,result.clone());
        }
        self.search.receive(&query, result);
    }

    pub(super) fn background_packs(&mut self)->Vec<IconPack>{
        self.request_catalog(true);
        self.packs.iter().filter(|pack| pack.set.text_color && !pack.set.archived).cloned().collect()
    }

    fn request_catalog(&mut self, connected: bool) {
        if connected && !self.catalog_requested && self.retry_catalog.is_none_or(|t|std::time::Instant::now()>=t){
            self.retry_catalog=None;
            self.catalog_requested = true;
            let lang_codes=(self.max_word==0||self.groups.is_empty()).then(crate::telegram::emoji_keywords::languages);
            self.media.commands.push(Command::LoadComposerEmoji{revision:self.catalog_revision,lang_codes});
        }
    }
}

impl EmojiSearch {
    fn receive(&mut self, query: &IconQuery, result: Result<IconSearch, String>) {
        if self.requested.as_ref() == Some(query) {
            self.loading = None;
            if let Some(results) = &mut self.avatar {
                results.loading = None;
            }
            match result {
                Ok(page) => {
                    if query.offset == 0 {
                        self.ordered = None;
                        self.search.clear();
                        self.search_packs = page.packs;
                    }
                    self.search_next = page.next.filter(|next| *next > query.offset);
                    let mut known = self
                        .search
                        .iter()
                        .map(|item| item.doc.id())
                        .collect::<std::collections::HashSet<_>>();
                    self.search.extend(
                        page.items
                            .into_iter()
                            .map(|choice| choice.item)
                            .filter(|item| known.insert(item.doc.id())),
                    );
                }
                Err(error) => self.search_error = Some(error),
            }
        }
    }

    fn refresh_plain_results(&mut self, words:&Words,groups:&[IconGroup]){
        let query=[self.query.trim().to_owned()];
        let terms=self.group.and_then(|i|groups.get(i)).map_or(query.as_slice(),|g|&g.emoticons);
        let matches=emoji::keywords::search(terms,words,&self.rank,false);
        if self.stickers{
            self.sticker_keys=matches.plain.iter().copied().map(emoji::keywords::base).collect();
            self.sticker_keys.sort_unstable();
            self.sticker_keys.dedup();
        }
        self.plain_results=matches.plain;
        self.plain_matches=matches.keys;
        self.ordered = None;
        if self.active() && self.requested.is_some(){
            // Catalog can arrive after the first search. Reissue only if the
            // langpack has changed the exact emoticon key.
            self.search_after=Some(std::time::Instant::now());
        }
    }
}

fn recent_id() -> egui::Id {
    egui::Id::unique("rayugram-emoji-recent")
}

fn panel_rect_id(chat_id: i64) -> egui::Id {
    egui::Id::unique(("rayugram-emoji-panel-rect", chat_id))
}

/// Whether the selector is expanded. The composer uses this to paint the active
/// smile icon (`historyAttachEmojiActive`, `compose_controls.cpp:5722-5726`).
pub fn is_open(app: &crate::app::RAyugramApp) -> bool {
    app.emoji_panel.open || app.emoji_panel.docked
}

/// Upstream hides the selector when the cursor/click leaves it
/// (`chat_helpers/tabbed_panel.cpp:110-117`, `_hideTimer` after `checkForHide`).
/// The smile button is excluded because it already toggles the panel through
/// `pending_toggle`.
fn clicked_outside(ui: &egui::Ui, chat_id: i64) -> bool {
    let Some(rect) = ui.ctx().data(|data| {
        data.get_temp::<Option<Rect>>(panel_rect_id(chat_id))
            .flatten()
    }) else {
        return false;
    };
    let pointer = ui.input(|input| {
        input
            .pointer
            .interact_pos()
            .filter(|_| input.pointer.any_pressed())
    });
    let Some(pos) = pointer else {
        return false;
    };
    if rect.contains(pos) {
        return false;
    }
    let smile = ui
        .ctx()
        .read_response(egui::Id::unique(("history-emoji", chat_id)));
    !smile.is_some_and(|smile| smile.rect.contains(pos))
}

fn recent(ui: &egui::Ui) -> Vec<u32> {
    recent::plain(ui)
}

fn remember(ui: &egui::Ui, index: u32) {
    recent::record(ui.ctx(), recent::Key::Plain(index));
}

/// The compose field calls this at the top of its panel every frame.
///
/// The selector is drawn in its own foreground `Area` above the compose row:
/// upstream the tabbed selector is a separate panel (`TabbedPanel`) that
/// overlays the message list, and a bottom panel in egui clips content that
/// does not fit its measured rect, which collapsed the selector to one row.
pub(crate) fn show(
    ui: &mut egui::Ui,
    app: &mut crate::app::RAyugramApp,
    chat_id: i64,
    compose_text: &mut String,
) {
    show_state(ui, &mut app.emoji_panel, chat_id, app.worker.is_some(), app.ayu.show_emoji_popup);
    if let Some(item) = app.emoji_panel.custom_choice.take() {
        if app.account.premium || chat_id == app.account.id || item.free_custom_emoji() {
            app.insert_composer_emoji(
                ui.ctx(),
                super::chats::compose_field_id(chat_id),
                chat_id,
                compose_text,
                &item,
            );
            recent::custom(ui.ctx(), app, item);
        } else {
            app.status_notice = Some((
                "Этот эмодзи доступен с Telegram Premium".into(),
                std::time::Instant::now(),
            ));
        }
    }
    for command in std::mem::take(&mut app.emoji_panel.media.commands) {
        if app.worker.is_none() {
            match command {
                crate::telegram::Command::StickerShelf(s) => app
                    .emoji_panel
                    .media
                    .page(s, Err("Нет соединения с Telegram".into())),
                crate::telegram::Command::SearchGif { token, .. } => app
                    .emoji_panel
                    .media
                    .gifs
                    .receive(token, Err("Нет соединения с Telegram".into())),
                _ => {}
            }
        } else {
            app.send(command);
        }
    }
    if let Some(key) = app.emoji_panel.media.gifs.picked.take()
        && super::send_files::inline_gif(app,chat_id,key,compose_text.clone(),Default::default())
    {
        compose_text.clear();
    }
    if let Some(item) = app.emoji_panel.media.picked.take() {
        let gif = app.emoji_panel.tab == Tab::Gifs;
        super::send_confirmation::document(app, chat_id, item, gif);
    }
}

/// Use the same gallery, but consume the choices before they can reach the
/// history sender. Inline GIFs need a document, not a bot-result send.
pub(super) fn welcome(ui:&mut egui::Ui,app:&mut crate::app::RAyugramApp,chat:i64,
    field:egui::Id,text:&mut String,marks:&mut crate::text::composer::DraftEmoji)->Option<Item>{
    show_selector(ui,&mut app.emoji_panel,chat,app.worker.is_some(),app.ayu.show_emoji_popup,true);
    if ui.memory(|m|m.has_focus(super::chats::compose_field_id(chat))){
        ui.memory_mut(|m|m.request_focus(field));
    }
    if let Some(item)=app.emoji_panel.custom_choice.take(){
        if app.account.premium||item.free_custom_emoji(){
            crate::app::RAyugramApp::insert_field_emoji(ui.ctx(),field,text,marks,&item);
            recent::custom(ui.ctx(),app,item);
        }else{
            app.open_settings(super::SettingsPage::Premium);
            app.store_settings.animated_emoji_preview();
        }
    }
    for cmd in std::mem::take(&mut app.emoji_panel.media.commands){app.send(cmd);}
    app.emoji_panel.media.picked.take().or_else(||app.emoji_panel.media.gifs.picked_document().flatten())
}

impl EmojiPanelState {
    // CreatePollStickerPanel uses the sticker gallery with its own target.
    // The avatar builder has different groups, sticker order and search.
    pub(crate) fn poll_sticker(
        &mut self, ui: &mut egui::Ui, body: Rect, chat: i64, connected: bool, premium: bool,
    ) -> Option<Item> {
        self.request_catalog(connected);
        self.media.premium = premium;
        self.media.show(ui, Tab::Stickers, chat, body, &self.words, &self.groups, connected, false);
        self.media.take_poll_choice()
    }

    pub(in crate::ui) fn open_owned(&mut self, ctx:&egui::Context) {
        if !self.open {
            self.media.reopened();
            self.open = true;
            self.hovering = true;
            self.hover_until = None;
            ctx.request_repaint();
        }
    }
    pub(crate) fn toggle_at(&mut self, rect: Rect) {
        self.clicked_smile = Some(rect);
        self.pending_toggle = true;
    }
    fn allow_hover(&mut self, hovered: bool, pos: Option<Pos2>) -> bool {
        // read_response uses the previous layout. While the frame is shrinking
        // it may point at the old (translated) button for exactly one frame.
        if !hovered && !pos.is_some_and(|p| self.clicked_smile.is_some_and(|r| r.contains(p))) {
            self.suppress_hover = false;
            self.clicked_smile = None;
        }
        hovered && !self.suppress_hover
    }

    pub(crate) fn change_chat(&mut self) {
        self.pending_toggle = false;
        self.hovering = false;
        self.hover_until = None;
        self.open = false;
        self.docked = false;
        self.custom_choice = None;
        self.media.picked = None;
        self.media.gifs.picked = None;
        self.media.closed();
    }

    // Maintain the same dialog width while the third section adds room to the frame.
    pub(crate) fn split_basis(&self, body: f32) -> f32 {
        if self.awaiting_resize.is_some() { return body; }
        (body - self.added_width).max(super::window::COLUMN_MIN_WIDTH_LEFT)
    }
}

/// Choose the target before laying out any columns. The click that requests a
/// resize and the frame that receives the new client size are separate events.
pub(crate) fn layout(ctx: &egui::Context, app: &mut crate::app::RAyugramApp, body: f32, allowed: bool) {
    use super::window::third;
    use std::time::{Duration, Instant};
    // SessionController::minimalThreeColumnWidth omits the dialogs column
    // for a standalone peer. The extension is still measured in client px.
    let standalone = app.in_chat_window() && !app.in_archive_window();
    let body = if standalone { body + super::window::COLUMN_MIN_WIDTH_LEFT } else { body };
    let eligible = app.selected_chat.is_some_and(|id| id != app.account.id)
        && app.channel_tools.discussion.is_none();
    let sheet = &mut app.profile_side;
    let state = &mut app.emoji_panel;
    let now = Instant::now();
    let enabled = &mut app.settings.tabbed_selector_section;
    let info = &mut app.settings.third_section_info;
    let fits = body >= third::MIN_BODY;
    let save = Some(now + Duration::from_millis(500));
    if let Some((prior, deadline)) = state.awaiting_resize {
        if (body - prior).abs() >= 0.5 || now >= deadline {
            state.added_width = (body - prior).clamp(0., state.added_width);
            state.awaiting_resize = None;
            if !fits && (*enabled || *info) {
                sheet.fallback = *info && eligible;
                state.open = *enabled && allowed;
                *enabled = false;
                *info = false;
                app.settings_save_after = save;
            }
        } else {
            ctx.request_repaint_after(deadline - now);
        }
    }
    let toggled = std::mem::take(&mut state.pending_toggle);
    let profile = std::mem::take(&mut sheet.toggle) && eligible;
    if (toggled && allowed || profile) && state.awaiting_resize.is_none() {
        state.suppress_hover = true;
        let was_info = *info || (*enabled && !allowed);
        let occupied = (*enabled || *info) && fits;
        if occupied && was_info == profile {
            third::close(ctx, std::mem::take(&mut state.added_width));
            *enabled = false;
            *info = false;
            state.open = false;
        } else if let Some(extension) = if occupied {
            Some(0.)
        } else {
            third::open(ctx, body)
        } {
            *enabled = !profile;
            *info = profile;
            state.open = false;
            if !occupied {
                state.added_width = extension;
            }
            if extension > 0. {
                state.awaiting_resize = Some((body, now + Duration::from_millis(500)));
            }
        } else if profile {
            sheet.fallback = true;
        } else {
            state.open = !state.open || state.hovering;
        }
        state.hovering = false;
        state.hover_until = None;
        app.settings_save_after = save;
        ctx.request_repaint();
    }
    // MainWidget::updateThirdColumnToCurrentChat temporarily replaces a
    // selector in a read-only history, retaining the user's selection.
    let available = fits && state.awaiting_resize.is_none();
    sheet.visible = available && eligible && (*info || (*enabled && !allowed));
    if !sheet.visible {
        sheet.clear_content();
    }
    let docked = *enabled && !*info && allowed && available;
    if docked && !state.docked {
        state.open = false;
        state.hovering = false;
        state.hover_until = None;
        state.media.reopened();
    } else if toggled && state.open {
        state.media.reopened();
    }
    state.docked = docked;
}

pub(crate) fn dock(ui: &mut egui::Ui, app: &mut crate::app::RAyugramApp, chat_id: i64) {
    let rect = ui.available_rect_before_wrap();
    paint_selector(
        ui,
        &mut app.emoji_panel,
        chat_id,
        rect,
        app.worker.is_some(),
    );
}

fn show_state(ui: &mut egui::Ui, state: &mut EmojiPanelState, chat_id: i64, connected: bool, open_on_hover: bool) {
    show_selector(ui, state, chat_id, connected, open_on_hover, false)
}
fn show_selector(ui: &mut egui::Ui, state: &mut EmojiPanelState, chat_id: i64, connected: bool, open_on_hover: bool, owned:bool) {
    // TabbedPanel::eventFilter only controls hover. A click must still open
    // the docked selector or the regular panel in a narrow window.
    if !open_on_hover && state.hovering && !owned {
        state.open = false;
        state.hovering = false;
        state.hover_until = None;
    }
    if state.docked || state.awaiting_resize.is_some() {
        return;
    }
    let hovered = ui.ctx().pointer_hover_pos().is_some_and(|pos| {
        ui.ctx()
            .read_response(egui::Id::unique(("history-emoji", chat_id)))
            .is_some_and(|icon| icon.rect.contains(pos))
    });
    let over_panel = ui.ctx().pointer_hover_pos().is_some_and(|pos| {
        ui.ctx()
            .data(|data| {
                data.get_temp::<Option<Rect>>(panel_rect_id(chat_id))
                    .flatten()
            })
            .is_some_and(|rect| rect.contains(pos))
    });
    let now = std::time::Instant::now();
    let may_open = state.allow_hover(hovered, ui.ctx().pointer_hover_pos());
    if open_on_hover && !state.open && may_open {
        state.open = true;
        state.hovering = true;
        state.media.reopened();
    }
    if state.hovering {
        if hovered || over_panel || state.manager.active() {
            state.hover_until = None;
        } else {
            let deadline = *state
                .hover_until
                .get_or_insert(now + std::time::Duration::from_millis(300));
            if now >= deadline {
                state.open = false;
                state.hovering = false;
            } else {
                ui.ctx().request_repaint_after(deadline - now);
            }
        }
    }
    if !state.open {
        if state.manager.active(){return;}
        state.media.cancel_inline_gifs();
        state.media.closed();
        ui.ctx()
            .data_mut(|data| data.insert_temp(panel_rect_id(chat_id), Option::<Rect>::None));
        return;
    }
    if !state.manager.active() && clicked_outside(ui, chat_id) {
        state.open = false;
        state.media.cancel_inline_gifs();
        state.media.closed();
        ui.ctx()
            .data_mut(|data| data.insert_temp(panel_rect_id(chat_id), Option::<Rect>::None));
        return;
    }

    let viewport = ui.ctx().content_rect();
    // TabbedPanel::updateContentHeight subtracts the panel's outer
    // margins, then adds the selector's tabs and footer outside the clamp.
    let right = (ui.max_rect().right() - if owned { 8. } else { MARGIN_X }).max(viewport.left());
    let edge = ui.cursor().min.y.min(viewport.bottom());
    let bottom = edge - if owned { 10. } else { 0. };
    let available = (bottom - viewport.top()).max(0.0);
    let height = if owned {
        let margins = 42. + FOOTER_HEIGHT;
        let room = (edge - viewport.top() - 24. - margins).max(0.);
        margins + ((room * PANEL_HEIGHT_RATIO).round() - 20.).clamp(PANEL_MIN_HEIGHT, PANEL_MAX_HEIGHT)
    } else {
        (available * PANEL_HEIGHT_RATIO).round().clamp(PANEL_MIN_HEIGHT, PANEL_MAX_HEIGHT)
    }.min(available);
    let width = PANEL_WIDTH.min(right - viewport.left());
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let size = Vec2::new(width, height);
    let pos = Pos2::new(right - width, bottom - height);
    egui::Area::new(egui::Id::unique(("rayugram-emoji-area", chat_id)))
        .order(egui::Order::Foreground)
        .default_size(size)
        .fixed_pos(pos)
        .show(ui.ctx(), |ui| {
            ui.set_min_size(size);
            let rect = Rect::from_min_size(ui.min_rect().min, size);
            paint_selector(ui, state, chat_id, rect, connected);
        });
}

fn paint_selector(
    ui: &mut egui::Ui,
    state: &mut EmojiPanelState,
    chat_id: i64,
    rect: Rect,
    connected: bool,
) {
    let painter = ui.painter().clone();
    painter.rect_filled(
        rect,
        if state.docked {
            CornerRadius::ZERO
        } else {
            panel_radius()
        },
        palette_color("emojiPanBg"),
    );
    ui.ctx()
        .data_mut(|data| data.insert_temp(panel_rect_id(chat_id), Some(rect)));
    let tabs = [
        (Tab::Emoji, "Эмодзи"),
        (Tab::Stickers, "Стикеры"),
        (Tab::Gifs, "GIF"),
    ];
    for (index, (tab, label)) in tabs.into_iter().enumerate() {
        let w = rect.width() / 3.;
        let cell = Rect::from_min_size(
            rect.min + egui::vec2(w * index as f32, 0.),
            egui::vec2(w, 43.),
        );
        let r = ui
            .interact(
                cell,
                egui::Id::unique(("selector-tab", chat_id, index)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let active = state.tab == tab;
        let color = if active {
            palette_color("windowBgActive")
        } else {
            palette_color("emojiPanHeaderFg")
        };
        let text = painter.layout_no_wrap(label.into(), crate::ui::theme::semibold(13.), color);
        let top = egui::pos2(cell.center().x - text.size().x / 2., cell.top() + 12.);
        if active {
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(top.x, cell.top() + 40.),
                    egui::vec2(text.size().x, 3.),
                ),
                2.,
                color,
            );
        }
        painter.galley(top, text, color);
        if r.clicked() {
            if state.tab == Tab::Gifs && tab != Tab::Gifs {
                state.media.cancel_inline_gifs();
            }
            state.tab = tab;
        }
    }
    let rect = Rect::from_min_max(rect.min + egui::vec2(0., 43.), rect.max);
    state.request_catalog(connected);
    if state.tab != Tab::Emoji {
        state.media.show(ui, state.tab, chat_id, rect,&state.words,&state.groups,connected,true);
        return;
    }
    grid::catalog(ui, state, chat_id, rect, connected);
}

fn emoji_search(
    ui: &mut egui::Ui,
    state: &mut EmojiSearch,
    words: &Words,
    groups: &[IconGroup],
    media: &mut Library,
    body: &mut Rect,
    connected: bool,
    reactions: bool,
) {
    let key=if reactions {"emoji-query"}else{"emoji-main-query"};
    let changed=avatar::search_field(ui,state,groups,media,body,key,egui::vec2(9.,10.));
    update_search(ui,state,words,groups,media,connected,changed);
}

fn update_search(
    ui: &egui::Ui,
    state: &mut EmojiSearch,
    words: &Words,
    groups: &[IconGroup],
    media: &mut Library,
    connected: bool,
    changed: bool,
) {
    if changed {
        state.requested = None;
        state.pack = None;
        state.search.clear();
        state.search_packs.clear();
        state.search_next = None;
        state.search_error = None;
        state.loading = None;
        state.rank=recent(ui);
        state.refresh_plain_results(words, groups);
        state.search_after =
            Some(std::time::Instant::now() + std::time::Duration::from_millis(400));
    }
    if let Some(due) = state.search_after {
        let now = std::time::Instant::now();
        if now < due {
            ui.ctx().request_repaint_after(due - now);
        } else {
            state.search_after = None;
            let group = state.group.and_then(|i| groups.get(i));
            let text = group.map_or_else(|| state.query.trim().to_owned(), |group| group.emoticons.join(" "));
            let typed=[text.clone()];
            let terms=group.map_or(typed.as_slice(),|g|g.emoticons.as_slice());
            let emoticon=if state.stickers{String::new()}else{emoji::keywords::search(terms,words,&state.rank,true).emoticon()};
            if connected && (!text.is_empty() || !emoticon.is_empty()) {
                let query = IconQuery {
                    stickers: state.stickers,
                    text,
                    emoticon,
                    offset: 0,
                };
                if state.requested.as_ref().is_none_or(|v|v.text!=query.text||v.emoticon!=query.emoticon||v.stickers!=query.stickers){
                    state.loading = Some(now);
                    state.requested = Some(query.clone());
                    media.commands.push(Command::SearchComposerEmoji { query });
                }
            }
        }
    }
}

fn custom_cell(
    ui: &mut egui::Ui,
    media: &mut Library,
    rect: Rect,
    id: egui::Id,
    item: &Item,
    selector: Option<(i64,bool)>,
    reactions: bool,
) -> bool {
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 8., palette_color("windowBgOver"));
    }
    if let Some((chat,recent))=selector{
        packs::selector(ui,&response,recent.then(||recent::Key::Custom(item.doc.id())),Some(item),chat);
    }
    media.paint_preview(
        ui,
        item,
        Rect::from_center_size(rect.center(), Vec2::splat(25.)),
        if reactions { crate::ui::power::effective(ui.ctx()).emoji_reactions }
        else { crate::ui::power::effective(ui.ctx()).emoji_panel },
        palette_color("windowFg"),
    );
    response.clicked()
}

pub(crate) enum EmojiChoice {
    Plain(u32),
    Custom(Item),
}

fn emoji_results(
    ui: &mut egui::Ui,
    state: &mut EmojiSearch,
    packs: &[IconPack],
    media: &mut Library,
    body: Rect,
    reactions: Option<grid::reactions::Panel<'_>>,
    allow_custom: bool,
    recents: &[Item],
    chat:Option<i64>,
) -> Option<EmojiChoice> {
    // Filter suggested sets, not the user's recent emoji or Unicode results.
    let only_added = media.only_added;
    let visible = |id| !only_added || packs.iter().any(|pack| pack.set.id == id);
    if let Some(Shelf::Set(id, _)) = state.pack && !visible(id) {
        state.pack = None;
    }
    let pack = state.pack;
    if let Some(shelf) = pack {
        media.request(shelf);
    }
    // Reaction search is a filter over the provided recent document list.
    // A keyword ranking can change the plain emoji grid, never this order.
    let ranked = reactions.map(|panel|panel.matches(&state.plain_matches));
    let plain = if pack.is_some() { &[][..] }
        else { ranked.as_deref().unwrap_or(&state.plain_results) };
    let search_sets = allow_custom && !state.plain_matches.is_empty();
    if search_sets && !only_added {
        media.request(Shelf::FeaturedEmoji);
    }
    let featured = media.featured_emoji.clone().filter(|_| !only_added);
    let order = || packs.iter().map(|p| Shelf::Set(p.set.id,p.set.access_hash))
        .chain(featured.iter().flat_map(|sets| sets.iter().copied()));
    if search_sets && pack.is_none() {
        media.request_search_sets(order());
    }
    // EmojiListWidget::appendPremiumSearchResults puts recent, installed and
    // featured matches before cloud results. The cap applies only to local hits.
    let revision = (media.page_revision, state.search.len(), state.search_packs.len(), only_added, allow_custom);
    let ids = || recents.iter().map(|item| item.doc.id());
    if state.ordered.as_ref().is_none_or(|last| {
        last.revision != revision || last.recents.iter().copied().ne(ids())
    }) {
        let local = recents.iter().chain(order().filter_map(|key|media.items(key)).flatten());
        let shown = ranked.as_ref().map_or(state.plain_results.len(),Vec::len);
        let limit = if search_sets { 256usize.saturating_sub(shown) } else { 0 };
        let items = avatar::ordered_items(&state.plain_matches, local, &state.search, limit);
        let mut seen = std::collections::HashSet::new();
        let shortcuts = packs.iter()
            .filter(|p| state.group.is_none() && avatar::matching_pack(p,state.query.trim()))
            .chain(&state.search_packs)
            .filter(|p| visible(p.set.id) && seen.insert(p.set.id))
            .cloned().collect();
        state.ordered = Some(OrderedResults { revision, recents:ids().collect(), filtered_count:0, items, shortcuts });
    }
    let ordered = state.ordered.as_ref().unwrap();
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
    child.shrink_clip_rect(body);
    child.spacing_mut().item_spacing = Vec2::ZERO;
    let mut picked = None;
    let mut toggle = None;
    let salt=("emoji-search-results",&state.query,state.group,pack);
    let solid=reactions.is_some_and(|p|p.settings);
    let scroll = if solid { super::scroll::vertical(&child,salt,false) }
        else { egui::ScrollArea::vertical().id_salt(salt) }
        .max_height(body.height().max(0.))
        .auto_shrink([false,false])
        .show(&mut child,|ui|{
            if let Some(error) = &state.search_error { ui.label(error); }
            if !ordered.shortcuts.is_empty() {
                toggle = avatar::search_shortcuts(ui,media,body.width(),&ordered.shortcuts,pack,chat.is_some());
            } else if let Some(selected) = packs.iter()
                .find(|p| Some(Shelf::Set(p.set.id,p.set.access_hash))==pack) {
                grid::section_header(ui,body.width(),&selected.set.title);
            }
            if let Some(chat)=chat && !ordered.shortcuts.is_empty() && let Some(key)=pack
                && let Some(set)=ordered.shortcuts.iter().find(|s|Shelf::Set(s.set.id,s.set.access_hash)==key){
                let (row,_)=ui.allocate_exact_size(egui::vec2(body.width(),HEADER_HEIGHT),Sense::hover());
                let value=media.items(key).map_or(set.set.count.max(0)as usize,<[Item]>::len);
                grid::header(ui,row,&crate::telegram::settings_security::labels::counted("lng_custom_emoji_count",value,["{count} эмодзи";3]));
                packs::heading(ui,row,set,chat);
            }
            grid::results(ui, body.width(), reactions, plain, &ordered.items, media, pack, &mut picked,chat)
        });
    let reached_end = scroll.inner;
    if solid {
        // Filtering pins the query field, but keeps the full scroll track.
        // Include the header in both heights so the last offset is unchanged.
        let mut full = scroll;
        full.inner_rect.min.y -= grid::SEARCH_H;
        full.content_size.y += grid::SEARCH_H;
        super::scroll::overlay(ui, &full, super::scroll::Kind::Emoji);
    }
    if let Some(next)=toggle {
        state.pack=next;
        ui.ctx().request_repaint();
    }
    if pack.is_none()
        && reached_end
        && let (Some(offset), Some(current)) = (state.search_next.take(), state.requested.as_ref())
    {
        let query = IconQuery {
            offset,
            ..current.clone()
        };
        state.requested = Some(query.clone());
        media.commands.push(Command::SearchComposerEmoji { query });
    }
    picked
}

fn pack_bar(
    ui: &mut egui::Ui,
    search: &mut EmojiSearch,
    packs: &[IconPack],
    media: &mut Library,
    rect: Rect,
    with_smiles: bool,
) -> bool {
    let tabs = packs.iter().map(|p| (
        Shelf::Set(p.set.id, p.set.access_hash), p.set.title.as_str(), p.cover.as_ref(),
    ));
    pack_tabs(ui, search, tabs, media, rect, with_smiles)
}

fn pack_tabs<'a>(
    ui: &mut egui::Ui,
    search: &mut EmojiSearch,
    tabs: impl Iterator<Item = (Shelf, &'a str, Option<&'a Item>)>,
    media: &mut Library,
    rect: Rect,
    _with_smiles: bool,
) -> bool {
    let mut jumped = false;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.shrink_clip_rect(rect);
    egui::ScrollArea::horizontal()
        .id_salt("emoji-pack-bar")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(&mut child, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                ui.add_space(3.);
                let (slot, recent) = ui.allocate_exact_size(egui::vec2(30., rect.height()), Sense::click());
                if recent.hovered() || search.pack.is_none() {
                    ui.painter().rect_filled(slot.shrink(3.), 8., palette_color("windowBgRipple"));
                }
                let icon = super::assets::load_adaptive_mask(ui.ctx(), "emoji-recent",
                    super::channel_tools::resource!("emoji/emoji_recent"));
                super::paint_icon(ui.painter(), &icon, Rect::from_center_size(slot.center(), Vec2::splat(22.)),
                    palette_color(if search.pack.is_none() { "windowFg" } else { "emojiIconFg" }));
                if recent.on_hover_text("Недавние").clicked() {
                    jumped = true;
                    *search = EmojiSearch { stickers: search.stickers, ..Default::default() };
                }
                for (key, title, cover) in tabs {
                    let (slot, response) = ui.allocate_exact_size(egui::vec2(30., rect.height()), Sense::click());
                    if response.hovered() || search.pack == Some(key) {
                        ui.painter()
                            .rect_filled(slot, 8., palette_color("windowBgRipple"));
                    }
                    if cover.is_none() && ui.is_rect_visible(slot) {
                        media.request(key);
                    }
                    let first = media
                        .items(key)
                        .and_then(|items| items.first())
                        .cloned();
                    if let Some(cover) = cover.or(first.as_ref()) && ui.is_rect_visible(slot) {
                        media.paint_preview(
                            ui,
                            cover,
                            Rect::from_center_size(slot.center(), Vec2::splat(24.)),
                            false,
                            palette_color("windowFg"),
                        );
                    }
                    if response.on_hover_text(title).clicked() {
                        jumped = true;
                        *search = EmojiSearch { pack: Some(key), stickers: search.stickers, ..Default::default() };
                    }
                }
            });
        });
    jumped
}

#[derive(Default)]
struct FieldPicker {
    owner: Option<egui::Id>,
    search: EmojiSearch,
    section: usize,
    jump_to: Option<usize>,
}

/// TabbedSelector::Mode::EmojiOnly. Share the library and the recent list with
/// the composer but keep search requests, position and picks independent.
pub(crate) fn pick_field_emoji(
    ui: &mut egui::Ui,
    app: &mut crate::app::RAyugramApp,
    owner: egui::Id,
    height: f32,
) -> Option<EmojiChoice> {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(PANEL_WIDTH, height), Sense::hover());
    field_grid(ui, app, owner, rect, grid::Layout::Field)
}

/// Ui::AddEmojiToggleToField, TabbedPanel::updateContentHeight and
/// TabbedSelector::updateFooterGeometry. EmojiOnly has no tabs slider.
pub(in crate::ui) fn pick_note_emoji(
    ui: &mut egui::Ui,
    app: &mut crate::app::RAyugramApp,
    owner: egui::Id,
    available: f32,
    below: bool,
) -> Option<EmojiChoice> {
    const MARGINS: f32 = FOOTER_HEIGHT + 8.;
    const CONTENT_MAX: f32 = 278.;
    let height = (available - 20. - MARGINS).clamp(CONTENT_MAX / 2., CONTENT_MAX) + MARGINS;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(PANEL_WIDTH, height), Sense::hover());
    let layout = if below { grid::Layout::Field } else { grid::Layout::FieldAbove };
    field_grid(ui, app, owner, rect, layout)
}

fn query_id(ui:&egui::Ui)->egui::Id {
    egui::Id::unique("emoji-main-query").with(ui.ctx().viewport_id())
}
pub(in crate::ui) fn query_focused(ui:&egui::Ui)->bool {
    let id=query_id(ui);
    ui.memory(|m|m.has_focus(id))
}
pub(in crate::ui) fn release_query(ui:&egui::Ui) {
    let id=query_id(ui);
    ui.memory_mut(|m|m.surrender_focus(id));
}

pub(in crate::ui) fn close_article_picker(app:&mut crate::app::RAyugramApp, key:i64) {
    app.emoji_panel.article_pickers.remove(&key);
}
pub(in crate::ui) fn pick_article_emoji(
    ui:&mut egui::Ui, app:&mut crate::app::RAyugramApp, key:i64, rect:Rect,
)->Option<EmojiChoice>{
    let panel = &mut app.emoji_panel;
    let mut picker = panel.article_pickers.remove(&key).unwrap_or_default();
    std::mem::swap(&mut picker, &mut panel.field_picker);
    let choice = field_grid(ui, app, egui::Id::unique(("article-picker",key)), rect, grid::Layout::Article);
    let panel = &mut app.emoji_panel;
    std::mem::swap(&mut picker, &mut panel.field_picker);
    panel.article_pickers.insert(key, picker);
    choice
}

fn field_grid(
    ui:&mut egui::Ui, app:&mut crate::app::RAyugramApp, owner:egui::Id, rect:Rect, layout:grid::Layout,
)->Option<EmojiChoice>{
    let online = app.worker.is_some();
    let state = &mut app.emoji_panel;
    state.request_catalog(online);
    if state.field_picker.owner != Some(owner) {
        state.field_picker = FieldPicker { owner: Some(owner), jump_to: Some(0), ..Default::default() };
    }
    let exchange = |panel: &mut EmojiPanelState| {
        std::mem::swap(&mut panel.section, &mut panel.field_picker.section);
        std::mem::swap(&mut panel.jump_to, &mut panel.field_picker.jump_to);
        std::mem::swap(&mut panel.search, &mut panel.field_picker.search);
    };
    exchange(state);
    let choice = grid::catalog_view(ui, state, owner.value() as i64, rect, online, layout);
    exchange(state);
    if let Some(EmojiChoice::Plain(index)) = &choice {
        remember(ui, *index);
    }
    choice
}

pub(crate) fn pick_text_emoji(
    ui: &mut egui::Ui,
    state: &mut EmojiPanelState,
    id: i64,
) -> Option<&'static str> {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(PANEL_WIDTH, 280.), Sense::hover());
    let footer = Rect::from_min_max(
        Pos2::new(rect.left(), rect.bottom() - FOOTER_HEIGHT),
        rect.max,
    );
    let jump = paint_footer(ui, state, id, footer);
    let entry = grid::plain(ui, state, id, Rect::from_min_max(rect.min,footer.right_top()), jump)?;
    remember(ui, entry);
    emoji::text(entry)
}

/// Category tabs (`StickersListFooter::paintSelectionBg`,
/// `stickers_list_footer.cpp:314-319,1145-1151`).
fn paint_footer(
    ui: &mut egui::Ui,
    state: &mut EmojiPanelState,
    chat_id: i64,
    footer: Rect,
) -> Option<usize> {
    let mut jump = None;
    let painter = ui.painter().clone();
    let single = (footer.width() - ICON_SKIP) / emoji::icons::NAMES.len() as f32;
    for (index, _name) in emoji::icons::NAMES.iter().enumerate() {
        let left = footer.left() + ICON_SKIP + index as f32 * single;
        let cell = Rect::from_min_size(
            Pos2::new(left, footer.top()),
            Vec2::new(single, FOOTER_HEIGHT),
        );
        let id = egui::Id::unique(("emoji-tab", chat_id, index));
        let response = ui.interact(cell, id, Sense::click());
        let active = state.section == index;
        if active || response.hovered() {
            let pill = Rect::from_center_size(
                Pos2::new(cell.center().x, footer.top() + FOOTER_HEIGHT / 2.0),
                Vec2::new(ICON_AREA, ICON_AREA),
            );
            painter.rect_filled(pill, panel_radius(), palette_color("windowBgRipple"));
        }
        if let Some(texture) = emoji::icons::texture(ui.ctx(), index) {
            let size = emoji::icons::icon_size(ui.ctx(), index);
            let icon = Rect::from_min_size(
                Pos2::new(
                    left + (single - size.x) / 2.0,
                    footer.top() + (FOOTER_HEIGHT - size.y) / 2.0,
                ),
                size,
            );
            let tint = if active {
                palette_color("emojiSubIconFgActive")
            } else {
                palette_color("emojiIconFg")
            };
            painter.image(
                texture.id(),
                icon,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                tint,
            );
        }
        let _ = _name;
        if response.clicked() {
            jump = Some(index);
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    jump
}

/// Inserts the sequence into the compose field at the caret
/// (`TabbedSelector` -> `InputField::insertEmoji`) and remembers it as recent.
fn insert(ui: &egui::Ui, chat_id: i64, index: u32) {
    let Some(text) = emoji::text(index) else {
        return;
    };
    remember(ui, index);
    ui.ctx()
        .memory_mut(|memory| memory.request_focus(crate::ui::chats::compose_field_id(chat_id)));
    ui.ctx()
        .input_mut(|input| input.events.push(egui::Event::Text(text.to_owned())));
}

/// st::emojiPanRadius as an egui corner radius.
fn panel_radius() -> CornerRadius {
    PANEL_RADIUS.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selector_survives_chat_changes_without_sending_to_a_read_only_chat() {
        let ctx = egui::Context::default();
        let mut app = crate::app::RAyugramApp::isolated(&ctx);
        app.emoji_panel.pending_toggle = true;
        layout(&ctx, &mut app, 1180., true);
        assert!(app.emoji_panel.docked);
        assert!(!app.emoji_panel.open);
        app.close_emoji_panel();
        layout(&ctx, &mut app, 1180., false);
        assert!(!app.emoji_panel.docked);
        assert!(app.settings.tabbed_selector_section);
        layout(&ctx, &mut app, 931., true);
        assert!(!app.emoji_panel.docked);
        layout(&ctx, &mut app, 932., true);
        assert!(app.emoji_panel.docked);
        app.emoji_panel.pending_toggle = true;
        layout(&ctx, &mut app, 932., true);
        assert!(!app.settings.tabbed_selector_section);
        app.emoji_panel.pending_toggle = true;
        layout(&ctx, &mut app, 400., true);
        assert!(app.emoji_panel.open && !app.emoji_panel.docked);
        app.emoji_panel.pending_toggle = true;
        layout(&ctx, &mut app, 400., true);
        assert!(!is_open(&app));
    }

    #[test]
    fn switching_info_and_selector_reuses_the_same_column() {
        let ctx = egui::Context::default();
        let mut app = crate::app::RAyugramApp::isolated(&ctx);
        app.selected_chat = Some(-42);
        app.profile_side.toggle = true;
        layout(&ctx, &mut app, 1180., true);
        assert!(app.profile_side.visible && !app.emoji_panel.docked);
        app.emoji_panel.added_width = 292.;
        app.emoji_panel.pending_toggle = true;
        layout(&ctx, &mut app, 1180., true);
        assert!(!app.profile_side.visible && app.emoji_panel.docked);
        assert_eq!(app.emoji_panel.added_width, 292.);
        layout(&ctx, &mut app, 1180., false);
        assert!(app.profile_side.visible && !app.emoji_panel.docked);
        layout(&ctx, &mut app, 1180., true);
        assert!(!app.profile_side.visible && app.emoji_panel.docked);
        app.profile_side.toggle = true;
        layout(&ctx, &mut app, 1180., true);
        assert!(app.profile_side.visible && !app.emoji_panel.docked);
        assert_eq!(app.emoji_panel.added_width, 292.);
        app.profile_side.toggle = true;
        layout(&ctx, &mut app, 1180., true);
        assert!(!app.profile_side.visible && !app.emoji_panel.docked);
        assert_eq!(app.emoji_panel.added_width, 0.);
        app.profile_side.toggle = true;
        layout(&ctx, &mut app, 401., true);
        assert!(app.profile_side.fallback && !app.profile_side.visible);
    }

    #[test]
    fn stationary_pointer_does_not_reopen_the_floating_panel_after_resize() {
        let mut state = EmojiPanelState::default();
        let click = egui::pos2(733., 632.);
        state.toggle_at(Rect::from_center_size(click, egui::vec2(44., 46.)));
        state.suppress_hover = true;
        assert!(!state.allow_hover(false, Some(click)));
        assert!(!state.allow_hover(true, Some(click)));
        assert!(!state.allow_hover(false, Some(egui::pos2(410., 632.))));
        assert!(state.allow_hover(true, Some(click)));
    }
    #[test]
    fn adding_a_column_keeps_the_dialog_list_at_its_original_width() {
        let state = EmojiPanelState { added_width: 292., ..Default::default() };
        assert_eq!(state.split_basis(1472.), 1180.);
        assert_eq!(state.split_basis(1020.), 728.);
    }

    #[test]
    fn selector_opens_above_composer_and_contains_recent_and_people() {
        let context = egui::Context::default();
        crate::ui::theme::install_theme(&context);
        let mut state = EmojiPanelState {
            open: true,
            ..Default::default()
        };
        for _ in 0..2 {
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 700.0))),
                    ..Default::default()
                },
                |ui| {
                    egui::Panel::bottom("test-composer")
                        .default_size(46.0)
                        .show(ui, |ui| {
                            let top = ui.cursor().min.y;
                            show_state(ui, &mut state, 1, false, true);
                            let rect = ui
                                .ctx()
                                .data(|data| data.get_temp::<Option<Rect>>(panel_rect_id(1)))
                                .flatten()
                                .unwrap();
                            assert_eq!(rect.width(), PANEL_WIDTH);
                            assert!((rect.bottom() - top).abs() <= 1.0);
                            assert_eq!(recent(ui).len(), 34);
                            for section in [0, 1] {
                                assert!(
                                    ui.ctx()
                                        .read_response(egui::Id::unique((
                                            "emoji-cell",
                                            1_i64,
                                            section as usize,
                                            0_usize
                                        )))
                                        .is_some()
                                );
                            }
                        });
                },
            );
            output.textures_delta.clear();
        }
    }
}
