//! Layout::Mosaic and InlineBots::Layout::Gif use a stable partition, even
//! when the selector moves between a floating popup and a narrower column.
use eframe::egui::{self, Color32, Rect, Ui, Vec2, vec2};
use crate::ui::MediaContent;

pub(super) const HEIGHT: i32 = 96;
const GAP: i32 = 3;
const MIN: i32 = 48;
const BREAK: i32 = 345 - 11;
const CAPACITY: usize = 5;

pub(super) fn natural(w:u32,h:u32)->i32 {
    if w == 0 || h == 0 { return HEIGHT; }
    ((w as i64 * HEIGHT as i64 / h as i64).clamp(MIN as i64, i32::MAX as i64)) as i32
}

#[derive(Default)]
struct Row {
    widths:[i32;CAPACITY],
    count:usize,
    sum:i64,
}
impl Row {
    fn push(&mut self,w:i32){
        let w=w.max(MIN);
        self.widths[self.count]=w;
        if self.count!=0 {self.sum+=GAP as i64;}
        self.sum+=w as i64;
        self.count+=1;
    }
    fn full(&self)->bool{self.count==CAPACITY||self.sum>=BREAK as i64}
    fn distribute(&mut self, space:i32) {
        if !self.full(){return;}
        let mut order=[0,1,2,3,4];
        order[..self.count].sort_by_key(|&i|self.widths[i]);
        // Assign the narrowest documents first. Each division gets the
        // remaining pixels, including rounding error and fixed separators.
        let mut left=space as i64;
        let mut total=self.sum;
        for &i in &order[..self.count]{
            let gap=if i>0{GAP as i64}else{0};
            let natural=self.widths[i] as i64;
            let actual=(natural*left.max(0)/total).max(MIN as i64);
            self.widths[i]=actual as i32;
            left-=actual+gap;
            total-=natural+gap;
        }
    }
}

/// Reserve one region for scrolling, then paint only visible documents.
/// Coordinates are relative to the selector, not to the visible scrollbar.
pub(super) fn visible(ui:&mut Ui, width:f32, widths:impl Iterator<Item=i32>)->Vec<(usize,Rect)> {
    let origin=ui.next_widget_position();
    let clip=ui.clip_rect();
    let mut y=0;
    let mut cells=Vec::new();
    let mut sizes=widths.enumerate().peekable();
    while let Some(&(start,_))=sizes.peek(){
        let mut row=Row::default();
        while !row.full(){
            let Some((_,w))=sizes.next() else{break;};
            row.push(w);
        }
        let top=origin.y+y as f32;
        if top<clip.bottom()&&top+HEIGHT as f32>clip.top(){
            row.distribute((width as i32-19).max(0));
            let mut x=origin.x+8.;
            for (i,&w) in row.widths[..row.count].iter().enumerate(){
                let slot=Rect::from_min_size(egui::pos2(x,top),vec2(w as f32,HEIGHT as f32));
                if slot.intersects(clip){cells.push((start+i,slot));}
                x+=w as f32+GAP as f32;
            }
        }
        y+=HEIGHT+GAP;
    }
    ui.allocate_space(vec2(width,y as f32));
    cells
}

fn size(source:Vec2,target:Vec2)->Vec2{
    if source.min_elem()<=0. {return target;}
    // Gif::countFrameSize limits enlargement of very small panoramas.
    let scale=(target.x/source.x).max(target.y/source.y);
    (source*scale.min((224./source.max_elem()).max(1.))).floor().max(Vec2::splat(1.))
}

pub(super) fn paint(ui:&Ui, rect:Rect, content:&MediaContent, animate:bool) {
    let (frame, delay)=content.frame(animate);
    let scaled=size(vec2(content.width as f32,content.height as f32),rect.size());
    let target=Rect::from_min_size(rect.min+{let d=(rect.size()-scaled)*0.5; vec2(d.x.trunc(),d.y.trunc())},scaled);
    crate::ui::paint_icon(&ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())),frame,target,Color32::WHITE);
    if let Some(interval)=delay{ui.ctx().request_repaint_after(interval);}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn rows_preserve_dimensions_spacing_and_remainder(){
        assert_eq!(natural(240,480),48);
        assert_eq!(natural(639,360),170);
        assert_eq!(natural(0,0),96);
        let mut row=Row::default();
        for w in [170,76,96]{row.push(w);}
        assert!(row.full());
        row.distribute(273);
        assert_eq!(&row.widths[..3],&[133,59,75]);
        let mut partial=Row::default();
        partial.push(130);
        partial.push(90);
        partial.distribute(330);
        assert_eq!(&partial.widths[..2],&[130,90]);
        let mut narrow=Row::default();
        for _ in 0..5{narrow.push(48);}
        assert!(narrow.full());
        narrow.distribute(273);
        // The source integer divisions leave a trailing pixel for
        // five equally narrow documents at 273px. No last-cell stretch.
        assert_eq!(narrow.widths,[52,52,52,52,52]);
        assert_eq!(273-(narrow.widths.iter().sum::<i32>()+4*GAP),1);
    }
    #[test]
    fn visible_rows_keep_the_same_members_in_both_selector_modes(){
        let ctx=egui::Context::default();
        let mut out=ctx.run_ui(Default::default(),|ui|{
            for width in [292.,345.]{
                let origin=ui.next_widget_position();
                ui.set_clip_rect(Rect::from_min_size(origin+vec2(0.,99.),vec2(width,96.)));
                let cells=visible(ui,width,[170,76,96,170,76,96,128].into_iter());
                assert_eq!(cells.iter().map(|c|c.0).collect::<Vec<_>>(),[3,4,5]);
                assert_eq!(cells[0].1.min,origin+vec2(8.,99.));
                assert_eq!(cells[2].1.right()-origin.x,width-11.);
                assert_eq!(cells[0].1.height(),96.);
            }
        });
        out.textures_delta.clear();
    }
    #[test]
    fn center_crop_preserves_aspect_for_wide_and_tall_media(){
        assert_eq!(size(vec2(640.,320.),vec2(133.,96.)),vec2(192.,96.));
        assert_eq!(size(vec2(320.,640.),vec2(75.,96.)),vec2(75.,150.));
        assert_eq!(size(vec2(200.,50.),vec2(90.,96.)),vec2(224.,56.));
    }
}
