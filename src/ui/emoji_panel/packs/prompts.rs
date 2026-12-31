use super::*;
pub(super) enum Prompt{
    Remove(Key,String),Delete(Key),Item(Key,Item,bool),Rename{key:Key,name:String,first:bool,error:bool},Reset,
}
impl Prompt{
    pub(super) fn remove(pack:&Pack)->Self{Self::Remove(pack.key(),pack.set.title.clone())}
    pub(super) fn rename(key:Key,name:String)->Self{Self::Rename{key,name,first:true,error:false}}
    fn description(&self)->String{
        match self{
            Self::Remove(_,name)=>tr("lng_stickers_remove_pack","Удалить набор «{sticker_pack}»?").replace("{sticker_pack}",name),
            Self::Delete(_)=>tr("lng_stickers_delete_pack_sure","Удалить набор стикеров для всех? Это действие нельзя отменить.").into(),
            Self::Item(_,_,true)=>tr("lng_emoji_context_delete_sure","Удалить этот эмодзи из набора?").into(),
            Self::Item(_,_,false)=>tr("lng_stickers_context_delete_sure","Удалить этот стикер из набора?").into(),
            Self::Rename{..}=>tr("lng_stickers_box_edit_name_about","Выберите название для набора.").into(),
            Self::Reset=>tr("lng_emoji_reset_recent_sure","Очистить список недавних эмодзи?").into(),
        }
    }
    fn address(&self)->Option<Action>{
        Some(match self{
            Self::Remove(k,_)=>Action::Install(*k,Install::Remove),
            Self::Delete(k)=>Action::Modify(*k,Edit::Delete),
            Self::Item(k,i,_)=>Action::Modify(*k,Edit::Remove(i.doc.id())),
            Self::Rename{key,name,..}=>Action::Modify(*key,Edit::Rename(name.trim().to_owned())),
            Self::Reset=>return None,
        })
    }
}
pub(super) fn show(root:&Ui,app:&mut App,state:&mut State,top:bool,escape:bool){
    let free=top&&!state.busy();
    let Some(prompt)=&mut state.prompt else{return};
    let mut accepted=false;
    let mut cancelled=escape;
    let mut title=tr("lng_stickers_remove_pack_confirm","Удалить");
    let description=prompt.description();
    let rename=matches!(prompt,Prompt::Rename{..});
    let reset=matches!(prompt,Prompt::Reset);
    let width=bounds(root,320.).x.min(320.);
    let layer=overlay(Id::unique("sticker-prompt")).show(root.ctx(),|ui|{
        ui.set_width(width);ui.spacing_mut().item_spacing=Vec2::ZERO;
        if rename{
            let header=row(ui,48.);
            paint_left_elided(ui,header,tr("lng_stickers_box_edit_name_title","Название набора"),semibold(16.),
                color("windowFg"),header.left()+24.,header.right()-16.);
        }else{ui.add_space(22.);}
        if let Prompt::Item(_,item,is_emoji)=prompt{
            let size=if *is_emoji{72.}else{128.};
            let r=row(ui,size+12.);
            app.emoji_panel.media.paint_preview(ui,item,Rect::from_center_size(r.center(),Vec2::splat(size)),true,color("windowFg"));
        }
        let label=ui.painter().layout(description,FontId::proportional(14.),color("windowFg"),(width-48.).max(1.));
        let r=row(ui,label.size().y);
        ui.painter().galley(r.min+vec2(24.,0.),label,color("windowFg"));
        ui.add_space(12.);
        if let Prompt::Rename{name,first,error,..}=prompt{
            let r=row(ui,44.).shrink2(vec2(24.,5.));
            let hit=ui.put(Rect::from_min_max(r.min,r.max-vec2(28.,0.)),egui::TextEdit::singleline(name)
                .id(ui.scope_id().with("name")).font(FontId::proportional(14.)).char_limit(50)
                .frame(egui::Frame::NONE).align(Align2::LEFT_CENTER).hint_text(tr("lng_stickers_context_edit_name","Переименовать")));
            if std::mem::take(first){
                hit.request_focus();
                let mut state=egui::text_edit::TextEditState::load(ui.ctx(),hit.id).unwrap_or_default();
                state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),egui::text::CCursor::new(name.chars().count()))));
                state.store(ui.ctx(),hit.id);
            }
            if hit.changed(){*error=false;}
            let fg=color(if *error{"attentionButtonFg"}else if hit.has_focus(){"windowActiveTextFg"}else{"windowSubTextFg"});
            ui.painter().line_segment([r.left_bottom(),r.right_bottom()],(if hit.has_focus(){2.}else{1.},fg));
            text(ui,&(50i32-name.chars().count() as i32).to_string(),r.right_center(),
                Align2::RIGHT_CENTER,FontId::proportional(12.),color("windowSubTextFg"));
            title=tr("lng_box_done","Готово");
        }
        if reset{title=tr("lng_emoji_reset_recent_button","Очистить");}
        let footer=row(ui,54.);
        let (hit,left)=footer_button_style(ui,footer,footer.right()-10.,title,free,!rename&&!reset);
        cancelled|=modal_footer_button(ui,footer,left,tr("lng_cancel","Отмена"),true).0;
        accepted=free&&(hit||ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Enter)));
        if accepted && let Prompt::Rename{name,error,..}=prompt && name.trim().is_empty(){
            *error=true;accepted=false;
        }
    });
    if top&&(cancelled||layer.backdrop_response.clicked()){state.prompt=None;}
    else if accepted{
        let action=prompt.address();
        if let Some(action)=action{if state.request(app,action){state.prompt=None;}}
        else if reset{recent::reset(root.ctx());state.prompt=None;}
    }
}
