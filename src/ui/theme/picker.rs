//! HSL for constrained theme accents and HSV + alpha for palette entries.
use super::{accent, color, package::hex, semibold};
use crate::ui::{appearance::input_menu,channel_settings::modal_footer_button,passcode_lock::select_all, window};
use eframe::egui::{self,Align2,Color32,FontId,Rect,Vec2,Sense,Id,Ui,pos2,vec2};

#[derive(Clone)]
pub(crate) struct Editor {
    limits:Option<(i32,i32)>,
    original:Color32,
    pub(crate) value:Color32,
    h:[i32;3],
    rgb:[u8;3],
    alpha:u8,
    input:[String;7],
    first:bool,
    field:Option<(i32,egui::TextureHandle)>,
}
fn color24(n:u32,a:u8)->Color32 {
    let [_,r,g,b]=n.to_be_bytes();Color32::from_rgba_unmultiplied(r,g,b,a)
}
fn rgb(c:[u8;3])->u32{u32::from_be_bytes([0,c[0],c[1],c[2]])}
fn percent(v:i32)->i32{(v*100+127)/255}
fn byte(v:i32)->i32{(v*255+50)/100}
fn pick(ui:&mut Ui,r:Rect,id:Id)->Option<Vec2>{
    let response=ui.interact(r,id,Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Crosshair);
    if response.is_pointer_button_down_on() || response.clicked() || response.secondary_clicked() || response.dragged() {
        let p=response.interact_pointer_pos()?;
        let d=(p-r.min)/(r.size()-Vec2::splat(1.)).max(Vec2::splat(1.));
        Some(d.clamp(Vec2::ZERO,Vec2::splat(1.)))
    }else{None}
}
pub(crate) fn checker(ui:&Ui,r:Rect){
    ui.painter().rect_filled(r,0.,Color32::WHITE);
    for y in 0..(r.height()/6.).ceil() as usize {
        for x in (y%2..(r.width()/6.).ceil() as usize).step_by(2){
            ui.painter().rect_filled(r.intersect(Rect::from_min_size(r.min+vec2(6.*x as f32,6.*y as f32),Vec2::splat(6.))),0.,Color32::from_gray(205));
        }
    }
}
impl Editor {
    pub(super) fn accent(rgb:u32,limits:(i32,i32))->Self{Self::new(color24(rgb,255),Some(limits))}
    pub(crate) fn rgba(c:Color32)->Self{Self::new(c,None)}
    fn new(c:Color32,limits:Option<(i32,i32)>)->Self{
        let mut result=Self{limits,original:c,value:c,h:[0;3],rgb:[0;3],alpha:255,input:Default::default(),first:true,field:None};
        result.set_color(c);
        result
    }
    fn set_color(&mut self,c:Color32){
        let [r,g,b,a]=c.to_srgba_unmultiplied();
        self.alpha=if self.limits.is_none(){a}else{255};
        self.set_rgb([r,g,b]);
    }
    fn set_rgb(&mut self,channels:[u8;3]){
        self.rgb=channels;
        self.h=if self.limits.is_some(){accent::hsl(rgb(self.rgb))}else{accent::to_hsv(rgb(self.rgb))};
        self.h[0]=self.h[0].max(0);
        if let Some((l,h))=self.limits && !(l..=h).contains(&self.h[2]){
            self.h[2]=self.h[2].clamp(l,h);self.convert();return;
        }
        self.update_fields()
    }
    fn convert(&mut self){
        let [_,r,g,b]=if let Some((l,h))=self.limits{
            self.h[2]=self.h[2].clamp(l,h);accent::hsl_rgb(self.h)
        }else{accent::from_hsv(self.h)}.to_be_bytes();
        self.rgb=[r,g,b]; self.update_fields()
    }
    fn update_fields(&mut self){
        self.value=color24(rgb(self.rgb),self.alpha);
        self.input=[self.h[0].to_string(),percent(self.h[1]).to_string(),percent(self.h[2]).to_string(),
            self.rgb[0].to_string(),self.rgb[1].to_string(),self.rgb[2].to_string(),hex(self.value)];
    }
    fn change(&mut self,index:usize){
        let mut text=self.input[index].clone();
        if index==6{
            text.retain(|ch|ch.is_ascii_hexdigit());
            text.truncate(if self.limits.is_some(){6}else{8});
            if (text.len()==6||text.len()==8) && let Ok(n)=u32::from_str_radix(&text,16) {
                let n=if text.len()==6{(n<<8)|255}else{n};
                let [r,g,b,a]=n.to_be_bytes();self.alpha=a;self.set_rgb([r,g,b]);
            }
        }else{
            text.retain(|ch|ch.is_ascii_digit());
            if let Ok(n)=text.parse::<i32>(){
                let max=match index{0=>359,1|2=>100,_=>255};
                let n=n.min(max);
                text=n.to_string();
                if index<=2{
                    self.h[index]=if index==0{n}else{byte(n)};
                    self.convert();
                }else{
                    self.rgb[index-3]=n as u8;
                    self.set_rgb(self.rgb);
                }
            }
        }
        self.input[index]=text;
    }
    fn grid(&mut self,ui:&mut Ui,r:Rect,id:Id){
        let accent=self.limits.is_some();
        if let Some(d)=pick(ui,r,id.with("palette")){
            if accent{
                self.h[0]=(d.x*359.).round() as i32;
                self.h[1]=((1.-d.y)*255.).round() as i32;
            }else{
                self.h[1]=(d.x*255.).round() as i32;
                self.h[2]=((1.-d.y)*255.).round() as i32;
            }
            self.convert();
        }
        let key=if accent{self.h[2]}else{self.h[0]};
        if self.field.as_ref().is_none_or(|(k,_)|*k!=key){
            let mut pixels=Vec::with_capacity(256*256);
            for y in 0..=255 {for x in 0..=255 {
                let n=if accent{accent::hsl_rgb([x*360/256,255-y,key])}
                else{accent::from_hsv([key,x,255-y])};
                pixels.push(color24(n,255));
            }}
            self.field=Some((key,ui.ctx().load_texture("theme-color-grid",egui::ColorImage::new([256,256],pixels),egui::TextureOptions::LINEAR)));
        }
        ui.painter().image(self.field.as_ref().unwrap().1.id(),r,Rect::from_min_size(pos2(0.,0.),vec2(1.,1.)),Color32::WHITE);
        let (x,y)=if accent{(self.h[0] as f32/359.,self.h[1])}else{(self.h[1] as f32/255.,self.h[2])};
        let c=r.min+(r.size()-Vec2::splat(1.))*vec2(x,1.-y as f32/255.);
        let [red,green,blue]=self.rgb;
        let light=299*red as i32+587*green as i32+114*blue as i32;
        ui.painter().circle_stroke(c,5.5,(1.,if light>153000{Color32::BLACK}else{Color32::WHITE}));
    }
    fn strip(&mut self,ui:&mut Ui,r:Rect,id:Id,hue:bool){
        if let Some(d)=pick(ui,r,id){
            if hue{self.h[0]=((1.-d.y)*359.).round() as i32;}
            else if let Some((l,h))=self.limits{self.h[2]=l+((h-l) as f32*d.x).round() as i32;}
            else{self.alpha=(255.*d.x).round() as u8;}
            self.convert();
        }
        if !hue && self.limits.is_none(){checker(ui,r);}
        let count=if hue{r.height()}else{r.width()}.round().max(2.) as i32;
        for i in 0..count{
            let at=i as f32/(count-1) as f32;
            let (part,c)=if hue{
                (Rect::from_min_size(r.min+vec2(0.,i as f32),vec2(r.width(),1.)),color24(accent::from_hsv([((1.-at)*359.).round() as i32,255,255]),255))
            }else{
                let c=if let Some((l,h))=self.limits{
                    color24(accent::hsl_rgb([self.h[0],self.h[1],l+((h-l) as f32*at).round() as i32]),255)
                }else{color24(rgb(self.rgb),(at*255.).round() as u8)};
                (Rect::from_min_size(r.min+vec2(i as f32,0.),vec2(1.,r.height())),c)
            };
            ui.painter().rect_filled(part,0.,c);
        }
        let part=if hue {1.-self.h[0] as f32/359.}
            else if let Some((l,h))=self.limits{(self.h[2]-l) as f32/(h-l) as f32}
            else{self.alpha as f32/255.};
        for edge in [false,true]{
            let sign=if edge{1.}else{-1.};
            let (tip,d,b)=if hue{
                (pos2(if edge{r.right()}else{r.left()},r.top()+r.height()*part),vec2(sign*6.,0.),vec2(0.,3.))
            }else{
                (pos2(r.left()+r.width()*part,if edge{r.bottom()}else{r.top()}),vec2(0.,sign*6.),vec2(3.,0.))
            };
            ui.painter().add(egui::Shape::convex_polygon(vec![tip,tip+d+b,tip+d-b],color("windowBgActive"),egui::Stroke::NONE));
        }
    }
    fn fields(&mut self,ui:&mut Ui,r:Rect,id:Id){
        let accent=self.limits.is_some();
        let w=r.width();
        let x=r.right()-if accent{70.}else{53.};
        let (n,cols)=if accent{("L",6)}else{("B",8)};
        for (i,letter) in ["H","S",n,"R","G","B","#"].into_iter().enumerate(){
            let y=r.top()+[94.,121.,148.,188.,215.,242.,272.][i];
            let left=if i==6{r.left()}else{x};
            let key=id.with(("color-field",i));
            let p=ui.painter();
            p.text(pos2(left,y),Align2::LEFT_CENTER,letter,FontId::proportional(14.),color("windowSubTextFg"));
            if i<=2{p.text(pos2(r.right(),y),Align2::RIGHT_CENTER,if i==0{"°"}else{"%"},FontId::proportional(13.),color("windowSubTextFg"));}
            let width=if i<=2{w-(left-r.left())-24.}else{r.right()-left-14.};
            let field=Rect::from_min_size(pos2(left+14.,y-12.),vec2(width,24.));
            let limit=if i==6{cols}else{3};
            let hit=ui.put(field,egui::TextEdit::singleline(&mut self.input[i]).id(key).frame(egui::Frame::NONE).font(FontId::proportional(13.)).char_limit(limit).margin(egui::Margin::symmetric(2,3)).desired_width(field.width()));
            if i==6 && self.first{hit.request_focus();select_all(ui,key,&self.input[i]);self.first=false;}
            if hit.changed() || input_menu::show(&hit,&mut self.input[i],limit){self.change(i);}
            if hit.lost_focus(){self.update_fields();}
            let on=hit.has_focus();
            ui.painter().rect_filled(Rect::from_min_max(pos2(left,y+12.),pos2(r.right(),y+if on{14.}else{13.})),0.,
                if on{color("windowActiveTextFg")}else{color("windowFg").gamma_multiply(0.12)});
        }
    }
    pub(crate) fn show(&mut self,ctx:&egui::Context,id:Id,title:&str,offset:Vec2)->Option<Option<Color32>>{
        let size=ctx.content_rect().size();
        let width=390f32.min((size.x-10.).max(220.));
        let height=407f32.min((size.y-34.).max(120.));
        let mut result=None;
        let modal=egui::Modal::new(id)
          .area(egui::Modal::default_area(id).anchor(Align2::CENTER_CENTER,window::dialog_offset(ctx)+offset))
          .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
          .backdrop_color(color("layerBg"))
          .show(ctx,|ui|{
            ui.set_width(width);
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            let top=ui.allocate_exact_size(vec2(width,48.),Sense::hover()).0;
            ui.painter().text(top.min+vec2(24.,24.),Align2::LEFT_CENTER,title,semibold(16.),color("boxTitleFg"));
            egui::ScrollArea::vertical().max_height(height-102.).auto_shrink([false,false]).show(ui,|ui|{
                let area=ui.allocate_exact_size(vec2(width,305.),Sense::hover()).0;
                let accent=self.limits.is_some();
                let left=area.left()+if accent{27.}else{24.};
                let y=area.top()+10.;
                let right=area.right()-if accent{27.}else{24.};
                let field=right-if accent{70.}else{53.};
                let end=field-if accent{10.}else{39.};
                self.grid(ui,Rect::from_min_max(pos2(left,y),pos2(end,y+256.)),id);
                if !accent{self.strip(ui,Rect::from_min_size(pos2(end+10.,y),vec2(19.,256.)),id.with("hue"),true);}
                self.strip(ui,Rect::from_min_max(pos2(left,y+266.),pos2(end,y+285.)),id.with("alpha"),false);
                let preview=Rect::from_min_max(pos2(field,y),pos2(right,y+68.));
                checker(ui,preview);
                let bottom=Rect::from_min_max(preview.left_center(),preview.max);
                if pick(ui,bottom,id.with("original")).is_some(){self.set_color(self.original);}
                ui.painter().rect_filled(Rect::from_min_max(preview.min,preview.right_center()),0.,self.value);
                ui.painter().rect_filled(bottom,0.,self.original);
                self.fields(ui,Rect::from_min_max(pos2(if accent{field}else{end+10.},y),pos2(right,y+285.)),id);
            });
            let footer=ui.allocate_exact_size(vec2(width,54.),Sense::hover()).0;
            let (save,x)=modal_footer_button(ui,footer,footer.right()-10.,"Сохранить",true);
            let cancel=modal_footer_button(ui,footer,x-6.,"Отмена",true).0;
            if save||ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Enter)){result=Some(Some(self.value));}
            else if cancel{result=Some(None);}
        });
        if modal.should_close(){Some(None)}else{result}
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn accent_limits_and_alpha_are_mode_specific(){
        let mut a=Editor::accent(0x5288c1,(64,255));
        assert_eq!(a.input[6],"5288c1");
        a.input[6]="000000".into();a.change(6);
        assert_eq!(a.value,Color32::from_gray(64));
        assert_eq!(a.alpha,255);
        let mut p=Editor::rgba(Color32::WHITE);
        p.input[6]="ff000080".into();p.change(6);
        assert_eq!(p.value,Color32::from_rgba_unmultiplied(255,0,0,128));
        p.set_color(p.original);
        assert_eq!(p.value,Color32::WHITE);
    }
}
