//! Color picker (EmojiColorPicker and Core::Settings::lookupEmojiVariant).
use super::*;
use std::collections::BTreeMap;
use crate::telegram::settings_security::labels::tr;

#[derive(Default)]
pub(super) struct State {
    values:BTreeMap<String,u8>,
    dirty:bool,
    picker:Option<Picker>,
}

#[derive(Clone,Copy)]
struct Picker {
    variants:&'static [u32;6],
    source:Rect,
    all:bool,
    fraction:f32,
    size:Vec2,
}

impl State {
    pub fn load(values:&BTreeMap<String,u8>)->Self {
        Self{values:values.clone(),..Default::default()}
    }
    pub fn changed(&mut self)->Option<&BTreeMap<String,u8>> {
        std::mem::take(&mut self.dirty).then_some(&self.values)
    }
    pub fn close(&mut self){self.picker=None;}
    pub fn shown(&self)->bool{self.picker.is_some()}
    fn choice(&self,items:&[u32;6])->Option<u32>{
        let key=emoji::text(items[0])?;
        let which=*self.values.get(key).or_else(||self.values.get(""))?;
        items.get(which as usize).copied()
    }
    pub fn display(&self,id:u32)->u32{
        emoji::variants(id).and_then(|v|self.choice(v)).unwrap_or(id)
    }
    fn select(&mut self,items:&[u32;6],variant:u8,all:bool)->Option<u32>{
        let &id=items.get(variant as usize)?;
        let key=if all {
            self.values.clear();
            ""
        }else{emoji::text(items[0])?};
        self.values.insert(key.to_string(),variant);
        self.dirty=true;
        (!all).then_some(id)
    }
    pub fn header(&mut self,ui:&mut egui::Ui,rect:Rect,cell:Vec2){
        let skin = crate::ui::assets::load_adaptive_mask(
            ui.ctx(), "emoji-skin", crate::ui::channel_tools::resource!("emoji/emoji_skin"));
        let response=ui.interact(rect,ui.scope_id().with("all-emoji-colors"),Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let over=response.hovered() || self.picker.is_some_and(|p|p.all);
        if over {ui.painter().circle_filled(rect.center(),12.,palette_color("windowBgOver"));}
        crate::ui::paint_icon(ui.painter(),&skin,rect,palette_color(if over{"smallCloseIconFgOver"}else{"smallCloseIconFg"}));
        if response.clicked() && let Some(variants)=emoji::index_of("👋").and_then(emoji::variants) {
            self.picker=if self.picker.is_some(){None}else{
                Some(Picker{variants,source:rect,all:true,fraction:1.,size:cell})
            };
        }
    }
    // The first press asks for a tone. After choosing it, a short click inserts
    // the saved variant and a 500 ms hold reopens the picker.
    pub fn press(&mut self,ui:&egui::Ui,response:&egui::Response,id:u32,column:usize,columns:usize)->bool{
        if self.shown(){return false;}
        if let Some(variants)=emoji::variants(id) {
            let known=self.choice(variants).is_some();
            let pressed=response.is_pointer_button_down_on() && ui.input(|i|i.pointer.primary_down());
            let start_id=response.id.with("tone-press");
            if pressed{
                let now=ui.input(|i|i.time);
                let start=ui.ctx().data_mut(|d|*d.get_temp_mut_or_insert_with(start_id,||now));
                if !known || now-start>=0.5 {
                    self.picker=Some(Picker{variants,source:response.rect,all:false,
                        fraction:column as f32/(columns.saturating_sub(1).max(1) as f32),size:response.rect.size()});
                    ui.ctx().data_mut(|d|d.remove::<f64>(start_id));
                    ui.ctx().request_repaint();
                }else{
                    ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((0.5-(now-start)).max(0.)));
                }
                return false;
            }
            ui.ctx().data_mut(|d|d.remove::<f64>(start_id));
            if response.clicked() && !known{
                self.picker=Some(Picker{variants,source:response.rect,all:false,
                    fraction:column as f32/(columns.saturating_sub(1).max(1) as f32),size:response.rect.size()});
                return false;
            }
        }
        response.clicked()
    }

    pub fn paint(&mut self,ui:&mut egui::Ui,panel:Rect)->Option<u32>{
        let target=self.picker?;
        let label=if target.all{21.}else{0.};
        let size=egui::vec2(target.size.x*6.+33.,target.size.y+16.+label);
        let x=panel.left()+((panel.width()-size.x-20.)*target.fraction).round()+10.;
        let mut y=target.source.top()-size.y-2.;
        if y<panel.top()+HEADER_HEIGHT {y=target.source.bottom()+2.;}
        let screen=ui.ctx().content_rect();
        let rect=Rect::from_min_size(egui::pos2(
            x.clamp(screen.left(),(screen.right()-size.x).max(screen.left())),
            y.clamp(screen.top(),(screen.bottom()-size.y).max(screen.top()))),size);
        let point=ui.input(|i|i.pointer.interact_pos());
        if ui.input(|i|i.pointer.any_pressed()) && point.is_some_and(|p|!rect.contains(p)&&!target.source.contains(p)){
            self.close();
            return None;
        }
        let r=egui::Area::new(ui.scope_id().with(("emoji-color",target.variants[0],target.all)))
            .order(egui::Order::Foreground).fixed_pos(rect.min).default_size(size).movable(false)
            .fade_in(crate::ui::power::interface_duration(ui.ctx(),0.1)>0.)
            .show(ui.ctx(),|ui|{
                ui.set_min_size(size);
                let painter=ui.painter().clone();
                painter.add(egui::Shape::Rect(egui::epaint::RectShape::filled(
                    rect.expand(3.),10.,Color32::from_black_alpha(42)).with_blur_width(9.)));
                painter.rect_filled(rect,8.,palette_color("emojiPanBg"));
                if target.all{
                    painter.text(rect.center_top()+egui::vec2(0.,6.),egui::Align2::CENTER_TOP,
                        tr("lng_emoji_color_all","Выбрать цвет для всех эмодзи"),egui::FontId::proportional(12.),palette_color("windowSubTextFg"));
                }
                let origin=rect.min+egui::vec2(8.,8.+label);
                painter.rect_filled(Rect::from_min_size(origin+egui::vec2(target.size.x+8.,0.),egui::vec2(1.,target.size.y)),0.,palette_color("shadowFg"));
                let mut choice=None;
                for (i,&id) in target.variants.iter().enumerate(){
                    let r=Rect::from_min_size(origin+egui::vec2(i as f32*target.size.x+if i==0{0.}else{17.},0.),target.size);
                    let response=ui.interact(r,ui.scope_id().with(i),Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if response.hovered() || point.is_some_and(|pos|r.contains(pos)){
                        painter.rect_filled(Rect::from_center_size(r.center(),AREA),8.,palette_color("windowBgOver"));
                    }
                    emoji::paint_emoji(&painter,id,Rect::from_center_size(r.center(),Vec2::splat(EMOJI_SIZE_LARGE)),Color32::WHITE);
                    if response.clicked() || (ui.input(|data|data.pointer.primary_released())
                        && point.is_some_and(|pos|r.contains(pos))
                        && ui.input(|data|data.pointer.press_origin()).is_some_and(|p|target.source.contains(p))) {
                        choice=Some(i as u8);
                    }
                }
                choice
            });
        if let Some(index)=r.inner{
            self.close();
            return self.select(target.variants,index,target.all);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn global_choice_is_inherited_and_can_be_overridden_per_emoji(){
        let mut tones=State::default();
        let wave=emoji::variants(emoji::index_of("👋").unwrap()).unwrap();
        let thumb=emoji::variants(emoji::index_of("👍🏻").unwrap()).unwrap();
        assert_eq!(tones.choice(thumb),None);
        assert_eq!(tones.select(wave,2,true),None);
        assert_eq!(tones.display(thumb[0]),thumb[2]);
        assert_eq!(tones.select(thumb,4,false),Some(thumb[4]));
        assert_eq!(tones.display(wave[0]),wave[2]);
        assert_eq!(tones.display(thumb[2]),thumb[4]);
        let mut restored=State::load(tones.changed().unwrap());
        assert!(tones.changed().is_none());
        assert_eq!(restored.display(thumb[0]),thumb[4]);
        restored.select(wave,0,true);
        assert_eq!(restored.choice(thumb),Some(thumb[0]));
        assert_eq!(restored.display(thumb[3]),thumb[0]);
        assert_eq!(restored.changed().unwrap().len(),1);
    }
}
