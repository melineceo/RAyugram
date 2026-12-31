use std::time::{Duration, Instant};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
};

use eframe::egui;

use crate::{
    media::DecodedMedia,
    telegram::{
        Command,
        gif_picker::{Gif, Key, Page},
    },
    ui::MediaContent,
};

const DEBOUNCE:Duration=Duration::from_millis(400);

#[derive(Default)]
pub struct Search {
    chat: Option<i64>,
    due: Option<Instant>,
    pub(super) loading: Option<Instant>,
    query: String,
    serial: u64,
    pending: Option<(u64, String)>,
    requested_offsets: HashSet<String>,
    pub(super) gifs: Vec<Gif>,
    next: Option<String>,
    pub(super) error: Option<String>,
    pub(super) thumbs: HashMap<Key, MediaContent>,
    thumb_order: VecDeque<Key>,
    pub(super) visible_tiles: HashSet<Key>,
    fetching: HashSet<Key>,
    missing: HashSet<Key>,
    pub picked: Option<Key>,
}

impl Search {
    pub(super) fn picked_document(&mut self)->Option<Option<crate::telegram::stickers::Item>>{
        let key=self.picked.take()?;
        Some(self.gifs.iter().find(|gif|gif.key==key).and_then(|gif|gif.document.clone()))
    }
    pub fn cancel(&mut self, commands: &mut Vec<Command>) {
        if self.clear() {
            commands.push(Command::CancelGifSearch);
        }
    }

    pub fn clear(&mut self) -> bool {
        let pending = self.pending.is_some();
        let serial = self.serial;
        *self = Self {
            serial,
            ..Self::default()
        };
        pending
    }

    fn request(&mut self, chat: i64, offset: String, commands: &mut Vec<Command>) {
        if self.pending.is_some()
            || self.requested_offsets.contains(&offset)
            || self.query.is_empty()
        {
            return;
        }
        self.serial = self.serial.wrapping_add(1);
        let token = self.serial;
        self.pending = Some((token, offset.clone()));
        self.loading = Some(Instant::now());
        self.error = None;
        commands.push(Command::SearchGif {
            chat_id: chat,
            token,
            query: self.query.clone(),
            offset,
        });
    }

    pub fn receive(&mut self, token: u64, result: Result<Page, String>) {
        if self.pending.as_ref().is_none_or(|(id, _)| *id != token) {
            return;
        }
        let (_, offset) = self.pending.take().unwrap();
        self.loading = None;
        match result {
            Ok(page) => {
                self.requested_offsets.insert(offset);
                let mut seen: HashSet<_> = self
                    .gifs
                    .iter()
                    .map(|gif| gif.key.result_id.clone())
                    .collect();
                let count = self.gifs.len();
                self.gifs.extend(
                    page.gifs
                        .into_iter()
                        .filter(|gif| seen.insert(gif.key.result_id.clone())),
                );
                self.next = page.next.filter(|offset| {
                    count != self.gifs.len() && !self.requested_offsets.contains(offset)
                });
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub fn preview(
        &mut self,
        ctx: &egui::Context,
        key: Key,
        result: Result<Arc<DecodedMedia>, String>,
    ) {
        if !self.fetching.remove(&key) {
            return;
        }
        let content = result.ok().and_then(|decoded| {
            crate::ui::media_content(ctx, Arc::unwrap_or_clone(decoded), key.query_id, 0)
        });
        if let Some(content) = content {
            self.thumb_order.push_back(key.clone());
            self.thumbs.insert(key, content);
            let mut bytes: usize = self.thumbs.values().map(MediaContent::byte_size).sum();
            while bytes > 64 * 1024 * 1024 || self.thumbs.len() > 120 {
                let offscreen=self.thumb_order.iter().position(|k|!self.visible_tiles.contains(k));
                if offscreen.is_none() && bytes>64*1024*1024
                    && let Some(content)=self.thumbs.values_mut().filter(|v|v.frames.len()>1).max_by_key(|v|v.bytes){
                    bytes-=content.reduce_preview_frames();
                    continue;
                }
                let Some(old) = self.thumb_order.remove(offscreen.unwrap_or(0)) else {
                    break;
                };
                if let Some(content) = self.thumbs.remove(&old) {
                    bytes = bytes.saturating_sub(content.byte_size());
                }
            }
        } else {
            self.missing.insert(key);
        }
    }

    pub(super) fn changed(&mut self,chat:i64,query:&str,now:Instant,commands:&mut Vec<Command>)->bool{
        if self.chat==Some(chat) && self.query==query{return false;}
        self.cancel(commands);
        self.chat=Some(chat);
        self.query=query.to_owned();
        self.due=(!query.is_empty()).then_some(now+DEBOUNCE);
        true
    }

    pub(super) fn advance(&mut self,ui:&egui::Ui,now:Instant,near_end:bool,retry:bool,commands:&mut Vec<Command>){
        let Some(chat)=self.chat else{return;};
        if let Some(due)=self.due{
            if now<due{ui.ctx().request_repaint_after(due-now);}
            else{
                self.due=None;
                self.request(chat,String::new(),commands);
            }
        }else if retry{
            self.request(chat,self.next.clone().unwrap_or_default(),commands);
        }else if near_end && self.error.is_none() && let Some(next)=self.next.clone(){
            self.request(chat,next,commands);
        }
    }
    pub(super) fn empty(&self)->bool{
        !self.query.is_empty() && self.due.is_none() && self.pending.is_none()
            && self.gifs.is_empty() && self.error.is_none()
    }
    pub(super) fn thumbnail(&mut self, gif:&Gif, commands:&mut Vec<Command>){
        if self.fetching.len()<4 && !self.missing.contains(&gif.key) && self.fetching.insert(gif.key.clone()){
            commands.push(Command::GifThumbnail(gif.clone()));
        }
    }
}

#[cfg(test)]
#[test]
fn stale_query_pages_cannot_replace_active_results_or_reuse_a_cursor() {
    let mut search = Search::default();
    let mut commands = Vec::new();
    search.query = "one".into();
    search.request(5, String::new(), &mut commands);
    let first = search.pending.as_ref().unwrap().0;
    search.cancel(&mut commands);
    assert!(matches!(commands.last(), Some(Command::CancelGifSearch)));
    search.query = "two".into();
    search.request(5, String::new(), &mut commands);
    let second = search.pending.as_ref().unwrap().0;
    search.receive(first, Err("old error".into()));
    assert_eq!(search.pending.as_ref().unwrap().0, second);
    assert!(search.error.is_none());
    search.receive(
        second,
        Ok(Page {
            gifs: Vec::new(),
            next: Some("another".into()),
        }),
    );
    assert!(search.next.is_none());
    let count = commands.len();
    search.request(5, String::new(), &mut commands);
    assert_eq!(commands.len(), count);
}

#[cfg(test)]
#[test]
fn clicking_inline_tile_uses_the_result_query_pair_not_a_document_send() {
    let ctx = egui::Context::default();
    let gif = crate::telegram::gif_picker::test_gif(1994, "server-result");
    let key = gif.key.clone();
    use super::sticker_selector::{Library,Tab};
    use eframe::egui::{Rect,Pos2,Vec2};
    let mut library=Library::default();
    library.gifs.chat=Some(17);
    library.gifs.query="cat".into();
    library.gifs.gifs=vec![gif];
    library.gif_query.query="cat".into();
    let frame = |media: &mut Library, events| {
        let mut output = ctx.run_ui(
            egui::RawInput { events, ..Default::default() },
            |ui| {
                let body=Rect::from_min_size(Pos2::ZERO,Vec2::new(320.,300.));
                media.show(ui, Tab::Gifs, 17, body,&Default::default(),&[],false,true);
            },
        );
        output.textures_delta.clear();
    };
    frame(&mut library, vec![]);
    frame(&mut library, vec![]);
    let pos = ctx
        .read_response(egui::Id::unique(("inline-gif", Some(17_i64), &key)))
        .unwrap()
        .rect
        .center();
    for pressed in [true, false] {
        frame(
            &mut library,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    assert_eq!(library.gifs.picked, Some(key));
    assert!(
        library.commands
            .iter()
            .all(|command| matches!(command, Command::GifThumbnail(_)))
    );
}

#[cfg(test)]
#[test]
fn filter_debounces_typing_and_ignores_old_thumbnails_after_chat_change(){
    let ctx=egui::Context::default();
    let mut search=Search::default();
    let mut commands=Vec::new();
    let t=Instant::now();
    let mut out=ctx.run_ui(Default::default(),|ui|{
        assert!(search.changed(3,"ca",t,&mut commands));
        search.advance(ui,t+Duration::from_millis(299),true,false,&mut commands);
        assert!(search.changed(3,"cat",t+Duration::from_millis(300),&mut commands));
        assert!(!search.changed(3,"cat",t+Duration::from_millis(420),&mut commands));
        search.advance(ui,t+Duration::from_millis(699),true,false,&mut commands);
        assert!(commands.is_empty());
        search.advance(ui,t+Duration::from_millis(700),true,false,&mut commands);
        assert!(matches!(commands.as_slice(),[Command::SearchGif{chat_id:3,query,..}] if query=="cat"));
        let old=crate::telegram::gif_picker::test_gif(7,"old");
        search.thumbnail(&old,&mut commands);
        assert!(search.changed(6,"",t+Duration::from_secs(1),&mut commands));
        assert!(matches!(commands.last(),Some(Command::CancelGifSearch)));
        search.preview(&ctx,old.key,Err("expired".into()));
        assert!(search.missing.is_empty() && search.loading.is_none());
    });
    out.textures_delta.clear();
}
