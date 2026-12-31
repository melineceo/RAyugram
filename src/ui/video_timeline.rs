//! Shared Editor::VideoTimeline. Only sticker export enforces a three-second clip.
use super::{assets,theme::{color,semibold}};
use crate::media::DecodedMedia;
use eframe::egui::{self,Color32,Pos2,Sense,Ui,Rect,CornerRadius,pos2,vec2};
use std::time::Instant;

#[derive(Clone,Copy,PartialEq,Debug)]
enum Grab{Left(f32),Right(f32),Head,Window}
impl Grab{
    fn at(x:f32,l:f32,r:f32)->Self{
        let inside=12f32.min((r-l).max(1.)/3.);
        if x>=l-23. && x<=l+inside {Self::Left(x-l)}
        else if x<=r+23. && x>=r-inside{Self::Right(x-r)}
        else if x>l&&x<r{Self::Head}
        else{Self::Window}
    }
    fn trim(self,clip:&mut Timeline,duration:u64,x:f32,w:f32)->u64{
        let shift=match self{Self::Left(s)|Self::Right(s)=>s,_=>0.};
        let time=|offset:f32|(offset.clamp(0.,w)/w*duration as f32).round()as u64;
        let at=time(x-shift);
        let min=time(15.).max(clip.min_len).min(clip.max_len).min(duration);
        match self{
            Self::Left(_)=>{
                clip.start=at.min(clip.end.saturating_sub(min));
                clip.end=clip.end.min(clip.start.saturating_add(clip.max_len));
                clip.start
            }
            Self::Right(_)=>{
                clip.end=at.max(clip.start+min).min(duration);
                clip.start=clip.start.max(clip.end.saturating_sub(clip.max_len));
                clip.end
            }
            Self::Head=>at.clamp(clip.start,clip.end),
            Self::Window=>{
                let span=clip.end-clip.start;
                clip.start=at.saturating_sub(span/2).min(duration.saturating_sub(span));
                clip.end=clip.start+span;
                clip.start
            }
        }
    }
}
pub(super) struct Timeline{
    pub start:u64,pub end:u64,pub cover:u64,
    min_len:u64,max_len:u64,
    paused:bool,base:u64,started:Instant,
    drag:Option<Grab>, thumbnails:Vec<egui::TextureHandle>,
}
fn stamp(ms:u64)->String{format!("{:02}:{:02}.{}",ms/60000,(ms/1000)%60,(ms/100)%10)}
pub(super) fn index(m:&DecodedMedia,ms:u64)->usize{
    m.deadlines.partition_point(|t|t.as_millis()<=u128::from(ms)).min(m.frames.len()-1)
}
impl Timeline{
    pub fn new(start:u64,end:u64,cover:u64,min_len:u64,max_len:u64)->Self{
        Self{start,end,cover,min_len,max_len,paused:false,base:start,started:Instant::now(),drag:None,thumbnails:Vec::new()}
    }
    pub fn paused(&self)->bool{self.paused&&self.drag.is_none()}
    pub fn toggle(&mut self){self.base=self.position();self.paused=!self.paused;self.started=Instant::now();}
    pub fn position(&self)->u64{
        if self.paused||self.drag.is_some(){return self.base;}
        let span=(self.end-self.start).max(1);
        self.start+(self.base.saturating_sub(self.start)+self.started.elapsed().as_millis()as u64)%span
    }
    pub fn show(&mut self,ui:&Ui,strip:Rect,m:&DecodedMedia){
        let duration=m.duration.as_millis().max(1) as u64;
        let x=|t:u64|strip.left()+strip.width()*t as f32/duration as f32;
        let response=ui.interact(strip.expand2(vec2(11.,5.)),ui.scope_id().with("trim"),Sense::click_and_drag());
        let down=ui.input(|i|i.pointer.primary_down());
        // Press and motion can share a UI frame. Pick the handle at the
        // original down event, then trim up to the newest pointer position.
        if (response.is_pointer_button_down_on() || response.clicked() || response.drag_stopped_by(egui::PointerButton::Primary))
            && let Some(at)=ui.input(|i|i.events.iter().find_map(|event|match event {
                egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed:true,..}=>Some(*pos),
                _=>None,
            }))
            && response.rect.contains(at) {
            self.drag=Some(Grab::at(at.x,x(self.start),x(self.end)));
        }
        if let Some(grab)=self.drag{
            if let Some(at)=ui.input(|i|i.pointer.interact_pos()){
                self.base=grab.trim(self,duration,at.x-strip.left(),strip.width());
                self.cover=if grab==Grab::Head{self.base}else{self.cover.clamp(self.start,self.end)};
            }
            if !down{self.started=Instant::now();self.drag=None;}
        }
        if let Some(pos)=response.hover_pos(){
            ui.ctx().set_cursor_icon(match self.drag.unwrap_or_else(||Grab::at(pos.x,x(self.start),x(self.end))){
                Grab::Left(_)|Grab::Right(_)=>egui::CursorIcon::ResizeHorizontal,
                _=>egui::CursorIcon::PointingHand,
            });
        }
        let aspect=m.width as f32/m.height.max(1) as f32;
        let count=(strip.width()/(strip.height()*aspect)).ceil().clamp(1.,32.)as u64;
        if self.thumbnails.len()!=count as usize{
            self.thumbnails.clear();
            let w=((strip.width()/count as f32).ceil()as u32).max(1);
            for slot in 0..count{
                let img=&m.frames[index(m,(2*slot+1)*duration/(2*count))];
                let thumb=image::DynamicImage::ImageRgba8(img.clone()).resize_to_fill(w,54,image::imageops::FilterType::Triangle).into_rgba8();
                self.thumbnails.push(assets::load_image(ui.ctx(),"trim-frame",thumb));
            }
        }
        let fg=color("mediaviewControlFg");
        let dim=color("mediaviewCaptionBg");
        let painter=ui.painter();
        for (i,t) in self.thumbnails.iter().enumerate(){
            let step=strip.width()/count as f32;
            let rect=Rect::from_min_size(strip.min+vec2(i as f32*step,0.),vec2(step,strip.height()));
            painter.image(t.id(),rect,Rect::from_min_max(Pos2::ZERO,pos2(1.,1.)),Color32::WHITE);
        }
        let (l,r)=(x(self.start),x(self.end));
        let label=if self.end-self.start==duration{stamp(duration)}else{
            format!("{} – {}",stamp(self.start),stamp(self.end))
        };
        let info=painter.layout_no_wrap(label,semibold(12.),color("mediaviewCaptionFg"));
        let left=((l+r-info.size().x)/2.).min(strip.right()+11.-info.size().x).max(strip.left()-11.);
        painter.galley(pos2(left,strip.top()-35.),info,fg);
        for (a,b) in [(strip.left(),l),(r,strip.right())]{
            painter.rect_filled(Rect::from_min_max(pos2(a,strip.top()),pos2(b,strip.bottom())),0.,dim);
        }
        for (side,corners) in [(l-5.5,CornerRadius::same(6)),(r+5.5,CornerRadius::same(6))]{
            let center=pos2(side,strip.center().y);
            let mut corners=corners;
            if side<l{corners.ne=0;corners.se=0;}else{corners.nw=0;corners.sw=0;}
            painter.rect_filled(Rect::from_center_size(center,vec2(11.,54.)),corners,fg);
            painter.rect_filled(Rect::from_center_size(center,vec2(2.,16.)),1.,dim);
        }
        for y in [strip.top(),strip.bottom()-2.]{
            painter.rect_filled(Rect::from_min_size(pos2(l,y),vec2(r-l,2.)),0.,fg);
        }
        let head=Rect::from_center_size(pos2(x(self.position()).clamp(l+1.5,(r-1.5).max(l+1.5)),strip.center().y),vec2(3.,64.));
        painter.rect_filled(head.expand(1.),2.5,dim);painter.rect_filled(head,1.5,fg);
        let focus=ui.ctx().animate_bool_with_time(ui.scope_id().with("grabbed"),self.drag==Some(Grab::Head),0.15);
        painter.circle_filled(pos2(x(self.cover),strip.top()-10.),2.5+focus*2.,color("callAnswerBg"));
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn filmstrip_moves_trims_seeks_and_respects_short_clip(){
        let mut c=Timeline::new(0,3000,0,200,3000);
        assert_eq!(Grab::at(119.,0.,120.),Grab::Right(-1.));
        assert_eq!(Grab::at(240.,0.,120.),Grab::Window);
        Grab::Window.trim(&mut c,10000,240.,400.);
        assert_eq!((c.start,c.end),(4500,7500));
        assert_eq!(Grab::Head.trim(&mut c,10000,230.,400.),5750);
        Grab::Left(2.).trim(&mut c,10000,305.,400.);
        assert_eq!(c.end-c.start,375);
        Grab::Right(0.).trim(&mut c,10000,400.,400.);
        assert_eq!((c.start,c.end),(7125,10000));
        Grab::Left(0.).trim(&mut c,10000,0.,400.);
        assert_eq!((c.start,c.end),(0,3000));
        c.end=840;
        Grab::Right(0.).trim(&mut c,840,0.,400.);
        assert_eq!((c.start,c.end),(0,200));
    }
    #[test]
    fn saved_gif_preserves_full_length_across_seek_and_trim(){
        let mut c=Timeline::new(0,8200,0,1,8200);
        assert_eq!(Grab::Head.trim(&mut c,8200,200.,400.),4100);
        Grab::Right(0.).trim(&mut c,8200,390.,400.);
        assert_eq!((c.start,c.end),(0,7995));
    }
}
