//! HistoryView::CustomEmoji and UnwrappedMedia. Large emoji have their
//! own resolution and a separate, bounded cache from 48px inline thumbnails.
use super::*;
use crate::{
    telegram::{Command,stickers::Item},
    text::{entities::{EntityKind,TextWithEntities},offsets::Utf16Map},
    ui::{MediaContent,media_content,power},
};
use std::{sync::Arc,collections::{HashMap,HashSet},time::{Instant,Duration}};
use egui::{pos2,vec2};

pub(super) struct Grid{
    lines:Vec<Vec<i64>>,
    side:f32,
    columns:usize,
    pub size:Vec2,
}
impl Grid{
    pub fn parse(text:&TextWithEntities,width:f32)->Option<Self>{
        if text.text.is_empty()||!text.entities.iter().any(|e|matches!(e.kind,EntityKind::CustomEmoji{..})){return None;}
        let map=Utf16Map::new(&text.text);
        let mut emoji=Vec::new();
        for e in &text.entities{
            match e.kind{
                EntityKind::CustomEmoji{document_id} if document_id!=0=>{
                    let range=map.range_to_utf8(e.range).ok()?;
                    if range.is_empty(){return None;}
                    emoji.push((range,document_id));
                },
                EntityKind::Spoiler|EntityKind::Code|EntityKind::Pre{..}|EntityKind::Blockquote{..}|EntityKind::FormattedDate{..}=>return None,
                _ if e.kind.is_link()=>return None,
                _=>{}
            }
        }
        if emoji.is_empty(){return None;}
        emoji.sort_unstable_by_key(|(r,_)|r.start);
        let mut lines=vec![Vec::new()];
        let mut end=0;
        for (range,id) in emoji{
            for ch in text.text.get(end..range.start)?.chars(){
                if ch!='\n'{return None;}
                lines.push(Vec::new());
            }
            if text.text.get(range.clone())?.contains('\n'){return None;}
            lines.last_mut()?.push(id);
            end=range.end;
        }
        for ch in text.text.get(end..)?.chars(){
            if ch!='\n'{return None;}
            lines.push(Vec::new());
        }
        let longest=lines.iter().map(Vec::len).max()?;
        // SizesInfo(), Sticker::EmojiSize(), then FrameSizeFromTag.
        let side=match lines.len().max(longest){
            1=>112., 2=>78., 3=>58., 4|5=>43., 6|7=>27., _=>20.
        };
        let columns=((width/side).floor() as usize).max(1).min(longest);
        let rows=lines.iter().map(|line|line.len().div_ceil(columns).max(1)).sum::<usize>();
        Some(Self{lines,side,columns,size:vec2(columns as f32,rows as f32)*side})
    }
    pub fn always_time(&self)->bool{self.lines.len()==1&&self.lines[0].len()>3}
    pub fn height(&self,outgoing:bool,info_height:f32)->f32{
        let minimal=if outgoing{self.size.y.min(38.)+4.+info_height}else{0.};
        self.size.y.max(33.).max(minimal)
    }
    pub fn draw(&self,ui:&egui::Ui,app:&RAyugramApp,rect:Rect,right:bool,selected:bool,action:&mut Vec<MainAction>){
        if !ui.is_rect_visible(rect){return;}
        let x=if right{rect.right()-self.size.x}else{rect.left()};
        let mut y=if right{rect.top()}else{rect.bottom()-self.size.y};
        let large=self.side>48.;
        let animate=power::effective(ui.ctx()).emoji_chat&&!app.extras.rendering_shot;
        let fg=palette_color("windowFg");
        for line in &self.lines{
            for (i,&id) in line.iter().enumerate(){
                let cell=Rect::from_min_size(pos2(x+(i%self.columns) as f32*self.side,y+(i/self.columns) as f32*self.side),Vec2::splat(self.side));
                if !ui.is_rect_visible(cell){continue;}
                let mut target=cell;
                if large{
                    action.push(MainAction::VisibleLargeEmoji(id));
                    if let Some(tile)=app.emoji_panel.large.tiles.get(&id){
                        target=tile.draw(ui,cell,fg,animate,app.appearance.loop_animated_stickers);
                    }else{
                        app.emoji_panel.media.paint_inline_preview(ui,id,cell,false,fg);
                    }
                }else{
                    action.push(MainAction::VisibleInlineEmoji(id));
                    app.emoji_panel.media.paint_inline_preview(ui,id,cell,animate,fg);
                }
                if selected{ui.painter().rect_filled(target,6.,palette_color("msgSelectOverlay"));}
            }
            y+=line.len().div_ceil(self.columns).max(1) as f32*self.side;
        }
    }
}

const BUDGET:usize=16*1024*1024;
const PARALLEL:usize=4;
struct Tile{
    item:Box<Item>,
    content:MediaContent,
}
impl Tile{
    fn draw(&self,ui:&egui::Ui,cell:Rect,fg:Color32,animate:bool,looped:bool)->Rect{
        let (frame,delay)=self.content.frame_with_loop(animate,looped);
        let natural=self.item.doc.resolution().filter(|(w,h)|*w>0&&*h>0)
            .map(|(w,h)|vec2(w as f32,h as f32)).unwrap_or(cell.size());
        let scale=(cell.width()/natural.x).min(cell.height()/natural.y).min(1.);
        let target=Rect::from_min_size(cell.min,(natural*scale).round());
        let tint=if self.item.uses_text_color(){fg}else{Color32::WHITE};
        egui::Image::new(frame).corner_radius(6.).tint(tint).paint_at(ui,target);
        if let Some(after)=delay{ui.ctx().request_repaint_after(after);}
        target
    }
}
#[derive(Default)]
pub(crate) struct Cache{
    tiles:indexmap::IndexMap<i64,Tile>,
    pending:HashMap<i64,Instant>,
    retry:HashMap<i64,Instant>,
    visible:HashSet<i64>,
}
impl Cache{
    pub(in crate::ui) fn failed(&self, id: i64) -> bool {
        self.retry.get(&id).is_some_and(|deadline| *deadline > Instant::now())
    }
    pub(in crate::ui) fn document(&self,id:i64)->Option<&Item>{
        self.tiles.get(&id).map(|t|t.item.as_ref())
    }
    pub(crate) fn receive(&mut self,ctx:&egui::Context,id:i64,item:Option<Box<Item>>,media:Option<Arc<crate::media::DecodedMedia>>,complete:bool){
        if !self.pending.contains_key(&id){return;}
        if complete{self.pending.remove(&id);}
        if let (Some(item),Some(media))=(item,media) && item.doc.id()==id{
            let mut decoded=Arc::unwrap_or_clone(media);
            self.tiles.shift_remove(&id);
            let mut used=self.tiles.values().map(|tile|tile.content.byte_size()).sum::<usize>();
            let needed=decoded.frames.iter().map(|f|f.as_raw().len()).sum::<usize>();
            while used+needed>BUDGET{
                let Some(index)=self.tiles.keys().position(|id|!self.visible.contains(id))else{
                    // Never evict a visible tile and immediately refetch it.
                    decoded.frames.truncate(1);
                    decoded.deadlines.truncate(1);
                    break;
                };
                if let Some((_,tile))=self.tiles.shift_remove_index(index){used-=tile.content.byte_size();}
            }
            let incoming=decoded.frames.iter().map(|f|f.as_raw().len()).sum::<usize>();
            if used+incoming<=BUDGET&&let Some(content)=media_content(ctx,decoded,id,-1){
                self.tiles.insert(id,Tile{item,content});
            }
            while self.tiles.len()>128{
                self.tiles.shift_remove_index(0);
            }
        }
        if complete&&!self.tiles.contains_key(&id){
            self.retry.insert(id,Instant::now()+Duration::from_secs(30));
        }
    }
    fn request(&mut self,ctx:&egui::Context,ids:Vec<i64>)->Vec<i64>{
        if ids.is_empty()&&self.visible.is_empty()&&self.pending.is_empty(){return vec![];}
        self.visible.clear();
        let now=Instant::now();
        self.retry.retain(|_,until|*until>now);
        self.pending.retain(|_,start|now.duration_since(*start)<Duration::from_secs(45));
        if !self.pending.is_empty(){ctx.request_repaint_after(Duration::from_secs(45));}
        let mut request=Vec::new();
        for id in ids{
            if !self.visible.insert(id){continue;}
            if self.tiles.contains_key(&id)||self.pending.contains_key(&id)||self.pending.len()>=PARALLEL{continue;}
            if let Some(until)=self.retry.get(&id){ctx.request_repaint_after(until.saturating_duration_since(now));continue;}
            self.pending.insert(id,now);
            request.push(id);
        }
        request
    }
}
pub(super) fn visible(ctx:&egui::Context,app:&mut RAyugramApp,ids:Vec<i64>){
    if app.worker.is_none()||app.account.id<=0{return;}
    let ids=app.emoji_panel.large.request(ctx,ids);
    if !ids.is_empty(){
        app.send(Command::LargeEmoji{account:app.account.id,generation:app.auth_generation,ids});
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::text::{entities::Entity,offsets::Utf16Range};
    fn example(n:&[usize])->TextWithEntities{
        let mut result=TextWithEntities::plain("");
        let mut utf16=0;
        for (i,&count) in n.iter().enumerate(){
            if i>0{result.text.push('\n');utf16+=1;}
            for _ in 0..count{
                result.text.push('🐱');
                result.entities.push(Entity::new(EntityKind::CustomEmoji{document_id:100+utf16 as i64},Utf16Range::new(utf16,2)));
                utf16+=2;
            }
        }
        result
    }
    #[test]
    fn scales_by_largest_dimension_and_wraps_by_actual_available_width(){
        for (n,side) in [(1,112.),(2,78.),(3,58.),(4,43.),(5,43.),(6,27.),(7,27.),(8,20.)]{
            let grid=Grid::parse(&example(&[n]),500.).unwrap();
            assert_eq!(grid.size,vec2(n as f32*side,side));
            assert_eq!(grid.always_time(),n>3);
        }
        let mut custom=example(&[1,2,1]);
        custom.entities.reverse();
        let grid=Grid::parse(&custom,105.).unwrap();
        assert_eq!(grid.size,vec2(58.,4.*58.));
        assert_eq!(grid.lines,vec![vec![100],vec![103,105],vec![108]]);
        assert!(!grid.always_time());
        assert_eq!(Grid::parse(&example(&[1]),380.).unwrap().height(true,22.),112.);
    }
    #[test]
    fn no_enlargement_for_mixed_spoiler_or_invalid_utf16(){
        let mut m=example(&[2]);
        m.text.push_str(" text");
        assert!(Grid::parse(&m,400.).is_none());
        let mut m=example(&[1]);
        m.entities.push(Entity::new(EntityKind::Spoiler,Utf16Range::new(0,2)));
        assert!(Grid::parse(&m,400.).is_none());
        let mut m=example(&[1]);
        m.entities[0].range.length=1;
        assert!(Grid::parse(&m,400.).is_none());
        let mut m=example(&[2]);
        m.entities[1].range.offset=0;
        assert!(Grid::parse(&m,400.).is_none());
    }
    #[test]
    fn only_request_visible_ids_once_and_ignore_late_frames(){
        let ctx=egui::Context::default();
        let mut cache=Cache::default();
        let ids=vec![1,2,2,3,4,5];
        assert_eq!(cache.request(&ctx,ids.clone()),[1,2,3,4]);
        assert!(cache.request(&ctx,ids.clone()).is_empty());
        let item=Box::new(crate::telegram::stickers::test_item(2));
        let data=Arc::new(crate::media::DecodedMedia{width:100,height:100,frames:vec![image::RgbaImage::new(100,100)],deadlines:vec![Duration::from_secs(1)],duration:Duration::from_secs(1)});
        cache.receive(&ctx,2,Some(item.clone()),Some(data.clone()),true);
        assert_eq!(cache.request(&ctx,ids.clone()),[5]);
        assert_eq!(cache.tiles[&2].content.frames[0].size(),[100,100]);
        cache.receive(&ctx,1,None,None,true);
        assert!(cache.request(&ctx,ids).is_empty());
        cache=Cache::default();
        cache.receive(&ctx,2,Some(item),Some(data),true);
        assert!(cache.tiles.is_empty());
    }
}
