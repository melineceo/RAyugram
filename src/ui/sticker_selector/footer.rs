//! StickersListFooter. The settings slot stays fixed outside the scrollable strip.
use super::{*,super::{grid,packs}};
use eframe::egui::{Ui,vec2};
use crate::ui::{assets,channel_tools::resource};

const STEP:f32=30.;
const INSET:f32=2.;

impl Library{
    pub(super) fn footer(&mut self,ui:&mut Ui,mut r:Rect,chat:i64,gif:bool,send:bool){
        let id=ui.scope_id().with(("document-tabs",chat,gif,send));
        ui.painter().rect_filled(r,0.,palette_color("emojiPanCategories"));
        if !gif && send{
            let slot=Rect::from_min_size(r.min+vec2(INSET,0.),vec2(STEP,r.height()));
            let open=ui.interact(slot,id.with("settings"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let icon=assets::load_adaptive_mask(ui.ctx(),"stickers-settings",resource!("emoji/emoji_settings"));
            assets::paint_icon(ui.painter(),&icon,Rect::from_center_size(slot.center(),Vec2::splat(24.)),
                palette_color(if open.hovered(){"emojiSubIconFgActive"}else{"emojiIconFg"}));
            if open.clicked(){packs::settings(ui);}
            r.min.x+=STEP;
        }
        let has_clock=gif||!self.recent.is_empty()||self.items(Shelf::Favorites).is_some_and(|v|!v.is_empty());
        let icons=if gif{self.items(Shelf::GifSections).map_or(0,<[Item]>::len)}else{self.sets.len()};
        let offset=usize::from(has_clock);
        let active=if gif{
            if self.gif_query.active(){None}
            else if let Some(id)=self.gif_section{self.items(Shelf::GifSections).and_then(|v|v.iter().position(|i|i.doc.id()==id)).map(|n|n+1)}
            else{Some(0)}
        }else if self.sticker_query.active(){None}
        else{Some(self.sets.iter().position(|s|s.key==self.active).map_or(0,|n|n+offset))};
        let changed=ui.ctx().data_mut(|data|{
            let old=data.get_temp::<Option<usize>>(id);
            data.insert_temp(id,active);
            old!=Some(active)
        });
        let mut child=ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(id));
        child.shrink_clip_rect(r);
        child.spacing_mut().item_spacing=Vec2::ZERO;
        let mut strip=egui::ScrollArea::horizontal().auto_shrink([false,false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).id_salt("scroll");
        if changed && let Some(index)=active{
            let x=INSET+(index as f32+0.5)*STEP;
            strip=strip.horizontal_scroll_offset((x-r.width()/2.).max(0.));
        }
        strip.show(&mut child,|ui|{
            let start=ui.next_widget_position()+vec2(INSET,0.);
            ui.allocate_space(vec2((icons+offset) as f32*STEP+INSET*2.,r.height()));
            for i in 0..icons+offset{
                let slot=Rect::from_min_size(start+vec2(i as f32*STEP,0.),vec2(STEP,r.height()));
                if !ui.is_rect_visible(slot){continue;}
                if has_clock && i==0{
                    if grid::category_icon(ui,slot,id.with("recent"),0,active==Some(0)){
                        if gif{self.cancel_inline_gifs();}
                        else{self.sticker_query=Default::default();self.sticker_jump=Some(Shelf::Recent);}
                        ui.ctx().request_repaint();
                    }
                    continue;
                }
                let index=i-offset;
                let item=if gif{
                    self.pages[&Shelf::GifSections].get(index).cloned()
                }else{
                    let key=self.sets[index].key;
                    if self.requests.len()<3{self.request(key);}
                    self.items(key).and_then(|items|items.first()).cloned()
                };
                let hit=ui.interact(slot,id.with(("doc",i)),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                if active==Some(i)||hit.hovered(){
                    ui.painter().rect_filled(Rect::from_center_size(slot.center(),Vec2::splat(28.)),8.,palette_color("windowBgRipple"));
                }
                if let Some(ref item)=item{
                    let cell=Rect::from_center_size(slot.center(),Vec2::splat(24.));
                    let animate=crate::ui::power::effective(ui.ctx()).panel_stickers;
                    if !self.paint_preview(ui,item,cell,animate,palette_color("windowFg"))
                        && gif && let Some(code)=super::super::emoji::index_of(&item.emoji){
                        super::super::emoji::paint_emoji(ui.painter(),code,cell.shrink(2.),Color32::WHITE);
                    }
                }
                if hit.clicked(){
                    if gif{
                        self.gif_query=Default::default();
                        self.gif_section=item.map(|i|i.doc.id());
                        self.gif_reset=true;
                    }else{
                        self.sticker_query=Default::default();
                        self.sticker_jump=Some(self.sets[index].key);
                    }
                    ui.ctx().request_repaint();
                }
            }
        });
    }
}
