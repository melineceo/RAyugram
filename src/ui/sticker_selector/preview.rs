//! Single held sticker, shared between StickerSetBox and both selectors.
//! Keep the grid-sized frame until the original has been decoded. A separate
//! receiver is intentional: closing a preview must release that job and its
//! full-size animation without invalidating any other panel's thumbnails.
use super::*;
use super::super::emoji;
use crate::telegram::stickers::packs::Reference;
use tokio::sync::oneshot;

const MAX:f32=224.;
const SPACING:f32=5.;
const LIMIT:usize=10;

pub(in crate::ui::emoji_panel) struct Full{
    id:i64,
    pending:Option<oneshot::Receiver<Result<crate::media::DecodedMedia,String>>>,
    media:Option<MediaContent>,
    labels:Vec<u32>,
    visible:bool,
}
impl Library{
    fn preview_labels(&self,item:&Item)->Vec<u32>{
        let mut labels=Vec::new();
        if let Some(Reference::Id(key))=Reference::from_item(item)
            && let Some(index)=self.emoji_index.get(&key.shelf()){
            for (label,docs) in &index.labels{
                if let Some(hit)=emoji::find(label) && docs.contains(&item.doc.id()) && !labels.contains(&hit.index){
                    labels.push(hit.index);
                    if labels.len()==LIMIT{break;}
                }
            }
        }
        if labels.is_empty() && let Some(hit)=emoji::find(&item.emoji){labels.push(hit.index);}
        labels
    }

    pub(in crate::ui::emoji_panel) fn enlarge(&mut self, root: &egui::Ui, item: &Item) {
        let screen = root.ctx().content_rect();
        let painter = root
            .ctx()
            .layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::unique("sticker-preview"),
            ))
            .with_clip_rect(screen);
        painter.rect_filled(screen, 0., palette_color("stickerPreviewBg"));
        let mut slot = self.full.take();
        self.draw_full(&painter, screen, item, &mut slot);
        self.full = slot;
    }

    // Held stickers and a pinned reaction use the same decoder and layout.
    // Each window owns its pinned slot so it can cancel just its own request.
    pub(in crate::ui::emoji_panel) fn draw_full(
        &mut self,
        ui: &egui::Painter,
        screen: Rect,
        item: &Item,
        slot: &mut Option<Full>,
    ) -> bool {
        let id = item.doc.id();
        let side = (if item.premium_sticker() {
            MAX / 1.25
        } else {
            MAX
        })
        .min(screen.width())
        .min(screen.height());
        let preview = self.load_into(ui.ctx(), item, side, slot);
        let tint = if item.uses_text_color() {
            palette_color("windowFg")
        } else {
            Color32::WHITE
        };
        let area = Rect::from_center_size(screen.center(), Vec2::splat(side));
        let mut h = side;
        if let Some(content) = preview
            .media
            .as_ref()
            .or_else(|| self.thumbs.get(&id).map(|p| &p.0))
        {
            let size = egui::vec2(content.width as f32, content.height as f32);
            let (frame, next) = content.current_frame();
            let fitted = size * (side / size.max_elem().max(1.));
            h = fitted.y;
            ui.image(
                frame.id(),
                Rect::from_center_size(area.center(), fitted),
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                tint,
            );
            if let Some(delay) = next {
                ui.ctx().request_repaint_after(delay);
            }
        } else if preview.pending.is_none() {
            return false;
        }
        let step = emoji::EMOJI_SIZE_LARGE + SPACING;
        let n = preview.labels.len();
        let y = area.center().y - h * 0.5 - 1.5 * emoji::EMOJI_SIZE_LARGE;
        for (i, &index) in preview.labels.iter().enumerate() {
            let x = area.center().x + (i as f32 + 0.5 - n as f32 * 0.5) * step;
            emoji::paint_large_emoji(
                ui,
                index,
                Rect::from_center_size(egui::pos2(x, y), Vec2::splat(emoji::EMOJI_SIZE_LARGE)),
            );
        }
        true
    }

    fn load_full(&mut self, root: &egui::Ui, item: &Item, side: f32) {
        let mut slot = self.full.take();
        self.load_into(root.ctx(), item, side, &mut slot);
        self.full = slot;
    }

    fn load_into<'a>(
        &mut self,
        ctx: &egui::Context,
        item: &Item,
        side: f32,
        slot: &'a mut Option<Full>,
    ) -> &'a Full {
        let id = item.doc.id();
        if slot.as_ref().is_none_or(|f| f.id != id) {
            let (reply, receiver) = oneshot::channel();
            self.commands.push(Command::AvatarSticker {
                item: item.clone(),
                side: (side * ctx.pixels_per_point()).round().clamp(1., 320.) as u32,
                reply,
            });
            *slot = Some(Full {
                id,
                pending: Some(receiver),
                media: None,
                labels: self.preview_labels(item),
                visible: true,
            });
        }
        let preview = slot.as_mut().unwrap();
        preview.visible = true;
        if let Some(receiver) = &mut preview.pending {
            match receiver.try_recv() {
                Ok(result) => {
                    preview.pending = None;
                    preview.media = result
                        .ok()
                        .and_then(|decoded| crate::ui::assets::media_content(ctx, decoded, id, 0));
                }
                Err(oneshot::error::TryRecvError::Closed) => preview.pending = None,
                Err(oneshot::error::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(80))
                }
            }
        }
        preview
    }

    /// HistoryView::SetupPreviewMenu hides the emoji labels and lets its
    /// caller place the original above a menu instead of centring an overlay.
    pub(in crate::ui) fn paint_poll_preview(&mut self,ui:&egui::Ui,item:&Item,r:Rect,animate:bool) {
        self.load_full(ui,item,r.width().max(r.height()));
        let tint=if item.uses_text_color(){palette_color("windowFg")}else{Color32::WHITE};
        if let Some(content)=self.full.as_ref().and_then(|p|p.media.as_ref()){
            paint_preview_frame(ui,content,r,animate,true,tint,0);
        } else {
            self.paint_preview(ui,item,r,false,tint);
        }
    }

    pub(in crate::ui) fn end_preview_frame(&mut self){
        std::mem::swap(&mut self.visible_tiles,&mut self.drawing_tiles);
        self.drawing_tiles.clear();
        // Commit visibility only once, after all chat panes have painted.
        let showing = std::mem::take(&mut self.drawing_inline_grid);
        if std::mem::replace(&mut self.inline_grid_visible, showing) && !showing {
            self.trim_previews();
        }
        if let Some(f)=&mut self.full && !std::mem::take(&mut f.visible){self.full=None;}
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn drag_cancels_previous_full_size_load_release_drops_last(){
        let ctx=egui::Context::default();
        let mut lib=Library::default();
        let frame=|lib:&mut Library,id:i64|{
            let mut output=ctx.run_ui(Default::default(),|ui|{
                if id!=0{
                    let mut item=crate::telegram::stickers::test_item(id);
                    item.emoji="🥰".into();
                    lib.enlarge(ui,&item);
                }
                lib.end_preview_frame();
            });
            output.textures_delta.clear();
        };
        frame(&mut lib,12);
        let Command::AvatarSticker{side,reply,..}=lib.commands.pop().unwrap() else{panic!()};
        assert_eq!(side,224);
        assert_eq!(lib.full.as_ref().unwrap().labels.len(),1);
        frame(&mut lib,12);
        assert!(lib.commands.is_empty()&&!reply.is_closed());
        frame(&mut lib,13);
        assert!(reply.is_closed());
        let Command::AvatarSticker{reply,..}=lib.commands.pop().unwrap()else{panic!()};
        frame(&mut lib,0);
        assert!(reply.is_closed()&&lib.full.is_none());
    }
}
