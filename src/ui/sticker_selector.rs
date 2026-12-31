use crate::ui::theme::color as palette_color;
use crate::{
    telegram::{
        Command,
        stickers::{Item, Page, Set, Shelf},
    },
    ui::MediaContent,
};
use eframe::egui::{self, Color32, Rect, Sense, Vec2};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

#[path = "sticker_selector/preview.rs"]
pub(super) mod preview;
#[path = "sticker_selector/gallery.rs"]
mod gallery;
#[path = "sticker_selector/footer.rs"]
mod footer;
#[path = "sticker_selector/gifs.rs"]
mod gifs;
#[path = "sticker_selector/mosaic.rs"]
mod mosaic;
#[path = "sticker_selector/outlines.rs"]
mod outlines;
const THUMBNAIL_LIMIT: usize = 160;
const OPEN_THUMBNAIL_BYTES: usize = 64 * 1024 * 1024;
const CLOSED_THUMBNAIL_BYTES: usize = 8 * 1024 * 1024;
const INLINE_PREVIEW_REQUESTS: usize = 4;
const PANEL_PREVIEW_REQUESTS: usize = 8;

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub enum Tab {
    #[default]
    Emoji,
    Stickers,
    Gifs,
}

// StickersListWidget::refreshRecent keeps favorites in their own section.
// Cache the original indices, so changing the display limit doesn't refetch the page.
fn recent_indices(ids: impl Iterator<Item = i64>, favorites: impl Iterator<Item = i64>) -> Vec<usize> {
    let mut seen: HashSet<_> = favorites.collect();
    ids.enumerate().filter_map(|(i, id)| seen.insert(id).then_some(i)).collect()
}

fn visible_recent(indices: &[usize], unlimited: bool) -> &[usize] {
    if unlimited { indices } else { &indices[..indices.len().min(20)] }
}

#[derive(Default)]
pub struct Library {
    outlines: outlines::Outlines,
    pack_open: bool,
    full:Option<preview::Full>,
    recent: Vec<usize>,
    pub(crate) unlimited_recent: bool,
    pub(crate) only_added: bool,
    pub(crate) premium:bool,
    active: Shelf,
    sets: Vec<Set>,
    pages: HashMap<Shelf, Vec<Item>>,
    pub(super) emoji_index: HashMap<Shelf,crate::telegram::stickers::suggestions::Index>,
    requests: HashSet<Shelf>,
    dirty: HashSet<Shelf>,
    errors: HashMap<Shelf, String>,
    installed: bool,
    upload_markup_video: bool,
    pub(crate) photo_groups: Option<Arc<[crate::telegram::forum::IconGroup]>>,
    avatar_picker_visible: bool,
    pub(crate) avatar_shelf: Option<Shelf>,
    status_picker_visible: bool,
    status_group_ids: HashSet<i64>,
    pub(super) composer_group_ids: HashSet<i64>,
    // A retained 48px poster costs at most 9 KiB. The full animations still
    // share the strict open / closed budgets with the other emoji surfaces.
    status_posters: indexmap::IndexMap<i64, egui::TextureHandle>,
    avatar_started: Option<Instant>,
    // A paused tile only needs its poster. Keep that frame while the editor
    // is open even if the larger animation has left the shared cache.
    avatar_posters: HashMap<i64, egui::TextureHandle>,
    pub(super) page_revision: u64,
    pub(super) featured_emoji: Option<Arc<[Shelf]>>,
    thumbs: HashMap<i64, (MediaContent, bool)>,
    thumb_order: VecDeque<i64>,
    visible_tiles: HashSet<i64>,
    drawing_tiles: HashSet<i64>,
    // Completion grids and appearance pickers can be visible independently
    // of the tabbed selector. Merge their visibility across all chat windows.
    inline_grid_visible: bool,
    drawing_inline_grid: bool,
    thumb_bytes: usize,
    showing: bool,
    topic_picker_visible: bool,
    reaction_picker_visible: bool,
    fetching: HashSet<i64>,
    missing: HashSet<i64>,
    inline_retry: HashMap<i64, Instant>,
    visible_inline: HashSet<i64>,
    dialog_inline: Vec<i64>,
    inline_over_budget: HashSet<i64>,
    pub commands: Vec<Command>,
    pub picked: Option<Item>,
    // Kept separate from the compose and GIF send paths, including while a
    // chat or an overlay is closing during the selection frame.
    poll_choice: Option<Item>,
    pub gifs: super::gif_search::Search,
    pub(super) gif_query: super::EmojiSearch,
    pub(super) sticker_query: super::EmojiSearch,
    pub(crate) search_owner: Option<(i64,u64)>,
    matches: super::input::stickers::Matches,
    sticker_groups: Option<Arc<[super::IconGroup]>>,
    gif_section: Option<i64>,
    sticker_jump: Option<Shelf>,
    gif_reset: bool,
    gallery_owner: Option<(i64,bool,bool)>,
    held: Option<gallery::Press>,
    editor_sticker: Option<(i64, Option<Result<Arc<image::RgbaImage>, String>>)>,
}
impl Library {
    pub(super) fn refresh_sticker_matches(&mut self,words:&super::Words){
        if self.sticker_query.active() {
            self.sticker_query.refresh_plain_results(words,self.sticker_groups.as_deref().unwrap_or_default());
        }
    }

    pub(crate) fn reaction_picker_visible(&mut self, visible: bool) {
        if std::mem::replace(&mut self.reaction_picker_visible, visible) != visible {
            if visible {
                self.inline_over_budget.clear();
            } else {
                self.trim_previews();
            }
        }
    }

    pub(super) fn pack_visible(&mut self, open: bool) {
        if std::mem::replace(&mut self.pack_open, open) && !open {
            self.trim_previews();
        }
    }

    pub(super) fn register_status_groups(&mut self, groups: &[crate::telegram::forum::IconGroup]) {
        self.status_group_ids = groups.iter().map(|group| group.id).collect();
    }

    pub(super) fn status_picker_visible(&mut self, visible: bool) {
        if std::mem::replace(&mut self.status_picker_visible, visible) != visible {
            if visible {
                self.inline_over_budget.clear();
                self.missing.retain(|id| self.inline_retry.contains_key(id));
            } else {
                self.trim_previews();
            }
        }
    }

    pub(super) fn paint_status(
        &mut self, ui: &egui::Ui, item: &Item, rect: Rect, animate: bool, color: Color32,
    ) -> bool {
        let id = item.doc.id();
        if ui.is_rect_visible(rect) {
            self.drawing_tiles.insert(id);
        }
        let tint = if item.uses_text_color() { color } else { Color32::WHITE };
        if let Some((content, _)) = self.thumbs.get(&id) {
            let frame = &content.frames[0];
            if !self.fetching.contains(&id) && frame.size().iter().all(|size| *size <= 48)
                && self.status_posters.get(&id).is_none_or(|saved| frame.id() != saved.id())
            {
                if self.status_posters.len() >= THUMBNAIL_LIMIT && !self.status_posters.contains_key(&id) {
                    self.status_posters.shift_remove_index(0);
                }
                self.status_posters.insert(id, frame.clone());
            }
            paint_preview_frame(ui, content, rect, animate, true, tint, 0);
            true
        } else {
            self.request_preview(item);
            if let Some(frame) = self.status_posters.get(&id) {
                paint_fitted_frame(ui, frame, frame.size_vec2(), rect, tint, 0);
                true
            } else {
                false
            }
        }
    }
    pub(crate) fn avatar_picker_visible(&mut self, visible: bool) {
        if std::mem::replace(&mut self.avatar_picker_visible, visible) != visible {
            self.avatar_started = visible.then(Instant::now);
            self.avatar_posters.clear();
            if visible {
                self.inline_over_budget.clear();
                self.request(Shelf::PhotoGroups);
            } else {
                self.trim_previews();
            }
        }
    }

    pub(crate) fn topic_picker_visible(&mut self, visible: bool) {
        if std::mem::replace(&mut self.topic_picker_visible, visible) != visible {
            if visible {
                self.inline_over_budget.clear();
            } else {
                self.trim_previews();
            }
        }
    }
    pub fn cancel_inline_gifs(&mut self) {
        self.gifs.cancel(&mut self.commands);
        self.gif_query=Default::default();
        self.gif_section=None;
        self.gif_reset=true;
    }
    pub fn reopened(&mut self) {
        self.showing = true;
        self.missing.clear();
        self.inline_over_budget.clear();
    }

    pub fn closed(&mut self) {
        self.held=None;
        if std::mem::take(&mut self.showing) {
            self.sticker_query=Default::default();
            self.sticker_jump=Some(Shelf::Recent);
            self.trim_previews();
        }
    }
    fn refresh_recent(&mut self, changed: Shelf) {
        if matches!(changed, Shelf::Recent | Shelf::Favorites) {
            let ids = |shelf| self.pages.get(&shelf).into_iter().flatten().map(|item| item.doc.id());
            self.recent = recent_indices(ids(Shelf::Recent), ids(Shelf::Favorites));
        }
    }

    pub fn page(&mut self, s: Shelf, result: Result<Page, String>) {
        self.requests.remove(&s);
        if self.dirty.remove(&s) {
            return;
        }
        self.page_revision = self.page_revision.wrapping_add(1);
        match result {
            Ok(Page::Sets(sets)) => {
                self.installed = true;
                let outdated=self.sets.iter().filter(|old|sets.iter().any(|new|new.key==old.key&&old.hash!=new.hash))
                    .map(|old|old.key).collect::<Vec<_>>();
                for key in outdated{self.invalidate(key);}
                if matches!(self.active, Shelf::Set(..))
                    && !sets.iter().any(|set| set.key == self.active)
                {
                    self.active = Shelf::Recent;
                }
                self.sets = sets;
            }
            Ok(Page::StickerGroups(groups)) => self.sticker_groups = Some(groups.into()),
            Ok(Page::PhotoGroups(groups)) => self.photo_groups = Some(groups.into()),
            Ok(Page::FeaturedEmoji(order)) => self.featured_emoji = Some(order.into()),
            Ok(Page::GroupPhoto { items, upload_markup_video }) => {
                self.upload_markup_video = upload_markup_video;
                self.pages.insert(s, items);
            }
            Ok(Page::Indexed(items,index))=>{
                self.emoji_index.insert(s,index);
                self.pages.insert(s,items);
                self.refresh_recent(s);
            }
            Ok(Page::Items(items)) => {
                self.pages.insert(s, items);
                self.refresh_recent(s);
            }
            Err(e) => {
                self.errors.insert(s, e);
            }
        }
    }
    /// A full pack loaded from StickerSetBox supersedes a thumbnail request.
    pub(super) fn store_pack(&mut self,s:Shelf,items:Vec<Item>){
        self.invalidate(s);
        self.pages.insert(s,items);
    }
    pub(super) fn failed(&self, s: Shelf) -> bool { self.errors.contains_key(&s) }
    pub fn invalidate(&mut self, s: Shelf) {
        self.page_revision = self.page_revision.wrapping_add(1);
        if self.requests.contains(&s) {
            self.dirty.insert(s);
        }
        self.pages.remove(&s);
        self.emoji_index.remove(&s);
        self.refresh_recent(s);
        self.errors.remove(&s);
        if s == Shelf::StickerGroups {self.sticker_groups=None;}
        if s == Shelf::PhotoGroups {
            self.photo_groups = None;
        }
        if s == Shelf::FeaturedEmoji {
            self.featured_emoji = None;
        }
        if s == Shelf::Installed {
            self.installed = false;
        }
    }
    pub fn preview(
        &mut self,
        ctx: &egui::Context,
        id: i64,
        text_color: bool,
        result: Result<Arc<crate::media::DecodedMedia>, String>,
    ) {
        if !self.fetching.remove(&id) {
            return;
        }
        if let Some((_, output)) = self.editor_sticker.as_mut().filter(|(active, _)| *active == id) {
            *output = Some(match &result {
                Ok(decoded) => decoded.frames.first().cloned().map(Arc::new).ok_or_else(|| "Не удалось открыть стикер".to_owned()),
                Err(error) => Err(error.clone()),
            });
        }
        if let Ok(decoded) = result {
            self.store_preview(ctx, id, text_color, decoded);
        }
        if !self.thumbs.contains_key(&id) && !self.inline_over_budget.contains(&id) {
            self.missing.insert(id);
            self.inline_retry.insert(id, Instant::now() + Duration::from_secs(30));
        }
    }
    pub fn preview_while_loading(
        &mut self,
        ctx: &egui::Context,
        id: i64,
        text_color: bool,
        decoded: Arc<crate::media::DecodedMedia>,
    ) {
        if self.fetching.contains(&id) {
            self.store_preview(ctx, id, text_color, decoded);
        }
    }
    fn store_preview(
        &mut self,
        ctx: &egui::Context,
        id: i64,
        text_color: bool,
        decoded: Arc<crate::media::DecodedMedia>,
    ) {
        let mut decoded = Arc::unwrap_or_clone(decoded);
        if (self.status_group_ids.contains(&id)
            || self.composer_group_ids.contains(&id)
            || self.sticker_groups.as_deref().is_some_and(|groups| groups.iter().any(|g| g.id == id))
            || self.photo_groups.as_deref().is_some_and(|groups| groups.iter().any(|g| g.id == id)))
            && !prepare_group_icon(&mut decoded)
        {
            return;
        }
        let content = crate::ui::media_content(ctx, decoded, id, 0);
        if let Some(content) = content {
            self.thumb_bytes += content.byte_size();
            if let Some((old, _)) = self.thumbs.insert(id, (content, text_color)) {
                self.thumb_bytes -= old.byte_size();
            }
            self.thumb_order.retain(|existing| *existing != id);
            self.thumb_order.push_back(id);
            self.trim_previews();
        }
    }

    pub(in crate::ui) fn mark_inline_grid_visible(&mut self) {
        self.drawing_inline_grid = true;
    }

    fn trim_previews(&mut self) {
        let open = self.showing || self.pack_open || self.topic_picker_visible
            || self.inline_grid_visible || self.drawing_inline_grid
            || self.reaction_picker_visible || self.avatar_picker_visible || self.status_picker_visible;
        let limit = if open { OPEN_THUMBNAIL_BYTES } else { CLOSED_THUMBNAIL_BYTES };
        while self.thumb_bytes > limit || self.thumbs.len() > THUMBNAIL_LIMIT {
            let unused = self.thumb_order.iter().position(|id| {
                !self.visible_inline.contains(id) && !(open && self.visible_tiles.contains(id))
            });
            if unused.is_none() && self.thumb_bytes > limit && open
                && let Some((media,_))=self.thumbs.iter_mut()
                    .filter(|(id,(content,_))|self.visible_tiles.contains(id) && content.frames.len()>1)
                    .map(|(_,v)|v)
                    .max_by_key(|(content,_)|content.bytes)
            {
                self.thumb_bytes-=media.reduce_preview_frames();
                continue;
            }
            let unused=unused.or_else(||self.thumb_order.iter().position(|id|!self.visible_inline.contains(id)));
            let old = match unused {
                Some(index) => self.thumb_order.remove(index),
                None => self.thumb_order.pop_back(),
            };
            let Some(old) = old else {
                break;
            };
            if let Some((content, _)) = self.thumbs.remove(&old) {
                self.thumb_bytes -= content.byte_size();
            }
            if unused.is_none() {
                self.inline_over_budget.insert(old);
            }
        }
    }
    pub(crate) fn items(&self, shelf: Shelf) -> Option<&[Item]> {
        self.pages.get(&shelf).map(Vec::as_slice)
    }

    pub(crate) fn document(&self,id:i64)->Option<&Item>{
        self.pages.values().flat_map(|items|items.iter()).find(|i|i.doc.id()==id)
    }
    pub(crate) fn editor_sets(&self) -> &[Set] { &self.sets }

    pub(crate) fn request_editor_sticker(&mut self, item: &Item) {
        let id = item.doc.id();
        self.editor_sticker = Some((id, None));
        if self.fetching.insert(id) {
            self.commands.push(Command::StickerThumb(item.clone()));
        }
    }

    pub(crate) fn avatar_artwork(&self, ctx: &egui::Context, id: i64, decoded: crate::media::DecodedMedia)
        -> Result<(Arc<image::RgbaImage>, Option<MediaContent>), String>
    {
        let image = decoded.frames.first().cloned().ok_or_else(|| "Не удалось открыть стикер".to_owned())?;
        let animation = if !self.upload_markup_video && decoded.frames.len() > 1 {
            crate::ui::media_content(ctx, decoded, id, 0)
        } else { None };
        Ok((Arc::new(image), animation))
    }

    pub(crate) fn menu_artwork(&self, id: i64) -> Option<MediaContent> {
        if self.fetching.contains(&id) { return None; }
        let (content, _) = self.thumbs.get(&id)?;
        Some(MediaContent { started: Instant::now(), ..content.clone() })
    }

    pub(crate) fn animate_avatar(&self) -> bool {
        !self.upload_markup_video
    }

    pub(crate) fn take_editor_sticker(&mut self) -> Option<Result<Arc<image::RgbaImage>, String>> {
        let result = self.editor_sticker.as_mut()?.1.take()?;
        self.editor_sticker = None;
        Some(result)
    }

    pub(crate) fn close_editor_sticker(&mut self) { self.editor_sticker = None; }

    /// With the emoji strip and sticker grid open together, keep room for
    /// one metadata request from each until either list has been fetched.
    pub(super) fn request_suggestion_set(&mut self, sets: impl Iterator<Item = Shelf> + Clone) {
        if self.requests.len() >= 2 || sets.clone().any(|s| self.requests.contains(&s)) { return; }
        for s in sets {
            self.request(s);
            if self.requests.contains(&s) { break; }
        }
    }

    // Only the cover is normally fetched for an offscreen installed set.
    // For local emoji search we need the document metadata, not its artwork.
    pub(in crate::ui) fn request_search_sets(&mut self, sets: impl Iterator<Item = Shelf>) {
        for shelf in sets {
            if self.requests.len() >= 2 {
                break;
            }
            self.request(shelf);
        }
    }

    pub(crate) fn request(&mut self, s: Shelf) {
        if self.errors.contains_key(&s)
            || self.pages.contains_key(&s)
            || (s == Shelf::Installed && self.installed)
            || (s == Shelf::StickerGroups && self.sticker_groups.is_some())
            || (s == Shelf::PhotoGroups && self.photo_groups.is_some())
            || (s == Shelf::FeaturedEmoji && self.featured_emoji.is_some())
        {
            return;
        }
        if self.requests.insert(s) {
            self.commands.push(Command::StickerShelf(s));
        }
    }
    pub(crate) fn paint_preview(
        &mut self, ui: &egui::Ui, item: &Item, rect: Rect, animate: bool, tint: Color32,
    ) -> bool {
        self.paint_tile(ui, item, rect, animate, tint, 0)
    }

    fn paint_tile(
        &mut self, ui: &egui::Ui, item: &Item, rect: Rect, animate: bool, tint: Color32, radius: u8,
    ) -> bool {
        if ui.is_rect_visible(rect) {
            self.drawing_tiles.insert(item.doc.id());
        }
        // UserpicBuilder pauses the grid. Its selected preview runs independently.
        if self.avatar_picker_visible {
            let id = item.doc.id();
            if let Some((media, _)) = self.thumbs.get(&id) {
                if !self.fetching.contains(&id)
                    && self.avatar_posters.get(&id).is_none_or(|poster| poster.id() != media.frames[0].id())
                {
                    if self.avatar_posters.len() >= THUMBNAIL_LIMIT {
                        self.avatar_posters.retain(|key, _| self.thumbs.contains_key(key));
                    }
                    self.avatar_posters.insert(id, media.frames[0].clone());
                }
            } else if let Some(frame) = self.avatar_posters.get(&id) {
                paint_fitted_frame(ui, frame, frame.size_vec2(), rect, tint, radius);
                return true;
            }
        }
        let animate = animate && !self.avatar_picker_visible;
        if let Some((content, _)) = self.thumbs.get(&item.doc.id()) {
            paint_preview_frame(ui, content, rect, animate, true, tint, radius);
            return true;
        }
        self.request_preview(item);
        false
    }

    pub(crate) fn request_preview(&mut self, item: &Item) {
        let id = item.doc.id();
        if self.can_request_preview(item) && self.fetching.insert(id) {
            self.commands.push(Command::StickerThumb(item.clone()));
        }
    }

    pub(crate) fn can_request_preview(&self, item: &Item) -> bool {
        let id = item.doc.id();
        !self.thumbs.contains_key(&id) && !self.missing.contains(&id)
            && self.fetching.len() < PANEL_PREVIEW_REQUESTS && !self.fetching.contains(&id)
    }

    // Editors and overlays paint before the frame-wide visibility pass. A
    // second snapshot here would drop their visible ids when history paints.
    pub(in crate::ui) fn include_dialog_emoji(&mut self, ids: impl IntoIterator<Item = i64>) {
        self.dialog_inline.extend(ids);
    }
    pub(crate) fn update_inline_previews(&mut self, ctx: &egui::Context, mut ids: Vec<i64>) {
        if !self.dialog_inline.is_empty() {
            ids.splice(0..0, self.dialog_inline.drain(..));
        }
        let visible = ids.iter().copied().collect();
        if self.visible_inline != visible {
            self.visible_inline = visible;
            self.inline_over_budget.clear();
        }
        let now = Instant::now();
        self.inline_retry.retain(|id, until| {
            if *until <= now {
                self.missing.remove(id);
                false
            } else {
                if self.visible_tiles.contains(id) || self.drawing_tiles.contains(id) {
                    ctx.request_repaint_after(*until - now);
                }
                true
            }
        });
        let available = INLINE_PREVIEW_REQUESTS.saturating_sub(self.fetching.len());
        let ids = ids.into_iter()
            .filter(|id| {
                if let Some(until) = self.inline_retry.get(id) {
                    ctx.request_repaint_after(until.saturating_duration_since(now));
                    return false;
                }
                !self.thumbs.contains_key(id)
                    && !self.inline_over_budget.contains(id)
                    && self.fetching.insert(*id)
            })
            .take(available)
            .collect::<Vec<_>>();
        if !ids.is_empty() {
            self.commands.push(Command::CustomEmojiThumbs(ids));
        }
    }

    pub(crate) fn preview_failed(&self, id: i64) -> bool {
        self.missing.contains(&id)
    }

    pub(crate) fn has_preview(&self, id: i64) -> bool {
        self.thumbs.contains_key(&id)
    }

    pub(crate) fn background_frame(&self, id: i64) -> Option<&egui::TextureHandle> {
        self.thumbs.get(&id)?.0.frames.first()
    }

    pub(crate) fn paint_inline_preview(
        &self, ui: &egui::Ui, id: i64, rect: Rect, animate: bool, text_color: Color32,
    ) {
        if let Some((content, colored)) = self.thumbs.get(&id) {
            let tint = if *colored { text_color } else { Color32::WHITE };
            paint_preview_frame(ui, content, rect, animate, true, tint, 0);
        }
    }

    // MessageView and PeerBadge each limit their animated emoji to twelve loops.
    pub(crate) fn paint_dialog_emoji(
        &self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        key: egui::Id,
        id: i64,
        rect: Rect,
        ink: Color32,
        animate: bool,
    ) {
        let Some((content, colored)) = self.thumbs.get(&id) else {
            return;
        };
        let tint = if *colored { ink } else { Color32::WHITE };
        let timer = key.with(id);
        let started = ui
            .ctx()
            .data_mut(|d| *d.get_temp_mut_or_insert_with(timer, Instant::now));
        let elapsed = started.max(content.started).elapsed();
        let running = animate && elapsed < content.duration.saturating_mul(12);
        let (frame, delay) = content.frame_at(elapsed, running, true);
        let size = egui::vec2(content.width as f32, content.height as f32);
        let scale = (rect.width() / size.x).min(rect.height() / size.y);
        painter.image(
            frame.id(),
            Rect::from_center_size(rect.center(), size * scale),
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            tint,
        );
        if let Some(after) = delay {
            ui.ctx().request_repaint_after(after);
        }
    }

    // GroupsStrip uses LimitedLoopsEmoji(1, stopAtLastFrame = true).
    // Several Telegram category animations start fully transparent.
    pub(super) fn paint_photo_group(&mut self, ui: &egui::Ui, item: &Item, rect: Rect, tint: Color32) -> bool {
        self.drawing_tiles.insert(item.doc.id());
        let Some((content, _)) = self.thumbs.get(&item.doc.id()) else {
            self.request_preview(item);
            return false;
        };
        let animate = crate::ui::power::effective(ui.ctx()).panel_stickers;
        let start = self.avatar_started.unwrap_or(content.started).max(content.started);
        let (frame, delay) = photo_group_frame(content, animate, start.elapsed());
        ui.painter().image(frame.id(), rect, Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)), tint);
        if let Some(after) = delay {
            ui.ctx().request_repaint_after(after);
        }
        true
    }

    pub(crate) fn paint_loaded_preview(
        &self, ui: &egui::Ui, item: &Item, rect: Rect, animate: bool,
        loop_animation: bool, tint: Color32,
    ) -> bool {
        let Some((content, _)) = self.thumbs.get(&item.doc.id()) else {
            return false;
        };
        paint_preview_frame(ui, content, rect, animate, loop_animation, tint, 0);
        true
    }

}

// A transparent tail is not a usable stop frame. Keep the original timeline
// up to the final visible frame and hold it through the end of the cycle.
fn prepare_group_icon(media: &mut crate::media::DecodedMedia) -> bool {
    let Some(last) = media.frames.iter().rposition(|frame|
        frame.pixels().any(|pixel| pixel[3] != 0)
    ) else {
        return false;
    };
    if media.deadlines.len() != media.frames.len() {
        return false;
    }
    media.frames.truncate(last + 1);
    media.deadlines.truncate(last + 1);
    media.deadlines[last] = media.duration;
    true
}

fn photo_group_frame(content: &MediaContent, animate: bool, elapsed: Duration) -> (&egui::TextureHandle, Option<Duration>) {
    let (frame, delay) = content.frame_at(elapsed, animate, false);
    if delay.is_some() {
        (frame, delay)
    } else {
        (content.frames.last().unwrap_or(frame), None)
    }
}

fn paint_preview_frame(
    ui: &egui::Ui, content: &MediaContent, rect: Rect, animate: bool,
    loop_animation: bool, tint: Color32, radius: u8,
) {
    let (frame, delay) = content.frame_with_loop(animate, loop_animation);
    let size = egui::vec2(content.width as f32, content.height as f32);
    paint_fitted_frame(ui, frame, size, rect, tint, radius);
    if let Some(after) = delay {
        ui.ctx().request_repaint_after(after);
    }
}

fn paint_fitted_frame(
    ui: &egui::Ui, frame: &egui::TextureHandle, size: egui::Vec2, rect: Rect, tint: Color32, radius: u8,
) {
    let target = Rect::from_center_size(
        rect.center(),
        size * (rect.width() / size.x).min(rect.height() / size.y),
    );
    let uv = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
    if radius == 0 {
        ui.painter().image(frame.id(), target, uv, tint);
    } else {
        ui.painter().add(egui::epaint::RectShape::filled(target, radius, tint)
            .with_texture(frame.id(), uv));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_tl_types as tl;

    #[test]
    fn recents_exclude_favorites_and_repeats_before_applying_the_limit() {
        let indices = recent_indices([7, 7, 3].into_iter().chain(1..=30), [3, 5].into_iter());
        assert_eq!(&indices[..5], &[0, 3, 4, 6, 8]);
        assert_eq!(visible_recent(&indices, false).len(), 20);
        assert_eq!(visible_recent(&indices, true).len(), 28);
        assert!(visible_recent(&[], false).is_empty());
    }

    #[test]
    fn closing_the_picker_keeps_emoji_visible_in_messages() {
        let ctx = egui::Context::default();
        let mut gallery = Library::default();
        gallery.reopened();
        let texture = ctx.load_texture(
            "test-inline-emoji",
            egui::ColorImage::filled([1, 1], Color32::WHITE),
            Default::default(),
        );
        for id in 1..=2 {
            let content = MediaContent {
                backdrop: None,
                frames: vec![texture.clone()],
                deadlines: Vec::new(),
                duration: Duration::ZERO,
                width: 1,
                height: 1,
                started: Instant::now(),
                bytes: CLOSED_THUMBNAIL_BYTES,
            };
            gallery.thumb_bytes += content.byte_size();
            gallery.thumbs.insert(id, (content, false));
            gallery.thumb_order.push_back(id);
        }
        // A settings field can be visible over a chat with no inline emoji.
        gallery.include_dialog_emoji([1]);
        gallery.update_inline_previews(&ctx, vec![]);
        gallery.closed();
        assert!(gallery.has_preview(1));
        assert!(!gallery.has_preview(2));
        assert!(gallery.commands.is_empty());
    }

    #[test]
    fn field_suggestions_keep_visible_tiles_until_the_last_window_dismisses_them() {
        let ctx = egui::Context::default();
        let mut gallery = Library::default();
        let texture = ctx.load_texture(
            "suggestion",
            egui::ColorImage::filled([1, 1], Color32::WHITE),
            Default::default(),
        );
        let ids = [301, 302, 303];
        let bytes = CLOSED_THUMBNAIL_BYTES / 2;
        for id in ids {
            let content = MediaContent {
                backdrop: None,
                frames: vec![texture.clone()],
                deadlines: vec![],
                duration: Duration::ZERO,
                width: 1,
                height: 1,
                started: Instant::now(),
                bytes,
            };
            gallery.thumb_bytes += bytes;
            gallery.thumbs.insert(id, (content, false));
            gallery.thumb_order.push_back(id);
        }
        // The main picker is closed. Drawing a second chat with no suggestions
        // must not cancel the hints painted by the first chat in this frame.
        for _ in 0..3 {
            let mut out = ctx.run_ui(Default::default(), |ui| {
                gallery.mark_inline_grid_visible();
                for id in ids {
                    let item = crate::telegram::stickers::test_item(id);
                    let rect = Rect::from_center_size(ui.max_rect().center(), Vec2::splat(24.));
                    assert!(gallery.paint_grid_preview(ui, &item, rect, false, Color32::WHITE, 0));
                }
                gallery.closed();
                gallery.end_preview_frame();
                gallery.trim_previews();
            });
            out.textures_delta.clear();
            assert_eq!(gallery.visible_tiles.len(), ids.len());
            assert!(gallery.commands.is_empty());
            assert_eq!(gallery.thumb_bytes, bytes * ids.len());
        }
        gallery.end_preview_frame();
        assert!(gallery.thumb_bytes <= CLOSED_THUMBNAIL_BYTES);
        assert!(gallery.visible_tiles.is_empty());
    }

    #[test]
    fn live_gallery_retains_tiles_with_original_playback_duration_under_pressure(){
        let ctx=egui::Context::default();
        let mut gallery=Library::default();
        gallery.pack_visible(true);
        let tex=ctx.load_texture("preview",egui::ColorImage::filled([1,1],Color32::WHITE),Default::default());
        for id in [45,46]{
            let media=MediaContent{
                backdrop: None,
                frames:vec![tex.clone();5],
                deadlines:(1..=5).map(Duration::from_millis).collect(),
                duration:Duration::from_millis(5),
                width:1,height:1,started:Instant::now(),bytes:OPEN_THUMBNAIL_BYTES/2+128,
            };
            gallery.thumb_bytes+=media.bytes;
            gallery.thumbs.insert(id,(media,false));
            gallery.thumb_order.push_back(id);
            gallery.drawing_tiles.insert(id);
        }
        gallery.end_preview_frame();
        gallery.trim_previews();
        assert!(gallery.thumb_bytes<=OPEN_THUMBNAIL_BYTES);
        assert_eq!(gallery.thumbs.len(),2);
        let shortened=gallery.thumbs.values_mut().find(|(m,_)|m.frames.len()==3).unwrap();
        assert_eq!(shortened.0.deadlines,[2,4,5].map(Duration::from_millis));
        assert_eq!(shortened.0.duration,Duration::from_millis(5));
        shortened.0.reduce_preview_frames();
        shortened.0.reduce_preview_frames();
        assert_eq!(shortened.0.deadlines,[Duration::from_millis(5)]);
        assert_eq!(shortened.0.frames.len(),1);
        for id in [45,46]{
            gallery.request_preview(&crate::telegram::stickers::test_item(id));
        }
        assert!(gallery.commands.is_empty());
        gallery.pack_visible(false);
        assert!(gallery.thumb_bytes<=CLOSED_THUMBNAIL_BYTES);
    }

    #[test]
    fn background_grid_retains_visible_rows_then_releases_the_open_budget() {
        let ctx = egui::Context::default();
        let mut library = Library::default();
        let icons = (1..=56).map(crate::telegram::stickers::test_item).collect::<Vec<_>>();
        let tex = ctx.load_texture("status", egui::ColorImage::filled([1,1],Color32::WHITE), Default::default());
        let mut out = ctx.run_ui(Default::default(), |ui| {
            library.mark_inline_grid_visible();
            for (i,item) in icons.iter().enumerate() {
                let pos = egui::pos2(20.+37.*(i%9) as f32, 20.+35.*(i/9) as f32);
                let rect = Rect::from_min_size(pos,Vec2::splat(27.));
                library.paint_status(ui,item,rect,false,Color32::WHITE);
            }
            library.end_preview_frame();
        });
        out.textures_delta.clear();
        for item in &icons {
            let id=item.doc.id();
            let content=MediaContent{
                backdrop: None,
                frames:vec![tex.clone()], deadlines:vec![],duration:Duration::ZERO,
                width:1,height:1,started:Instant::now(),bytes:512*1024,
            };
            library.thumb_bytes+=content.bytes;
            library.thumbs.insert(id,(content,true));
            library.thumb_order.push_back(id);
            library.trim_previews();
        }
        assert!(library.thumb_bytes > CLOSED_THUMBNAIL_BYTES);
        assert!(icons.iter().all(|i|library.visible_tiles.contains(&i.doc.id()) && library.has_preview(i.doc.id())));
        library.end_preview_frame();
        assert!(library.thumb_bytes <= CLOSED_THUMBNAIL_BYTES);
    }

    #[test]
    fn failed_visible_preview_is_retried_after_backoff_without_reopening_picker() {
        let ctx=egui::Context::default();
        let mut library=Library::default();
        let item = crate::telegram::stickers::test_item(45);
        library.request_preview(&item);
        library.preview(&ctx,45,true,Err("timeout".into()));
        library.drawing_tiles.insert(45);
        library.update_inline_previews(&ctx,vec![]);
        assert!(!library.can_request_preview(&item));
        library.inline_retry.insert(45,Instant::now()-Duration::from_millis(1));
        library.update_inline_previews(&ctx,vec![]);
        library.request_preview(&item);
        library.request_preview(&item);
        assert_eq!(library.commands.len(),2);
    }

    #[test]
    fn colored_status_is_not_tinted_and_keeps_its_poster_during_reload() {
        let ctx = egui::Context::default();
        let mut gallery = Library::default();
        let item = crate::telegram::stickers::test_item(1234);
        let texture = ctx.load_texture("full-color-status", egui::ColorImage::filled([1, 1], Color32::RED), Default::default());
        let content = MediaContent {
            backdrop: None,
            frames: vec![texture.clone()], deadlines: vec![], duration: Duration::ZERO,
            width: 1, height: 1, started: Instant::now(), bytes: CLOSED_THUMBNAIL_BYTES + 1,
        };
        gallery.thumb_bytes = content.bytes;
        gallery.thumbs.insert(1234, (content, false));
        gallery.thumb_order.push_back(1234);
        gallery.status_picker_visible(true);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let r = Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(27.));
            assert!(gallery.paint_status(ui, &item, r, true, Color32::BLUE));
            gallery.status_picker_visible(false);
            assert_eq!(gallery.thumb_bytes, 0);
            gallery.status_picker_visible(true);
            assert!(gallery.paint_status(ui, &item, r, true, Color32::BLUE));
            assert!(gallery.paint_status(ui, &item, r, true, Color32::BLUE));
        });
        let meshes: Vec<_> = output.shapes.iter().filter_map(|clip| match &clip.shape {
            egui::Shape::Mesh(m) if m.texture_id == texture.id() => Some(m),
            _ => None,
        }).collect();
        assert_eq!(meshes.len(), 3);
        assert!(meshes.iter().all(|mesh| mesh.vertices.iter().all(|v| v.color == Color32::WHITE)));
        output.textures_delta.clear();
        assert!(matches!(gallery.commands.as_slice(), [Command::StickerThumb(_)]));
    }

    #[test]
    fn avatar_grid_keeps_visible_thumbnails_until_the_editor_closes() {
        let ctx = egui::Context::default();
        let mut gallery = Library::default();
        gallery.avatar_picker_visible(true);
        gallery.avatar_picker_visible(true);
        assert!(matches!(gallery.commands.as_slice(), [Command::StickerShelf(Shelf::PhotoGroups)]));
        let texture = ctx.load_texture("avatar-grid", egui::ColorImage::filled([1, 1], Color32::WHITE), Default::default());
        for id in [1, 2] {
            let content = MediaContent {
                backdrop: None,
                frames: vec![texture.clone()], deadlines: vec![], duration: Duration::ZERO,
                width: 1, height: 1, started: Instant::now(), bytes: CLOSED_THUMBNAIL_BYTES,
            };
            gallery.thumb_bytes += content.byte_size();
            gallery.thumbs.insert(id, (content, false));
            gallery.thumb_order.push_back(id);
            gallery.trim_previews();
        }
        assert!(gallery.has_preview(1) && gallery.has_preview(2));
        let item = crate::telegram::stickers::test_item(1);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let rect = Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::splat(24.));
            assert!(gallery.paint_preview(ui, &item, rect, false, Color32::WHITE));
            for id in 3..=(OPEN_THUMBNAIL_BYTES / CLOSED_THUMBNAIL_BYTES + 1) as i64 {
                let content = gallery.thumbs[&2].clone();
                gallery.thumb_bytes += content.0.byte_size();
                gallery.thumbs.insert(id, content);
                gallery.thumb_order.push_back(id);
            }
            gallery.trim_previews();
            assert!(!gallery.has_preview(1));
            assert!(gallery.paint_preview(ui, &item, rect, false, Color32::WHITE));
        });
        output.textures_delta.clear();
        assert_eq!(gallery.commands.len(), 1);
        gallery.avatar_picker_visible(false);
        assert!(gallery.avatar_posters.is_empty());
        assert_eq!(gallery.thumb_bytes, CLOSED_THUMBNAIL_BYTES);
    }

    #[test]
    fn emoji_and_sticker_suggestions_share_two_fetches() {
        let mut media = Library::default();
        let emoji = [Shelf::Set(1,0), Shelf::Set(2,0)];
        let grid = [Shelf::Set(3,0), Shelf::Set(4,0), Shelf::Set(5,0)];
        for _ in 0..2 {
            media.request_suggestion_set(emoji.into_iter());
            media.request_search_sets(grid.into_iter());
        }
        assert_eq!(media.commands.len(), 2);
        assert!(media.requests.contains(&emoji[0]) && media.requests.contains(&grid[0]));
        media.page(grid[0],Ok(Page::Items(vec![])));
        media.request_suggestion_set(emoji.into_iter());
        media.request_search_sets(grid.into_iter());
        assert!(media.requests.contains(&grid[1]));
        media.page(emoji[0],Ok(Page::Items(vec![])));
        media.request_suggestion_set(emoji.into_iter());
        media.request_search_sets(grid.into_iter());
        assert!(media.requests.contains(&emoji[1]));
        assert_eq!(media.requests.len(), 2);
    }

    #[test]
    fn avatar_search_uses_offscreen_sets_without_queueing_duplicate_downloads() {
        let mut media = Library::default();
        let sets = [Shelf::Set(1, 0), Shelf::Set(2, 0), Shelf::Set(3, 0)];
        media.request_search_sets(sets.into_iter());
        media.request_search_sets(sets.into_iter());
        assert_eq!(media.commands.len(), 2);
        media.page(sets[0], Ok(Page::Items(vec![])));
        media.request_search_sets(sets.into_iter());
        assert_eq!(media.commands.len(), 3);
        assert!(matches!(media.commands[2], Command::StickerShelf(Shelf::Set(3, 0))));
        media.page(sets[1], Err("offline".into()));
        media.request_search_sets(sets.into_iter());
        assert_eq!(media.commands.len(), 3);
    }

    #[test]
    fn search_group_holds_its_last_visible_frame_without_replacing_a_good_thumbnail() {
        let blank = image::RgbaImage::new(2, 2);
        let visible = image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 255, 255, 255]));
        let mut media = crate::media::DecodedMedia {
            frames: vec![blank.clone(), visible.clone(), blank.clone()],
            width: 2, height: 2,
            deadlines: [10, 20, 30].map(Duration::from_millis).into(),
            duration: Duration::from_millis(30),
        };
        assert!(prepare_group_icon(&mut media));
        assert_eq!(media.frames, [blank.clone(), visible]);
        assert_eq!(media.deadlines, [Duration::from_millis(10), media.duration]);
        media.frames[1] = blank;
        assert!(!prepare_group_icon(&mut media));
    }

    #[test]
    fn avatar_animation_has_an_independent_clock_and_saves_the_first_frame() {
        let ctx = egui::Context::default();
        let mut gallery = Library::default();
        let mut load = |markup| {
            gallery.page(Shelf::GroupPhoto, Ok(Page::GroupPhoto {
                items: vec![], upload_markup_video: markup,
            }));
            let frames = [17, 34].map(|r| image::RgbaImage::from_pixel(2, 2, image::Rgba([r, 0, 0, 255])));
            gallery.avatar_artwork(&ctx, 25, crate::media::DecodedMedia {
                frames: frames.into(), width: 2, height: 2,
                deadlines: vec![Duration::from_secs(1), Duration::from_secs(2)],
                duration: Duration::from_secs(2),
            }).unwrap()
        };
        let (poster, animation) = load(false);
        assert_eq!(poster.get_pixel(0, 0).0[0], 17);
        let mut animation = animation.unwrap();
        animation.started = Instant::now() - Duration::from_millis(1200);
        assert_eq!(animation.frame_with_loop(true, false).0.id(), animation.frames[1].id());
        animation.started = Instant::now() - Duration::from_secs(3);
        let (frame, wakeup) = animation.frame_with_loop(true, false);
        assert_eq!(frame.id(), animation.frames[0].id());
        assert!(wakeup.is_none());
        for animate in [false, true] {
            let (icon, wakeup) = photo_group_frame(&animation, animate, animation.started.elapsed());
            assert_eq!(icon.id(), animation.frames[1].id());
            assert!(wakeup.is_none());
        }
        let (icon, wakeup) = photo_group_frame(&animation, true, Duration::ZERO);
        assert_eq!(icon.id(), animation.frames[0].id());
        assert!(wakeup.is_some());
        assert!(load(true).1.is_none());
    }

    #[test]
    fn selecting_saved_gif_preserves_telegram_document_reference() {
        let ctx = egui::Context::default();
        crate::ui::theme::install_theme(&ctx);
        let mut gallery = Library::default();
        let doc = tl::types::Document {
            id: 57,
            access_hash: 1234,
            file_reference: vec![1, 5, 9],
            date: 0,
            mime_type: "video/mp4".into(),
            size: 400,
            thumbs: None,
            video_thumbs: None,
            dc_id: 2,
            attributes: vec![],
        };
        let frame = |gallery: &mut Library, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    gallery.show(
                        ui,
                        Tab::Gifs,
                        8,
                        Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320., 380.)),
                        &Default::default(),&[],false,true,
                    );
                },
            );
            output.textures_delta.clear();
        };
        frame(&mut gallery, vec![]);
        assert!(matches!(
            gallery.commands.as_slice(),
            [Command::StickerShelf(Shelf::Gifs)]
        ));
        gallery.commands.clear();
        gallery.page(
            Shelf::Gifs,
            Ok(Page::Items(vec![Item::from_raw(doc.into()).unwrap()])),
        );
        frame(&mut gallery, vec![]);
        frame(&mut gallery, vec![]);
        assert!(matches!(
            gallery.commands.as_slice(),
            [Command::StickerThumb(_)]
        ));
        let pos = ctx
            .read_response(egui::Id::unique((
                "selector-document",
                8_i64,
                Shelf::Gifs,
                57_i64,
            )))
            .unwrap()
            .rect
            .center();
        for pressed in [true, false] {
            frame(
                &mut gallery,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        let input = gallery.picked.unwrap().doc.to_raw_input_document();
        let tl::enums::InputDocument::Document(reference) = input else {
            panic!("missing document reference")
        };
        assert_eq!(
            (
                reference.id,
                reference.access_hash,
                reference.file_reference
            ),
            (57, 1234, vec![1, 5, 9])
        );
    }
}
