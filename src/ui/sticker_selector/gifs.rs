use super::{*, super::{avatar,EmojiSearch,IconGroup}};
use eframe::egui::{pos2,vec2};
use crate::ui::scroll;
use crate::telegram::settings_security::labels::tr;

impl Library{
    pub(super) fn gif_body(&mut self,ui:&mut egui::Ui,chat:i64,body:Rect,groups:&[IconGroup],send:bool){
        let mut state=std::mem::take(&mut self.gif_query);
        state.loading=self.gifs.loading;
        let mut container=ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt(("gif-panel",chat,send)));
        container.shrink_clip_rect(body);
        container.spacing_mut().item_spacing=Vec2::ZERO;
        let mut scroll=scroll::vertical(&container,"gif-documents",false).max_height(body.height()).auto_shrink([false,false]);
        if std::mem::take(&mut self.gif_reset){scroll=scroll.vertical_scroll_offset(0.);}
        let mut retry=false;
        self.gifs.visible_tiles.clear();
        let response=scroll.show(&mut container,|ui|{
            let mut field=Rect::from_min_size(ui.next_widget_position(),body.size()-vec2(3.,0.));
            if avatar::search_field(ui,&mut state,groups,self,&mut field,"gif-query",vec2(8.,10.)){
                self.gif_section=None;
            }
            ui.allocate_space(vec2(body.width(),53.));
            let query=self.gif_filter(&state,groups);
            if self.gifs.changed(chat,&query,Instant::now(),&mut self.commands){
                self.gif_reset=true;
                ui.ctx().request_repaint();
            }
            if query.is_empty(){
                self.request(Shelf::Gifs);
                if let Some(error)=self.errors.get(&Shelf::Gifs){
                    ui.label(error);
                    if ui.button(tr("lng_retry","Повторить")).clicked(){self.errors.remove(&Shelf::Gifs);}
                }else if let Some(items)=self.pages.get(&Shelf::Gifs){
                    if items.is_empty(){
                        ui.painter().text(body.center(),egui::Align2::CENTER_CENTER,tr("lng_gifs_no_saved","Нет сохранённых GIF"),egui::FontId::proportional(13.),palette_color("emojiPanHeaderFg"));
                    }
                    let widths=items.iter().map(|item|{
                        let (w,h,_)=item.video_size();
                        mosaic::natural(w,h)
                    });
                    for (index,slot) in mosaic::visible(ui,body.width(),widths){
                        let item=self.pages[&Shelf::Gifs][index].clone();
                        self.gif_cell(ui,slot,chat,Some(item),None,send);
                    }
                }
            }else{
                let widths=self.gifs.gifs.iter().map(|gif|(gif.ratio*96.)as i32);
                for (index,slot) in mosaic::visible(ui,body.width(),widths){
                    let gif=self.gifs.gifs[index].clone();
                    self.gif_cell(ui,slot,chat,gif.document.clone(),Some(&gif),send);
                }
                if let Some(error)=&self.gifs.error{
                    ui.label(error);
                    retry=ui.button(tr("lng_retry","Повторить")).clicked();
                }else if self.gifs.empty(){
                    let center=pos2(body.center().x,ui.next_widget_position().y+(body.height()-53.)*0.5);
                    ui.painter().text(center,egui::Align2::CENTER_CENTER,tr("lng_inline_bot_no_results","Ничего не найдено"),egui::FontId::proportional(13.),palette_color("emojiPanHeaderFg"));
                }
            }
            ui.add_space(9.);
        });
        scroll::overlay(&container,&response,scroll::Kind::Dialogs);
        // GifsListWidget::checkLoadMore requests at one viewport from the end.
        let near_end=response.state.clamped_offset().y+2.*response.inner_rect.height()>response.content_size.y;
        self.gifs.advance(ui,Instant::now(),near_end,retry,&mut self.commands);
        self.gif_query=state;
    }
    fn gif_filter(&self,state:&EmojiSearch,groups:&[IconGroup])->String{
        if let Some(id)=self.gif_section && let Some(item)=self.items(Shelf::GifSections).and_then(|list|list.iter().find(|item|item.doc.id()==id)){
            return item.emoji.clone();
        }
        state.group.and_then(|i|groups.get(i)).map_or_else(||state.query.trim().to_owned(),|g|g.emoticons.join(" "))
    }
    fn gif_cell(&mut self,ui:&mut egui::Ui,slot:Rect,chat:i64,item:Option<Item>,inline:Option<&crate::telegram::gif_picker::Gif>,send:bool){
        let id=if let Some(gif)=inline{
            self.gifs.visible_tiles.insert(gif.key.clone());
            egui::Id::unique(("inline-gif",Some(chat),&gif.key))
        }else if let Some(item)=&item{
            self.drawing_tiles.insert(item.doc.id());
            egui::Id::unique(("selector-document",chat,Shelf::Gifs,item.doc.id()))
        }else{return;};
        let response=ui.interact(slot,id,Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let content=match inline{
            Some(gif)=>self.gifs.thumbs.get(&gif.key),
            None=>item.as_ref().and_then(|i|self.thumbs.get(&i.doc.id())).map(|t|&t.0),
        };
        if let Some(content)=content{
            mosaic::paint(ui,slot,content,crate::ui::power::effective(ui.ctx()).panel_stickers);
        }else{
            ui.painter().rect_filled(slot,0.,palette_color("windowBgOver"));
            if let Some(gif)=inline{
                self.gifs.thumbnail(gif,&mut self.commands);
            }else if let Some(item)=&item{
                self.request_preview(item);
            }
        }
        if self.action(ui,&response,Shelf::Gifs,item.as_ref(),inline.map(|gif|&gif.key),chat,send){
            if let Some(gif)=inline{self.gifs.picked=Some(gif.key.clone());}
            else{self.picked=item;}
        }
    }
}
