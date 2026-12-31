use super::*;
use crate::ui::{chats::{self,album::Grid,ellipsize},paint_icon, scroll};
use std::collections::HashMap;

const WIDTH:f32=308.;
const SKIP:f32=10.;

#[derive(Default)]
pub(super) struct Preview{
    textures:HashMap<(usize,bool),egui::TextureHandle>,
    drag:Option<(usize,usize)>,
}

impl Preview{
    pub(super) fn reset(&mut self){*self=Self::default();}
    fn texture(&mut self,ui:&egui::Ui,i:usize,item:&Item,spoiler:bool)->Option<egui::TextureHandle>{
        let image=item.preview.as_deref()?;
        Some(self.textures.entry((i,spoiler)).or_insert_with(||{
            let thumb=if spoiler{
                let src=image::RgbaImage::from_fn(image.width() as _,image.height() as _,|x,y|
                    image::Rgba(image[(x as usize,y as usize)].to_srgba_unmultiplied()));
                let mini=image::DynamicImage::ImageRgba8(src).thumbnail(40,40).blur(2.).into_rgba8();
                egui::ColorImage::from_rgba_unmultiplied([mini.width() as _,mini.height() as _],mini.as_raw())
            }else{image.clone()};
            ui.ctx().load_texture("upload-preview",thumb,egui::TextureOptions::LINEAR)
        }).clone())
    }
}

struct Cell{
    i:usize,rect:Rect,corners:egui::CornerRadius,media:bool,single:bool,
}
pub(super) struct Layout{
    pub height:f32,
    cells:Vec<Cell>,
}

impl Layout{
    pub fn new(f:&Form)->Self{
        let mut y=0.;
        let mut cells=Vec::new();
        let ratios=|file:&Item|file.width.max(1) as f32/file.height.max(1) as f32;
        let parts=attachments::parts(&f.items,f.way);
        for part in parts{
            if part.album==Album::Media{
                let ratios:Vec<_>=f.items[part.range.clone()].iter().map(ratios).collect();
                let grid=Grid::attachment(&ratios);
                for (index,&rect) in grid.cells.iter().enumerate(){
                    cells.push(Cell{i:index+part.range.start,
                        rect:rect.translate(vec2(0.,y)),corners:grid.corners(rect,6.into()),media:true,single:false});
                }
                y+=grid.size.y+SKIP;
                continue
            }
            for i in part.range{
                let item=&f.items[i];
                let media=item.preview.is_some()&&f.way.photos&&(item.media()||item.kind==Kind::Animated);
                let h=if media{
                    let ratio=ratios(item);
                    if f.items.len()==1{
                        let w=(item.width as f32).clamp(20.,WIDTH);
                        (w/ratio).round().min((w*1.5).round()).clamp(36.,245.)
                    }else{(WIDTH/ratio).round().clamp(36.,1280.)}
                }else{64.};
                cells.push(Cell{i,rect:Rect::from_min_size(pos2(0.,y),vec2(WIDTH,h)),corners:6.into(),media,single:true});
                y+=h+SKIP;
            }
        }
        Self{height:(y-SKIP).max(0.),cells}
    }
    pub fn show(&self,ui:&mut egui::Ui,f:&mut Form,r:Rect)->Action{
        let mut body=ui.new_child(egui::UiBuilder::new().max_rect(r));
        body.set_clip_rect(r.intersect(ui.clip_rect()));
        let mut action=Action::None;
        let area=scroll::vertical(&body,"send-files-preview",false).max_height(r.height()).show(&mut body,|ui|{
            let (all,_)=ui.allocate_exact_size(vec2(r.width(),self.height),Sense::hover());
            let top=all.min+vec2(28.,0.);
            for c in &self.cells{
                let cell=c.rect.translate(top.to_vec2());
                if !ui.is_rect_visible(cell){continue}
                let i=c.i;
                let item=&f.items[i];
                let spoiler=c.media&&item.spoiler&&item.spoiler_allowed(f.way);
                let texture=f.preview.texture(ui,i,item,spoiler);
                let hit=ui.interact(cell,ui.scope_id().with(("attachment",i)),
                    if self.cells.len()>1{Sense::click_and_drag()}else{Sense::click()});
                if c.media{
                    let mut frame=cell;
                    if c.single{
                        ui.painter().rect_filled(cell,c.corners,color("windowBgOver"));
                        let ratio=item.width as f32/item.height.max(1) as f32;
                        let w=(cell.height()*ratio).round().clamp(1.,cell.width());
                        let h=(w/ratio).round().clamp(1.,cell.height());
                        frame=Rect::from_center_size(cell.center(),vec2(w,h));
                    }
                    if let Some(tex)=texture{
                        chats::paint_rounded_texture(ui.painter(),&tex,frame,c.corners);
                    }
                    if spoiler{particles(ui,frame);}
                    if matches!(item.kind,Kind::Video|Kind::Animated){
                        ui.painter().circle_filled(frame.center(),22.,color("videoPlayIconBg"));
                        paint_icon(ui.painter(),&mask!(ui,"history_file_play"),Rect::from_center_size(frame.center(),Vec2::splat(24.)),Color32::WHITE);
                    }
                    if item.high_quality()&&f.way.large{
                        paint_icon(ui.painter(),&svg!(ui,"menu/quality_hd"),
                            Rect::from_center_size(frame.left_bottom()+vec2(17.,-17.),Vec2::splat(24.)),Color32::WHITE);
                    }
                }else{
                    file_row(ui,cell,item,texture.as_ref());
                }
                if hit.clicked()&&c.media&&item.editable(){
                    action=Action::Load(Task::Edit(i));
                }
                if c.media&&item.editable(){hit.clone().on_hover_cursor(egui::CursorIcon::PointingHand);}
                if hit.drag_started(){
                    f.preview.drag=Some((i,i));
                }
                if let Some((_,to))=f.preview.drag.as_mut()
                    &&ui.input(|s|s.pointer.hover_pos()).is_some_and(|p|cell.contains(p)){
                    *to=i;
                    ui.painter().rect_stroke(cell.shrink(1.),c.corners,(2.,color("windowActiveTextFg")),egui::StrokeKind::Inside);
                }
                let (dots,remove)=controls(ui,cell,i,c.media);
                if remove{action=Action::Remove(i);}
                egui::Popup::menu(&dots).align(egui::RectAlign::LEFT_START).gap(0.)
                    .frame(chats::popup_frame().inner_margin(egui::Margin::symmetric(0,5)))
                    .show(|ui|item_menu(ui,f,i,&mut action));
                egui::Popup::context_menu(&hit).frame(chats::popup_frame().inner_margin(egui::Margin::symmetric(0,5)))
                    .show(|ui|item_menu(ui,f,i,&mut action));
            }
        });
        scroll::overlay(&body,&area,scroll::Kind::Dialogs);
        if !ui.input(|s|s.pointer.primary_down())&&let Some((from,to))=f.preview.drag.take()
            &&from!=to&&from<f.items.len()&&to<f.items.len(){
            let item=f.items.remove(from);
            f.items.insert(to,item);
            f.update();
            ui.ctx().request_repaint();
        }
        action
    }
}

fn file_row(ui:&egui::Ui,r:Rect,item:&Item,tex:Option<&egui::TextureHandle>){
    let image=Rect::from_min_size(r.min,Vec2::splat(64.));
    if let Some(tex)=tex{
        chats::paint_rounded_texture(ui.painter(),tex,image,6.into());
    }else{
        ui.painter().circle_filled(image.center(),28.,color("activeButtonBg"));
        paint_icon(ui.painter(),&mask!(ui,"history_file_document"),Rect::from_center_size(image.center(),Vec2::splat(36.)),color("activeButtonFg"));
    }
    let name=ellipsize(ui,&item.name,semibold(13.),r.width()-138.);
    ui.painter().text(r.min+vec2(74.,16.),Align2::LEFT_CENTER,name,semibold(13.),color("windowBoldFg"));
    let size=if item.caption.text.is_empty(){crate::ui::settings_storage::size(item.bytes)}
        else{ellipsize(ui,&item.caption.text,FontId::proportional(13.),r.width()-74.)};
    ui.painter().text(r.min+vec2(74.,46.),Align2::LEFT_CENTER,size,FontId::proportional(13.),color("windowSubTextFg"));
}

fn controls(ui:&egui::Ui,cell:Rect,i:usize,media:bool)->(egui::Response,bool){
    let at=cell.right_top()+vec2(-5.,5.);
    let small=cell.width()<58.;
    let size=if small{vec2(30.,50.)}else{vec2(48.,26.)};
    if media{ui.painter().rect_filled(Rect::from_min_size(at-vec2(size.x,0.),size),13.,color("videoPlayIconBg"));}
    let positions=if !media{[at+vec2(-43.,13.),at+vec2(-12.,13.)]}
        else if small{[at+vec2(-15.,13.),at+vec2(-15.,37.)]}
        else{[at+vec2(-34.,13.),at+vec2(-12.,13.)]};
    let draw=|n:usize,name:&str,tex:egui::TextureHandle|{
        let point=positions[n];
        let hit=ui.interact(Rect::from_center_size(point,vec2(22.,24.)),ui.scope_id().with((i,name)),Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let fg=if media{Color32::WHITE}else{color(if hit.hovered(){"menuIconFgOver"}else{"menuIconFg"})};
        paint_icon(ui.painter(),&tex,Rect::from_center_size(point,Vec2::splat(24.)),fg);
        hit
    };
    (draw(0,"more",svg!(ui,"send_media/send_media_more")),
        draw(1,"remove",svg!(ui,"send_media/send_media_cross")).clicked())
}

fn item_menu(ui:&mut egui::Ui,f:&mut Form,i:usize,action:&mut Action){
    let file=&mut f.items[i];
    let metadata=if f.way.photos{!file.media()}else{!file.sticker()};
    let editor=file.editable()&&f.way.photos;
    let spoiler=file.spoiler_allowed(f.way);
    let width=view::menu_width(ui,if spoiler{229.}else{205.},&[
        (true,"Заменить вложение",17.),(editor,"Редактировать фото",17.),
        (metadata,"Переименовать файл",17.),(spoiler,"Скрыть под спойлер",42.)]);
    ui.set_width(width);
    ui.spacing_mut().item_spacing.y=0.;
    if chats::menu_row(ui,Some(&mask!(ui,"chat/input_replace")),"Заменить вложение",color("windowFg")).clicked(){
        *action=Action::Load(Task::Replace(i)); ui.close();
    }
    if editor&&chats::menu_row(ui,Some(&mask!(ui,"mediaview/draw")),"Редактировать фото",color("windowFg")).clicked(){
        *action=Action::Load(Task::Edit(i));ui.close();
    }
    if metadata{
        if chats::menu_row(ui,Some(&mask!(ui,"menu/edit")),"Переименовать файл",color("windowFg")).clicked(){
            *action=Action::Rename(i);ui.close();
        }
        if chats::menu_row(ui,Some(&mask!(ui,"menu/caption_show")),"Изменить подпись",color("windowFg")).clicked(){
            *action=Action::Caption(i);ui.close();
        }
    }
    if spoiler && view::toggle(ui,mask!(ui,"menu/spoiler_on"),"Скрыть под спойлер",file.spoiler){
        file.spoiler=!file.spoiler;
    }
}

pub(super) fn particles(ui:&egui::Ui,r:Rect){
    crate::ui::spoiler::fill(ui.painter(), r.shrink(1.), crate::ui::spoiler::Kind::Image, Color32::WHITE);
}
