//! Same trim constraints and control geometry as Editor::VideoTimeline.
//! Keep the crop in source coordinates so rotating a second time can't
//! truncate the visible result or apply a transform twice on export.
use super::*;
use egui::{Stroke,StrokeKind};
use crate::ui::video_timeline::{Timeline,index};
pub(super) struct Editor{
    pub(super) clip:Clip,
    time:Timeline,
    crop_drag:Option<(Pos2,Rect,Vec2)>,
    current:Option<(usize,egui::TextureHandle)>,
}
fn orient(mut p:Vec2,c:Clip,inverse:bool)->Vec2{
    if !inverse&&c.flip{p.x=1.-p.x;}
    let rotation=if inverse{(4-c.rotate)%4}else{c.rotate};
    for _ in 0..rotation{p=vec2(1.-p.y,p.x);}
    if inverse&&c.flip{p.x=1.-p.x;}
    p
}
impl Editor{
    pub(super) fn new(media:&DecodedMedia)->Self{
        let clip=Clip::new(media);
        Self{clip,time:Timeline::new(clip.start,clip.end,0,encode::MIN_MS,encode::MAX_MS),crop_drag:None,current:None}
    }
fn preview(&mut self,ui:&Ui,region:Rect,m:&DecodedMedia){
        let i=index(m,self.time.position());
        let clip=self.clip;
        if self.current.as_ref().is_none_or(|(last,_)|*last!=i){
            let source=&m.frames[i];
            self.current=Some((i,assets::load_image(ui.ctx(),"video-editor-frame",source.clone())));
        }
        let Some((_,tex))=&self.current else{return};
        let mut size=tex.size_vec2();
        if clip.rotate%2==1{size=vec2(size.y,size.x);}
        let rect=Rect::from_center_size(region.center(),size*(region.size()/size).min_elem());
        let mut mesh=egui::Mesh::with_texture(tex.id());
        for xy in [Vec2::ZERO,Vec2::X,Vec2::splat(1.),Vec2::Y]{
            mesh.vertices.push(egui::epaint::Vertex{pos:rect.min+rect.size()*xy,
                uv:Pos2::ZERO+orient(xy,clip,true),color:Color32::WHITE});
        }
        mesh.indices.extend_from_slice(&[0,1,2,2,3,0]);
        ui.painter().add(mesh);
        let [cx,cy,zoom]=clip.crop;
        let center=rect.min+rect.size()*orient(vec2(cx,cy),clip,false);
        let side=rect.size().min_elem()*zoom;
        let selected=Rect::from_center_size(center,Vec2::splat(side));
        let response=ui.interact(rect.expand(6.),ui.scope_id().with("video-crop"),Sense::click_and_drag());
        if response.clicked(){
            self.time.toggle();
        }
        let axis=|x:f32|if x.abs()>=side/2.-10.{x.signum()}else{0.};
        let corner=|p:Pos2|vec2(axis(p.x-center.x),axis(p.y-center.y));
        if let Some(at)=response.hover_pos(){
            let grip=corner(at);
            ui.ctx().set_cursor_icon(if grip.x*grip.y>0.{egui::CursorIcon::ResizeNwSe}
                else if grip.x*grip.y<0.{egui::CursorIcon::ResizeNeSw}
                else{egui::CursorIcon::Grab});
        }
        if response.drag_started_by(egui::PointerButton::Primary)
            &&let Some(origin)=ui.input(|i|i.pointer.press_origin()){
            self.crop_drag=Some((origin,selected,corner(origin)));
        }
        if let Some((origin,from,grip))=self.crop_drag
            && let Some(now)=response.interact_pointer_pos(){
            let delta=now-origin;
            let (side,mut center)=if grip.x*grip.y!=0.{
                let anchor=from.center()-grip*from.width()/2.;
                let max=vec2(if grip.x>0.{rect.right()-anchor.x}else{anchor.x-rect.left()},
                    if grip.y>0.{rect.bottom()-anchor.y}else{anchor.y-rect.top()}).min_elem().max(1.);
                let side=(from.width()+delta.dot(grip)/2.).clamp(32f32.min(max),max);
                (side,anchor+grip*side/2.)
            }else{(from.width(),from.center()+delta)};
            let half=Vec2::splat(side/2.);
            center=center.max(rect.min+half).min(rect.max-half);
            let original=orient((center-rect.min)/rect.size(),clip,true);
            self.clip.crop=[original.x,original.y,(side/rect.size().min_elem()).min(1.)];
        }
        if !ui.input(|i|i.pointer.primary_down()){self.crop_drag=None;}
        let p=ui.painter();
        for (left,top,right,bottom) in [
            (rect.left(),rect.top(),selected.left(),rect.bottom()),
            (selected.right(),rect.top(),rect.right(),rect.bottom()),
            (selected.left(),rect.top(),selected.right(),selected.top()),
            (selected.left(),selected.bottom(),selected.right(),rect.bottom())]{
            p.rect_filled(Rect::from_min_max(pos2(left,top),pos2(right,bottom)),0.,color("mediaviewCaptionBg"));
        }
        p.rect_stroke(selected,0.,Stroke::new(1.,Color32::WHITE),StrokeKind::Inside);
        for (point,dx,dy) in [(selected.min,1.,1.),(selected.max,-1.,-1.),
            (selected.left_bottom(),1.,-1.),(selected.right_top(),-1.,1.)]{
            for vec in [vec2(dx,0.),vec2(0.,dy)]{
                p.line_segment([point,point+15.*vec],Stroke::new(3.,Color32::WHITE));
            }
        }
        if self.time.paused(){
            p.circle_filled(center,34.,color("mediaviewCaptionBg"));
            icon(ui,center,"video-editor-play",resource!("player/player_play"),color("mediaviewControlFg"));
        }else{ui.ctx().request_repaint_after(Duration::from_millis(33));}
    }
    pub(super) fn show(&mut self,ui:&Ui,r:Rect,m:&DecodedMedia)->Option<bool>{
        if m.frames.is_empty()||m.duration.as_millis()<u128::from(encode::MIN_MS){return Some(false);}
        ui.painter().rect_filled(r,0.,color("mediaviewBg"));
        let width=(r.width()-40.).clamp(1.,422.);
        let bar=Rect::from_center_size(r.center_bottom()-vec2(0.,40.),vec2(width,48.));
        self.time.show(ui,Rect::from_center_size(bar.center_top()-vec2(0.,39.),vec2((width-22.).max(1.),54.)),m);
        self.clip.start=self.time.start;self.clip.end=self.time.end;
        let area=Rect::from_min_max(r.min+Vec2::splat(20.),r.max-vec2(20.,175.));
        if area.is_positive(){self.preview(ui,area,m);}
        ui.painter().rect_filled(bar,24.,color("radialBg"));
        let font=semibold(14.);
        let cancel=tr("lng_cancel","Отмена");
        let confirm=tr("lng_box_done","Готово");
        let w=|s:&str|ui.painter().layout_no_wrap(s.into(),font.clone(),Color32::WHITE).size().x+44.;
        let widths=[w(cancel),48.,48.,w(confirm)];
        let step=((bar.width()-widths.iter().sum::<f32>())/3.).max(0.);
        let mut left=bar.left();
        for (i,w) in widths.into_iter().enumerate(){
            let slot=Rect::from_min_size(pos2(left,bar.top()),vec2(w,48.));
            left+=step+w;
            let hit=button(ui,slot,ui.scope_id().with(("video-editor",i)));
            let fg=color(if hit.hovered(){"mediaviewPipControlsFgOver"}else{"mediaviewPipControlsFg"});
            match i{
                1=>{
                    let img=assets::load_adaptive_mask(ui.ctx(),"video-rotate",resource!("photo_editor/rotate"));
                    ui.painter().image(img.id(),Rect::from_center_size(slot.center(),Vec2::splat(24.)),
                        Rect{min:pos2(1.,0.),max:pos2(0.,1.)},fg);
                    if hit.clicked(){self.clip.rotate=(self.clip.rotate+1)%4;}
                }
                2=>{
                    icon(ui,slot.center(),"video-flip",resource!("photo_editor/flip"),fg);
                    if hit.clicked(){self.clip.flip=!self.clip.flip;}
                }
                _=>{
                    text(ui,if i==0{cancel}else{confirm},slot.center(),Align2::CENTER_CENTER,font.clone(),
                        color(if i==0{"mediaviewCaptionFg"}else{"mediaviewTextLinkFg"}));
                    if hit.clicked(){return Some(i==3);}
                }
            }
        }
        None
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn crop_handles_return_to_original_pixels(){
        let p=vec2(0.1,0.28);
        for rotate in 0..4{for flip in [true,false]{
            let c=Clip{start:0,end:250,crop:[0.25,0.5,1.],rotate,flip};
            assert!((p-orient(orient(p,c,false),c,true)).length()<0.0001);
            let frame=RgbaImage::from_fn(4,2,|x,_,|image::Rgba([0,0,x as u8,255]));
            let cropped=c.apply(&frame);
            assert_eq!(cropped.dimensions(),(2,2));
            assert!(cropped.pixels().all(|p|p[2]<2));
        }}
    }
}
