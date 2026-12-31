//! editor/video/video_editor.cpp, editor.style and video_quality_slider.cpp.
use super::*;
use egui::{Pos2,Stroke,StrokeKind};
use crate::ui::video_timeline::Timeline;

pub(in crate::ui) struct Editor{
    avatar:Option<(crate::ui::avatar_crop::profile::Picker, f64, u64)>,
    pub edit:Edit,
    time:Timeline,
    drag:Option<Crop>,
    last:Option<(usize,egui::TextureHandle)>,
    backdrop:Option<egui::TextureHandle>,
    profile_background:Option<crate::ui::avatar_crop::profile::backdrop::Backdrop>,
}
#[derive(Clone,Copy)]
struct Crop{start:Pos2,rect:Rect,x:i8,y:i8}
impl Crop{
    fn new(start:Pos2,rect:Rect)->Self{
        let axis=|v:f32,a:f32,b:f32|->i8{
            let edge=14f32.min((b-a)*0.35);
            if v<=a+edge{-1}else if v>=b-edge{1}else{0}
        };
        Self{start,rect,x:axis(start.x,rect.left(),rect.right()),y:axis(start.y,rect.top(),rect.bottom())}
    }
    fn moved(self,at:Pos2,frame:Rect)->Rect{
        let mut selected=self.rect;
        let d=at-self.start;
        if self.x==0&&self.y==0{
            return self.rect.translate(d.max(frame.min-self.rect.min).min(frame.max-self.rect.max));
        }
        let min=frame.size().min(Vec2::splat(32.));
        for (i,edge) in [(0,self.x),(1,self.y)]{
            if edge<0{
                selected.min[i]=(self.rect.min[i]+d[i]).min(selected.max[i]-min[i]).max(frame.min[i]);
            }else if edge>0{
                selected.max[i]=(self.rect.max[i]+d[i]).max(selected.min[i]+min[i]).min(frame.max[i]);
            }
        }
        selected
    }
    fn cursor(self)->egui::CursorIcon{
        use egui::CursorIcon::*;
        match (self.x,self.y){
            (0,0)=>Grab,
            (0,_)=>ResizeVertical,
            (_,0)=>ResizeHorizontal,
            (x,y) if x==y=>ResizeNwSe,
            _=>ResizeNeSw,
        }
    }
}
impl Editor{
    pub fn new(media:&DecodedMedia,applied:Option<Edit>)->Self{
        let end=media.duration.as_millis().max(1)as u64;
        let edit=applied.unwrap_or_else(||Edit::new(end));
        Self{avatar:None,edit,time:Timeline::new(edit.start,edit.end,edit.cover,1,end),drag:None,last:None,backdrop:None,profile_background:None}
    }
    pub(in crate::ui) fn profile(ctx:&egui::Context,media:&DecodedMedia,fps:f64,rate:u64)->Self{
        use crate::telegram::stickers::video::edit::{MIN_CLIP,MAX_CLIP};
        let mut editor=Self::new(media,None);
        editor.profile_background=Some(crate::ui::avatar_crop::profile::backdrop::Backdrop::request(ctx));
        editor.edit.end=editor.edit.end.min(MAX_CLIP);
        let crop=crate::ui::avatar_crop::profile::centered(vec2(media.width as f32,media.height as f32));
        editor.edit.crop=[crop.left(),crop.top(),crop.right(),crop.bottom()];
        editor.time=Timeline::new(0,editor.edit.end,0,MIN_CLIP,MAX_CLIP);
        editor.avatar=Some((Default::default(),fps,rate));
        editor
    }
    fn picture(&mut self,ui:&egui::Ui,r:Rect,m:&DecodedMedia){
        let (w,h)=self.edit.oriented(m.width,m.height);
        let size=vec2(w as f32,h as f32);
        let rect=Rect::from_center_size(r.center().floor(),(size*(r.shrink(4.).size()/size).min_elem().clamp(0.01,1.)).floor().max(Vec2::splat(1.)));
        let i=video_timeline::index(m,self.time.position());
        if self.last.as_ref().is_none_or(|(n,_)|*n!=i){
            self.last=Some((i,assets::load_image(ui.ctx(),"gif-editor-frame",m.frames[i].clone())));
        }
        let tex=&self.last.as_ref().unwrap().1;
        let mut mesh=egui::Mesh::with_texture(tex.id());
        for xy in [Vec2::ZERO,Vec2::X,Vec2::splat(1.),Vec2::Y]{
            let mut uv=xy;
            if self.edit.mirror{uv.x=1.-uv.x;}
            for _ in 0..self.edit.turns{uv=vec2(uv.y,1.-uv.x);}
            mesh.vertices.push(egui::epaint::Vertex{pos:rect.min+xy*rect.size(),uv:uv.to_pos2(),color:Color32::WHITE});
        }
        mesh.indices.extend_from_slice(&[0,1,2,2,3,0]);
        let p=ui.painter();
        p.add(mesh);
        let [x,y,a,b]=self.edit.crop;
        let mut selected=Rect::from_min_max(rect.min+vec2(x,y)*rect.size(),rect.min+vec2(a,b)*rect.size());
        if let Some((picker,_,_))=&mut self.avatar{
            let mut crop=Rect::from_min_max(pos2(x,y),pos2(a,b));
            let hit=picker.show(ui,rect,&mut crop);
            self.edit.crop=[crop.left(),crop.top(),crop.right(),crop.bottom()];
            selected=Rect::from_min_max(rect.min+crop.min.to_vec2()*rect.size(),rect.min+crop.max.to_vec2()*rect.size());
            if hit.clicked(){self.time.toggle();}
        }else{
        let hit=ui.interact(selected.expand(6.),ui.scope_id().with("gif-crop"),Sense::click_and_drag());
        if let Some(pos)=hit.hover_pos(){ui.ctx().set_cursor_icon(Crop::new(pos,selected).cursor());}
        if hit.drag_started_by(egui::PointerButton::Primary)&&let Some(origin)=ui.input(|i|i.pointer.press_origin()){
            self.drag=Some(Crop::new(origin,selected));
        }
        if let Some(crop)=self.drag&&let Some(at)=ui.input(|i|i.pointer.interact_pos()){
            selected=crop.moved(at,rect);
            let tl=(selected.min-rect.min)/rect.size();
            let br=(selected.max-rect.min)/rect.size();
            self.edit.crop=[tl.x.max(0.),tl.y.max(0.),br.x.min(1.),br.y.min(1.)];
            if !self.edit.levels(m.width,m.height).contains(&self.edit.quality){self.edit.quality=0;}
        }
        if !ui.input(|i|i.pointer.primary_down()){self.drag=None;}
        if hit.clicked(){self.time.toggle();}
        for area in [
            Rect::from_min_max(rect.min,selected.left_bottom()+vec2(0.,rect.bottom()-selected.bottom())),
            Rect::from_min_max(pos2(selected.right(),rect.top()),rect.max),
            Rect::from_min_max(pos2(selected.left(),rect.top()),selected.right_top()),
            Rect::from_min_max(selected.left_bottom(),pos2(selected.right(),rect.bottom()))
        ]{if area.is_positive(){p.rect_filled(area,0.,color("mediaviewCaptionBg"));}}
        p.rect_stroke(selected,0.,Stroke::new(1.,Color32::from_white_alpha(180)),StrokeKind::Inside);
        for (at,x,y) in [(selected.min,1.,1.),(selected.right_top(),-1.,1.),(selected.left_bottom(),1.,-1.),(selected.max,-1.,-1.)]{
            for dir in [vec2(x,0.),vec2(0.,y)]{
                p.line_segment([at,at+dir*22.],Stroke::new(4.,Color32::WHITE));
            }
        }
        }
        if self.time.paused(){
            p.circle_filled(selected.center(),34.,color("mediaviewCaptionBg"));
            paint_icon(p,&mask!(ui,"player/player_play"),Rect::from_center_size(selected.center(),Vec2::splat(24.)),Color32::WHITE);
        }else{ui.ctx().request_repaint_after(Duration::from_millis(32));}
    }
    fn quality(&mut self,ui:&egui::Ui,area:Rect,levels:&[u32]){
        let left=area.left()+18.;
        let step=(area.width()-36.).max(1.)/(levels.len()-1)as f32;
        let hit=ui.interact(area,ui.scope_id().with("gif-quality"),Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if (hit.clicked()||hit.is_pointer_button_down_on())&&let Some(at)=hit.interact_pointer_pos(){
            let i=((at.x-left)/step).round().clamp(0.,(levels.len()-1)as f32)as usize;
            self.edit.quality=levels[i];
        }
        let p=ui.painter();
        let y=area.top()+5.5;
        for (i,&q) in levels.iter().enumerate(){
            let x=left+step*i as f32;
            let active=q==self.edit.quality;
            if i>0{p.hline(x-step+8.0..=x-8.,y,(2.,color("mediaviewPipPlaybackInactive")));}
            p.circle_filled(pos2(x,y),if active{5.5}else{3.5},color(if active{"mediaviewControlFg"}else{"mediaviewPipPlaybackInactive"}));
            let label=if q==0{tr("lng_video_quality_original","Исходное").to_owned()}else{format!("{q}p")};
            let text=p.layout_no_wrap(label,semibold(12.),color(if active{"mediaviewControlFg"}else{"mediaviewCaptionFg"}));
            p.galley(pos2((x-text.size().x/2.).min(area.right()-text.size().x).max(area.left()),area.top()+16.),text,Color32::WHITE);
        }
    }
    fn buttons(&mut self,ui:&egui::Ui,bar:Rect)->Option<bool>{
        let p=ui.painter();
        p.rect_filled(bar,24.,color("radialBg"));
        let font=semibold(14.);
        let profile=self.avatar.is_some();
        let (cancel,confirm)=(tr("lng_cancel","Отмена"),if profile {tr("lng_add","Добавить")}else{tr("lng_box_done","Готово")});
        let w=|s:&str|p.layout_no_wrap(s.into(),font.clone(),Color32::WHITE).size().x+44.;
        let mut widths=[w(cancel),48.,48.,if profile{0.}else{48.},w(confirm)];
        let available=bar.width()-4.;
        let sum=widths.iter().sum::<f32>();
        if sum>available{for width in &mut widths{*width*=available/sum;}}
        let step=((available-sum)/if profile{3.}else{4.}).max(0.);
        let mut left=bar.left()+2.;
        for (i,width) in widths.into_iter().enumerate(){
            if width==0. {continue;}
            let slot=Rect::from_min_size(pos2(left,bar.top()),vec2(width,48.));
            left+=step+width;
            let hit=ui.interact(slot,ui.scope_id().with(("gif-control",i)),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let active=i==2&&self.edit.mirror||i==3&&self.edit.gif;
            let fg=color(if active{"lightButtonFg"}else if hit.hovered(){"mediaviewPipControlsFgOver"}else{"mediaviewPipControlsFg"});
            if i==0||i==4{
                p.text(slot.center(),Align2::CENTER_CENTER,if i==0{cancel}else{confirm},font.clone(),color(if i==0{"mediaviewCaptionFg"}else{"lightButtonFg"}));
            }else{
                let icon=match i{1=>mask!(ui,"photo_editor/rotate"),2=>mask!(ui,"photo_editor/flip"),_=>mask!(ui,"photo_editor/gif")};
                let mut uv=Rect::from_min_max(Pos2::ZERO,pos2(1.,1.));
                if i==1{uv.min.x=1.;uv.max.x=0.;}
                p.image(icon.id(),Rect::from_center_size(slot.center(),Vec2::splat(24.)),uv,fg);
            }
            if hit.clicked(){
                match i{1=>self.edit.rotate(),2=>self.edit.flip(),3=>self.edit.gif=!self.edit.gif,_=>return Some(i==4)}
            }
        }
        None
    }
    pub fn show(&mut self,root:&egui::Ui,media:&DecodedMedia)->Option<bool>{
        let bounds=crate::ui::window::body_rect(root);
        let modal=join::dialog(root,"gif-editor").frame(egui::Frame::NONE)
            .backdrop_color(Color32::TRANSPARENT).show(root.ctx(),|ui|{
                let (r,_)=ui.allocate_exact_size(bounds.size(),Sense::hover());
                if let Some(parent)=&self.profile_background{
                    parent.paint(ui,r);
                }else{
                    let bg=self.backdrop.get_or_insert_with(||{
                        let thumb=image::imageops::thumbnail(&media.frames[0],48,48);
                        assets::load_image(ui.ctx(),"gif-editor-bg",image::imageops::blur(&thumb,6.))
                    });
                    paint_icon(ui.painter(),bg,r,Color32::WHITE);
                    ui.painter().rect_filled(r,0.,color("mediaviewBg"));
                }
                let levels=if self.avatar.is_some(){vec![]}else{self.edit.levels(media.width,media.height)};
                let bar=Rect::from_center_size(r.center_bottom()-vec2(0.,40.),vec2((r.width()-40.).clamp(48.,422.),48.));
                let below=bar.top()-12.-if self.avatar.is_some(){32.}else if levels.len()>1{38.}else{0.};
                let strip=Rect::from_min_size(pos2(bar.left()+11.,below-54.),vec2(bar.width()-22.,54.));
                self.time.show(ui,strip,media);
                (self.edit.start,self.edit.end,self.edit.cover)=(self.time.start,self.time.end,self.time.cover);
                if let Some((_,fps,rate))=&self.avatar {
                let estimate=crate::telegram::stickers::video::edit::estimate(self.edit.end-self.edit.start,*fps,*rate);
                let label=format!("~{}",crate::media::presentation::format_file_size(estimate));
                ui.painter().text(pos2(bar.right(),strip.top()-26.),Align2::RIGHT_CENTER,label,semibold(12.),color("mediaviewCaptionFg"));
                ui.painter().text(strip.center_bottom()+vec2(0.,23.),Align2::CENTER_CENTER,"Выберите кадр для миниатюры",egui::FontId::proportional(13.),color("mediaviewCaptionFg"));
            }
            if levels.len()>1{self.quality(ui,Rect::from_min_size(pos2(bar.left(),below+6.),vec2(bar.width(),32.)),&levels);}
                let area=Rect::from_min_max(r.min+Vec2::splat(20.),pos2(r.right()-20.,strip.top()-if self.avatar.is_some(){44.}else{45.}));
                if area.is_positive(){self.picture(ui,area,media);}
                self.buttons(ui,bar)
            });
        if modal.should_close(){Some(false)}
        else if root.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Enter)){Some(true)}
        else{modal.inner}
    }
}
