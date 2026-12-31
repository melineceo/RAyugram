//! Decode the last I420 frame once, on demand, for each visible track.
//! The rendering thread never owns the producer's lock during conversion.
use std::{collections::HashMap,time::Instant};
use eframe::egui::{self,Color32,ColorImage,Rect,TextureHandle,TextureOptions,vec2,pos2};
use ntgcalls::VideoRotation::*;
use crate::telegram::calls::{View,VideoKey,Frame};

#[derive(Default)]
pub(super) struct Video {
    textures:HashMap<VideoKey,(Instant,TextureHandle)>,
    pinned:Option<VideoKey>,
}

fn convert(bytes:&[u8],w:usize,h:usize,rotation:ntgcalls::VideoRotation,step:usize)->Option<ColorImage>{
    let stride=w.div_ceil(2);
    let plane=stride*h.div_ceil(2);
    if w==0||h==0||step==0||bytes.len()!=w*h+2*plane{return None}
    let (y,uv)=bytes.split_at(w*h);
    let (u,v)=uv.split_at(plane);
    let (cw,ch)=(w.div_ceil(step),h.div_ceil(step));
    let size=match rotation{
        VideoRotation90|VideoRotation270=>[ch,cw],
        _=>[cw,ch],
    };
    let mut pixels=vec![Color32::BLACK;cw*ch];
    let channel=|v:i32|((v+128)>>8).clamp(0,255) as u8;
    for row in 0..ch{
        let line=row*step;
        for x in 0..cw{
            let col=x*step;
            let luma=298*(i32::from(y[line*w+col])-16);
            let k=line/2*stride+col/2;
            let cb=i32::from(u[k])-128;
            let cr=i32::from(v[k])-128;
            let target=match rotation{
                VideoRotation0=>row*cw+x,
                VideoRotation90=>x*ch+ch-1-row,
                VideoRotation180=>cw*ch-1-(row*cw+x),
                VideoRotation270=>(cw-1-x)*ch+row,
            };
            pixels[target]=Color32::from_rgb(channel(luma+409*cr),channel(luma-100*cb-208*cr),channel(luma+516*cb));
        }
    }
    Some(ColorImage::new(size,pixels))
}

impl Video {
    fn draw(&mut self,ui:&egui::Ui,key:VideoKey,data:&Frame,area:Rect){
        if !area.is_positive() || !ui.is_rect_visible(area){return}
        let meta=&data.data.frame_data;
        let (w,h)=(meta.width as usize,meta.height as usize);
        if self.textures.get(&key).is_none_or(|(time,_)|*time!=data.at) {
            let target=(area.size().max_elem()*ui.ctx().pixels_per_point()).max(1.) as usize;
            let step=(w.max(h)/target).max(1);
            let Some(image)=convert(&data.data.data,w,h,meta.rotation,step) else{return};
            if let Some((time,texture))=self.textures.get_mut(&key){
                texture.set(image,TextureOptions::LINEAR);
                *time=data.at;
            }else{
                let texture=ui.ctx().load_texture("call-frame",image,TextureOptions::LINEAR);
                self.textures.insert(key,(data.at,texture));
            }
        }
        if let Some((_,texture))=self.textures.get(&key){
            let scale=(area.size()/texture.size_vec2()).min_elem();
            let dest=Rect::from_center_size(area.center(),texture.size_vec2()*scale);
            let uv=if key.local && !key.screen{Rect{min:pos2(1.,0.),max:pos2(0.,1.)}}
                else{Rect::from_min_max(pos2(0.,0.),pos2(1.,1.))};
            ui.painter().image(texture.id(),dest,uv,Color32::WHITE);
        }
    }

    pub fn show(&mut self,ui:&egui::Ui,view:&View,area:Rect)->bool{
        let mut frames=view.video.frames();
        self.textures.retain(|key,_|frames.iter().any(|(k,_)|k==key));
        if frames.is_empty(){self.pinned=None;return false;}
        if let Some(p)=self.pinned{
            if let Some(idx)=frames.iter().position(|(k,_)|*k==p){frames.swap(0,idx);}
            else{self.pinned=None;}
        }
        let count=frames.len();
        if self.pinned.is_some() || view.direct(){
            let (key,data)=&frames[0];
            self.draw(ui,*key,data,area);
            if self.pinned.is_some() && ui.interact(area,ui.scope_id().with("unpin"),egui::Sense::click()).double_clicked(){ self.pinned=None; }
            let width=(area.width()/4.).clamp(108.,200.);
            for (i,(key,data)) in frames.iter().skip(1).enumerate(){
                let rect=Rect::from_min_size(area.right_bottom()-vec2(width+14.,if view.direct(){98.}else{14.})-vec2(0.,(width*0.75+6.)*(i+1) as f32), vec2(width,width*0.75));
                self.draw(ui,*key,data,rect);
                if ui.interact(rect,ui.scope_id().with(key),egui::Sense::click()).clicked(){self.pinned=Some(*key);}
            }
        }else{
            let cols=(count as f32).sqrt().ceil() as usize;
            let rows=count.div_ceil(cols);
            let dim=area.size()/vec2(cols as f32,rows as f32);
            for (index,(key,data)) in frames.iter().enumerate(){
                let tile=Rect::from_min_size(area.min+dim*vec2((index%cols) as f32,(index/cols) as f32),dim).shrink(2.);
                self.draw(ui,*key,data,tile);
                if ui.interact(tile,ui.scope_id().with(key),egui::Sense::click()).double_clicked(){self.pinned=Some(*key);}
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn i420_video_respects_stride_orientation_and_colour(){
        let bytes=[16,235,16,235,16,235,128,128,128,128];
        let image=convert(&bytes,3,2,VideoRotation90,1).unwrap();
        assert_eq!(image.size,[2,3]);
        assert_eq!(image.pixels,[Color32::WHITE,Color32::BLACK,Color32::BLACK,Color32::WHITE,Color32::WHITE,Color32::BLACK]);
        let red=convert(&[82,90,240],1,1,VideoRotation0,1).unwrap();
        assert_eq!(red.pixels[0],Color32::from_rgb(255,1,0));
        assert!(convert(&bytes[..9],3,2,VideoRotation0,1).is_none());
    }
}
