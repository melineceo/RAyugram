//! Link section of the draft options box. All changes live in the box
//! until Save. Neither an unsuccessful switch nor Escape changes the draft.
use super::*;
use crate::ui::rich_text::{TextColors,galley_with_emoji};

#[derive(PartialEq,Copy,Clone)]
enum Action { Move,Resize,Remove,Save,Cancel }

impl Options {
    fn resolve(&mut self,app:&mut RAyugramApp){
        let Some(link)=self.switch.as_ref() else{return;};
        let Some(mut entry)=app.draft_pages.entries.remove(&self.target) else{return;};
        let mut failed=false;
        if !entry.links.contains(link){failed=true;}
        else if entry.request.is_none(){
            match entry.loaded.get(link) {
                Some(Some(page)) if page.data.is_some()=>{
                    let mut page=page.clone();
                    page.above=self.page.above;
                    page.force_small=self.page.force_small;
                    self.link=link.clone();
                    self.page=page;
                    self.switch=None;
                }
                Some(Some(page))=>{
                    let wait=i64::from(page.pending_until.unwrap_or_default())-chrono::Utc::now().timestamp();
                    if wait>0{app.context.request_repaint_after(Duration::from_secs(wait as u64));}
                    else if wait < -5 {failed=true;}
                    else {entry.request(app,link.clone());}
                }
                Some(None)=>failed=true,
                None if entry.retry.is_some_and(|t|Instant::now()<t)||app.worker.is_none()=>failed=true,
                None=>entry.request(app,link.clone()),
            }
        }
        app.draft_pages.entries.insert(self.target,entry);
        if failed{
            self.switch=None;
            app.global_error=Some(tr("lng_preview_cant","Не удалось загрузить предпросмотр ссылки.").to_string());
        }
    }
    fn apply(&self,entry:&mut Draft,action:Action){
        if !entry.links.contains(&self.link){return;}
        match action {
            Action::Save=>{
                entry.removed=false;
                entry.chosen=Some(self.link.clone());
                entry.loaded.insert(self.link.clone(),Some(self.page.clone()));
            }
            Action::Remove=>{entry.removed=true;entry.request=None;}
            _=>{}
        }
    }
}
fn resize_label(page:&WebPagePreview)->&'static str {
    let video=page.data.as_ref().and_then(|d|d.image.as_ref()).is_some_and(|i|matches!(i.kind,crate::model::MediaKind::Video));
    match (page.compact(),video){
        (true,true)=>tr("lng_link_enlarge_video","Увеличить видео"),
        (false,true)=>tr("lng_link_shrink_video","Уменьшить видео"),
        (true,false)=>tr("lng_link_enlarge_photo","Увеличить фото"),
        (false,false)=>tr("lng_link_shrink_photo","Уменьшить фото"),
    }
}
fn draw_text(ui:&mut egui::Ui,text:&str,galley:&std::sync::Arc<egui::Galley>,links:&[(std::ops::Range<usize>,&str)],st:&mut Options){
    let (r,hit)=ui.allocate_exact_size(galley.size(),Sense::click());
    ui.painter().galley(r.min,galley.clone(),palette_color("msgOutServiceFg"));
    if hit.hovered()&&let Some(pos)=hit.hover_pos(){
        let cursor=galley.cursor_from_pos(pos-r.min);
        let index:usize=cursor.index.into();
        if let Some((byte,_))=text.char_indices().nth(index)
            && let Some((_,link))=links.iter().find(|(range,_)|range.contains(&byte)){
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if hit.clicked(){st.switch=(*link!=st.link).then(||(*link).to_owned());ui.ctx().request_repaint();}
        }
    }
}
pub(in crate::ui::chats) fn show(root:&mut egui::Ui,app:&mut RAyugramApp){
    let Some(mut st)=app.draft_pages.edit.take() else{return;};
    if !st.target.can_send(app) {return;}
    st.resolve(app);
    let Some(entry)=app.draft_pages.entries.get(&st.target) else{return;};
    if entry.removed || !entry.links.contains(&st.link){return;}
    let many=entry.links.len()>1;
    let mut formatted=app.composer_emoji_preview(st.target.chat,&entry.text)
        .unwrap_or_else(||crate::text::composer::parse_outgoing(&entry.text));
    let map=Utf16Map::new(&formatted.text);
    let mut clickable=vec![];
    for (range,_) in spans(&formatted) {
        if let Ok(range16)=map.range_from_utf8(range.clone())
            && !formatted.entities.iter().any(|e|e.range==range16 && e.kind.is_link()){
            clickable.push(crate::text::entities::Entity::new(EntityKind::Url,range16));
        }
    }
    formatted.entities.extend(clickable);
    let links=spans(&formatted);
    let mut act=None;
    let modal=join::dialog(root,"draft-link-options").show(root.ctx(),|ui|{
        ui.spacing_mut().item_spacing=Vec2::ZERO;
        let max=crate::ui::window::body_rect(root).size()-vec2(20.,22.);
        let width=364_f32.min(max.x);
        let can_resize=st.page.data.as_ref().is_some_and(|d|d.has_large_media);
        let footer=54.+8.+40.*if can_resize{3.}else{2.}+if many{42.}else{0.};
        let inner_width=(width-54.).max(40.);
        let colors=TextColors::outgoing();
        let page=st.page.clone();
        let Some(card)=web_page::Card::layout(ui,&page,&colors,13.,inner_width,inner_width) else{act=Some(Action::Cancel);return;};
        let text=galley_with_emoji(ui,&formatted,&colors,inner_width,false,13.,&app.emoji_panel.media);
        let height=7.+text.size().y+5.+card.height+22.;
        let (r,_)=ui.allocate_exact_size(vec2(width,48.+(height+16.).min((max.y-48.-footer).max(70.))+footer),Sense::hover());
        join::heading(ui,r,tr("lng_link_options_header","Предпросмотр ссылки"));
        let view=Rect::from_min_max(r.min+vec2(0.,48.),r.max-vec2(0.,footer));
        let mut part=ui.new_child(egui::UiBuilder::new().max_rect(view).layout(egui::Layout::top_down(egui::Align::Min)));
        part.set_clip_rect(view.intersect(ui.clip_rect()));
        part.painter().rect_filled(view,0.,palette_color("sideBarBg"));
        if let Some(texture)=crate::ui::saved_appearance::background(app,st.target.chat){
            paint_background(&mut part,texture,&Default::default());
        }else{paint_background(&mut part,&app.assets.background,&app.appearance);}
        crate::ui::scroll::vertical(&part,"draft-link-preview",false).auto_shrink([false,false]).show(&mut part,|ui|{
            ui.add_space(8.);
            let (row,_)=ui.allocate_exact_size(vec2(width,height),Sense::hover());
            let bubble=row.shrink2(vec2(16.,0.));
            ui.painter().rect_filled(bubble,16.,crate::ui::saved_appearance::sent_color(app,st.target.chat).unwrap_or_else(||palette_color("msgOutBg")));
            let mut body=ui.new_child(egui::UiBuilder::new().max_rect(bubble.shrink2(vec2(11.,7.))).layout(egui::Layout::top_down(egui::Align::Min)));
            if page.above{
                card.draft(&mut body,app,page.id);
                body.add_space(5.);
                draw_text(&mut body,&formatted.text,&text,&links,&mut st);
            }else{
                draw_text(&mut body,&formatted.text,&text,&links,&mut st);
                body.add_space(5.);
                card.draft(&mut body,app,page.id);
            }
            ui.add_space(8.);
        });
        let mut y=view.bottom()+4.;
        let move_row=if page.above{(Action::Move,resource!("menu/link_below"),"link-below",tr("lng_link_move_down","Переместить вниз"))}
            else{(Action::Move,resource!("menu/link_above"),"link-above",tr("lng_link_move_up","Переместить вверх"))};
        let size_row=if page.compact(){(Action::Resize,resource!("menu/link_enlarge"),"link-enlarge",resize_label(&page))}
            else{(Action::Resize,resource!("menu/link_shrink"),"link-shrink",resize_label(&page))};
        for (a,icon,name,label) in [move_row,size_row,(Action::Remove,resource!("menu/delete"),"link-delete",tr("lng_link_remove","Убрать предпросмотр"))]{
            if a==Action::Resize&&!can_resize{continue;}
            let row=Rect::from_min_size(egui::pos2(r.left(),y),vec2(width,40.));
            let hit=ui.interact(row,ui.scope_id().with(name),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if hit.hovered(){ui.painter().rect_filled(row,0.,palette_color("windowBgOver"));}
            let fg=palette_color(if a==Action::Remove{"attentionButtonFg"}else{"windowFg"});
            let texture=crate::ui::assets::load_adaptive_mask(ui.ctx(),name,icon);
            paint_icon(ui.painter(),&texture,Rect::from_center_size(row.left_center()+vec2(32.,0.),Vec2::splat(24.)),fg);
            ui.painter().text(row.left_center()+vec2(60.,0.),Align2::LEFT_CENTER,label,FontId::proportional(14.),fg);
            if hit.clicked(){act=Some(a);}
            y+=40.;
        }
        if many{
            let info=Rect::from_min_size(egui::pos2(r.left(),y+4.),vec2(width,42.));
            ui.painter().rect_filled(info,0.,palette_color("windowBgOver"));
            ui.painter().text(info.left_center()+vec2(22.,-3.),Align2::LEFT_CENTER,
                tr("lng_link_about_choose","Нажмите на ссылку для её предпросмотра."),FontId::proportional(13.),palette_color("windowSubTextFg"));
        }
        let (save,cancel)=join::footer(ui,r,"Сохранить",st.switch.is_none());
        if save{act=Some(Action::Save);}
        if cancel{act=Some(Action::Cancel);}
    });
    if modal.should_close(){act=Some(Action::Cancel);}
    match act{
        Some(a@(Action::Save|Action::Cancel|Action::Remove))=>{
            if let Some(entry)=app.draft_pages.entries.get_mut(&st.target){st.apply(entry,a);}
            root.memory_mut(|m|m.request_focus(compose_field_id(st.target.chat)));
        }
        other=>{
            if other==Some(Action::Move){st.page.above=!st.page.above;}
            if other==Some(Action::Resize){st.page.force_small=Some(!st.page.compact());}
            app.draft_pages.edit=Some(st);
        }
    }
}
