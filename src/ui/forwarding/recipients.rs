//! ChooseRecipientBoxController and ForwardMessagesController.
use super::*;
use crate::telegram::{filters::ChatFilter,profile};
use grammers_client::peer::Peer;
use std::{borrow::Cow,collections::HashSet};

pub(super) struct Row<'a>{
    pub id:i64,
    pub name:Cow<'a,str>,
    pub chat:Option<&'a Chat>,
    pub peer:Option<&'a Peer>,
    pub remote:bool,
}
impl Row<'_>{
    pub(super) fn resolve(&self)->Option<Chat>{
        self.chat.cloned().or_else(||self.peer.map(|p|crate::telegram::discovery_chat(p,self.name.to_string())))
    }
    pub(super) fn nested(&self)->bool{
        if let Some(chat)=self.chat{return nested(chat);}
        if self.id>0{return false;}
        self.resolve().as_ref().is_some_and(nested)
    }
    fn status(&self,app:&App)->(String,bool){
        if self.id==app.account.id{return (tr("lng_saved_forward_here","Сохранить на память").into(),false);}
        if let Some(c)=self.chat{
            if c.direct_messages||c.kind==ChatKind::Group{return ("группа".into(),false);}
            if c.kind==ChatKind::Channel{return ("канал".into(),false);}
            if c.bot{return ("бот".into(),false);}
        }
        if self.remote&&let Some(username)=self.peer.and_then(|p|p.username()){
            return (format!("@{username}"),true);
        }
        if let Some(Peer::User(user))=self.peer&& !user.is_bot()
            && let Some(status)=profile::presence_text(&profile::presence_from_raw(user.status()),chrono::Local::now()){
            return status;
        }
        self.chat.map(chats::chat_status).or_else(||self.resolve().as_ref().map(chats::chat_status)).unwrap_or_default()
    }
}
pub(super) fn nested(chat:&Chat)->bool{chat.forum||chat.direct_messages||chat.community}

pub(super) fn acceptable(app:&App,chat:&Chat)->bool{
    chat.kind!=ChatKind::Archive && !matches!(chat.id,0|1271266957|489000)
        && (!chat.broadcast||app.can_publish(chat)) &&
        (!chat.direct_messages||app.direct_channel_admin(chat.id)!=Some(false))
}

fn matches_query(name:&str,username:Option<&str>,terms:&[&str])->bool{
    if terms.is_empty(){return true;}
    let lower=name.to_lowercase();
    let user=username.unwrap_or_default().to_lowercase();
    terms.iter().all(|q|{
        let query=q.trim_start_matches('@');
        user.starts_with(query)||lower.split(|c:char|c.is_whitespace()||c.is_ascii_punctuation())
            .any(|token|token.starts_with(query)) || lower.starts_with(query)
    })
}

pub(super) fn rows<'a>(app:&'a App,query:&str,folder:i32,remote:&'a [Peer])->Vec<Row<'a>>{
    let term=query.trim().to_lowercase();
    let terms=term.split_whitespace().collect::<Vec<_>>();
    let filter=app.filters.iter().find(|f|terms.is_empty()&&folder!=0&&f.id==folder);
    let in_folder=|id|filter.is_none_or(|f|app.filter_dialogs.get(&id).is_some_and(|d|f.contains(d)));
    let mut seen=HashSet::new();
    let mut rows=Vec::new();
    let me=app.account.id;
    seen.insert(me);
    if me>0 && in_folder(me) && matches_query("Избранное Saved Messages",None,&terms){
        let chat=app.chats.iter().chain(&app.archived_chats).find(|chat|chat.id==me);
        rows.push(Row{id:me,name:Cow::Borrowed("Избранное"),chat,peer:None,remote:false});
    }
    let contacts=app.directory.peers.iter().filter_map(|p|p.id().bot_api_dialog_id().map(|id|(id,p))).collect::<HashMap<_,_>>();
    for chat in app.chats.iter().chain(&app.archived_chats){
        if !acceptable(app,chat) || !in_folder(chat.id) || !seen.insert(chat.id){continue;}
        let peer=contacts.get(&chat.id).copied();
        if matches!(peer,Some(Peer::User(u)) if u.deleted())||
            !matches_query(app.chat_display_title(chat),chat.username.as_deref(),&terms){continue;}
        rows.push(Row{id:chat.id,name:Cow::Borrowed(app.chat_display_title(chat)),chat:Some(chat),peer,remote:false});
    }
    let before=rows.len();
    for p in &app.directory.peers{
        let Peer::User(user)=p else{continue;};
        let Some(id)=p.id().bot_api_dialog_id()else{continue;};
        if user.deleted()||matches!(id,0|1271266957|489000)||!in_folder(id)||!seen.insert(id){continue;}
        let name=user.full_name();
        if matches_query(&name,user.username(),&terms){
            rows.push(Row{id,name:Cow::Owned(name),peer:Some(p),chat:None,remote:false});
        }
    }
    rows[before..].sort_by_cached_key(|r|r.name.to_lowercase());
    if let Some(filter)=filter{
        rows.sort_by_key(|row|(filter.pinned_index(row.id).unwrap_or(usize::MAX),
            std::cmp::Reverse(row.chat.map_or(0,|chat|chat.timestamp))));
    }
    if terms.is_empty(){return rows;}
    for peer in remote{
        let Some(id)=peer.id().bot_api_dialog_id()else{continue;};
        if !seen.insert(id)||matches!(peer,Peer::User(u) if u.deleted()){continue;}
        let name=match peer{Peer::User(u)=>u.full_name(),_=>peer.name().unwrap_or_default().to_owned()};
        if acceptable(app,&crate::telegram::discovery_chat(peer,name.clone())){
            rows.push(Row{id,name:Cow::Owned(name),peer:Some(peer),chat:None,remote:true});
        }
    }
    rows
}

pub(super) fn tabs(ui:&mut egui::Ui,filters:&[ChatFilter],top:Rect,selected:&mut i32)->bool{
    let mut panel=ui.new_child(egui::UiBuilder::new().max_rect(top));
    panel.set_clip_rect(top.intersect(ui.clip_rect()));
    panel.spacing_mut().item_spacing=Vec2::ZERO;
    let before=*selected;
    egui::ScrollArea::horizontal().id_salt("recipient-folders")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .auto_shrink([false,false]).show(&mut panel,|ui|{
            ui.horizontal(|ui|{
                ui.add_space(8.);
                for f in filters{
                    let grammers_tl_types::enums::TextWithEntities::Entities(title)=&f.title;
                    let label=if f.id==0{"Все"}else{&title.text};
                    let font=semibold(13.);
                    let w=ui.painter().layout_no_wrap(label.into(),font.clone(),color("windowFg")).size().x;
                    let (area,_)=ui.allocate_exact_size(vec2(w+18.,top.height()),Sense::hover());
                    let r=Rect::from_x_y_ranges(area.x_range(),top.y_range());
                    let hit=ui.interact(r,ui.scope_id().with(("folder",f.id)),Sense::click());
                    if hit.on_hover_cursor(egui::CursorIcon::PointingHand).clicked(){*selected=f.id;}
                    let active=*selected==f.id;
                    let fg=color(if active{"windowActiveTextFg"}else{"windowSubTextFg"});
                    ui.painter().text(r.center(),Align2::CENTER_CENTER,label,font,fg);
                    if active{
                        let marker=Rect::from_center_size(r.center_bottom()-vec2(0.,1.5),vec2(w+6.,3.));
                        ui.painter().rect_filled(marker,1.5,fg);
                    }
                }
            });
        });
    ui.painter().hline(top.x_range(),top.bottom(),(1.,color("shadowFg")));
    *selected!=before
}

#[derive(Clone,Copy,PartialEq,Eq)]
pub(super) enum Hit{Select,Open}

pub(super) fn paint(ui:&mut egui::Ui,app:&App,r:Rect,row:&Row<'_>,active:bool,selected:bool,selecting:bool,selectable:bool)->Option<Hit>{
    let enabled=!(selecting&&row.nested());
    let id=ui.scope_id().with(("forward-row",row.id));
    let hit=ui.interact(r,id,if enabled{Sense::click()}else{Sense::hover()});
    if enabled&&(hit.hovered()||active){
        ui.painter().rect_filled(r,0.,color("windowBgOver"));
        if hit.hovered(){ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);}
    }
    let center=r.left_center()+vec2(37.,0.);
    let t=ui.ctx().animate_bool_with_time(id.with("check"),selected,if crate::ui::power::effective(ui.ctx()).interface{0.15}else{0.});
    let size=42.-6.*t;
    if row.id==app.account.id{
        paint_icon(ui.painter(),&app.assets.saved,Rect::from_center_size(center,Vec2::splat(size)),egui::Color32::WHITE);
    }else{call_log::avatar(ui,app,center,row.id,&row.name,size);}
    if t>0.{
        let tint=color("activeButtonBg").gamma_multiply(t);
        ui.painter().circle_stroke(center,21.,(2.,tint));
        let pos=center+vec2(13.,13.);
        ui.painter().circle_filled(pos,11.*t,color("windowBg"));
        ui.painter().circle_filled(pos,9.*t,tint);
        paint_icon(ui.painter(),&controls::check_icon(ui),Rect::from_center_size(pos,vec2(14.,10.)*t),color("activeButtonFg").gamma_multiply(t));
    }
    let (status,online)=row.status(app);
    let badge=row.chat.and_then(|c|if c.scam{Some("SCAM")}else if c.fake{Some("FAKE")}else if c.direct_messages{Some("СООБЩЕНИЯ")}else{None});
    let badge_color=color(if badge==Some("СООБЩЕНИЯ"){"windowSubTextFg"}else{"dialogsScamFg"});
    let badge=badge.map(|s|ui.painter().layout_no_wrap(s.into(),semibold(9.),badge_color));
    let verified=badge.is_none()&&row.chat.is_some_and(|c|c.verified);
    let reserve=badge.as_ref().map(|g|g.size().x+8.).unwrap_or(if verified{19.}else{0.});
    let fg=color(if selected{"windowActiveTextFg"}else{"windowFg"});
    let width=(r.width()-90.-reserve).max(0.);
    let font=semibold(13.);
    let label=chats::ellipsize_emoji(ui,&row.name,font.clone(),fg,width);
    let title=chats::emoji_layout(ui,&label,&font,fg);
    let at=r.left_center()+vec2(74.,-9.);
    let end=at+vec2(title.size().x.min(width),0.);
    ui.painter().galley(at-vec2(0.,title.size().y/2.),title,fg);
    if let Some(tag)=badge{
        let rect=Rect::from_min_size(end+vec2(4.,-tag.size().y/2.),tag.size()+vec2(4.,0.));
        ui.painter().rect_stroke(rect,2.,(1.,badge_color),egui::StrokeKind::Inside);
        ui.painter().galley(rect.min+vec2(2.,0.),tag,badge_color);
    }else if verified{
        let bg=appearance::source_texture(ui,include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_verified_star.png"));
        let mark=appearance::source_texture(ui,include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_verified_check.png"));
        let rect=Rect::from_center_size(end+vec2(10.,0.),bg.size_vec2());
        paint_icon(ui.painter(),&bg,rect,color("dialogsVerifiedIconBg"));
        paint_icon(ui.painter(),&mark,rect,color("dialogsVerifiedIconFg"));
    }
    appearance::paint_left_elided(ui,r.translate(vec2(0.,10.)),&status,FontId::proportional(13.),
        color(if online{"windowActiveTextFg"}else{"windowSubTextFg"}),r.left()+74.,r.right()-16.);
    if !enabled{
        ui.painter().rect_filled(r,0.,color("windowBg").gamma_multiply(0.5));
        return None;
    }
    let mut result=if hit.clicked(){
        Some(if selecting||selectable&&!row.nested()&&ui.input(|i|i.modifiers.ctrl||i.modifiers.shift){Hit::Select}else{Hit::Open})
    }else{None};
    if selectable&&!row.nested()&&!selected{
        egui::Popup::context_menu(&hit).frame(history_menu::history_popup_frame()).style(history_menu::menu_style).show(|ui|{
            let label=tr("lng_bot_choose_chat","Выберите чат");
            let text=ui.painter().layout_no_wrap(label.to_owned(),FontId::proportional(13.),color("windowFg"));
            ui.set_width((text.size().x+71.).ceil().max(157.));
            let icon=appearance::source_texture(ui,include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/select.png"));
            if chats::menu_row(ui,Some(&icon),label,color("windowFg")).clicked(){
                result=Some(Hit::Select);
                ui.close();
            }
        });
    }
    result
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn match_names_by_start_of_word_and_username(){
        assert!(matches_query("Канал тестовый",Some("Group"),&["тес","@gro"]));
        assert!(!matches_query("Канал тестовый",None,&["анал"]));
    }
}
