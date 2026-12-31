use super::*;
use crate::{ayu::settings::PeerIdDisplay,telegram::directory::{Destination,PeerTarget}};
use super::super::emoji;
use egui::TextureHandle;
use crate::{ui::{send_files,forwarding::schedule},telegram::{attachments::Target,gif_picker}};
mod effects;
pub(super) use effects::State as Effects;

#[derive(Clone)]
struct Meta {
    key:Key,title:String,slug:String,emoji:bool,masks:bool,mine:bool,installed:bool,
}
impl Meta {
    fn from(pack:&IconPack)->Self{Self::new(&pack.set)}
    fn new(set:&grammers_tl_types::types::StickerSet)->Self{
        Self{key:Key::new(set),title:set.title.clone(),slug:set.short_name.clone(),emoji:set.emojis,
            masks:set.masks,mine:set.creator,installed:set.installed_date.is_some()&&!set.archived}
    }
    fn link(&self)->String{
        format!("https://t.me/{}/{}",if self.emoji{"addemoji"}else{"addstickers"},self.slug)
    }
}
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
enum Op{
    Share,CopyLink,Rename,Edit,Delete,DeleteAll,Remove,Archive,Bot,Owner,PackId,
    Status,CopyEmoji,DocumentId,View,Forget,Reset,DeleteItem,ToSet,To(Key),Fave(bool),
    New,Existing,Adapt,Separator,Expanded,
    Send(schedule::Choice),Caption,SaveGif(bool),ForgetSticker,
}
#[derive(Clone)]
struct Entry{
    op:Op,title:String,img:&'static str,
}
impl Entry{
    fn new(op:Op,label:&str,img:&'static str)->Self{
        Self{op,title:label.into(),img}
    }
    fn height(&self)->f32{match self.op{Op::Separator=>11.,Op::Expanded=>14.,Op::Bot=>45.,_=>34.}}
    fn sub(&self)->bool{matches!(self.op,Op::ToSet|Op::Delete)}
    fn red(&self)->bool{matches!(self.op,Op::DeleteItem|Op::Reset|Op::Delete|Op::DeleteAll)}
}
#[derive(Clone,Copy,PartialEq,Eq)]
enum Origin{Card,Shortcut,Selector,Element,Plus,Picker(Shelf)}
#[derive(Clone)]
pub(in crate::ui::emoji_panel) struct Menu{
    pos:Pos2,origin:Origin,meta:Option<Meta>,item:Option<Item>,recent:Option<recent::Key>,
    sub:Option<(Op,Pos2)>,hover:Option<Op>,index:[Option<usize>;2],chat:Option<i64>,
    inline:Option<gif_picker::Key>,target:Option<Target>,
    allow_effects:bool,
}
impl Menu{
    fn with(pos:Pos2,origin:Origin)->Self{
        Self{allow_effects:false,pos,origin,meta:None,item:None,recent:None,sub:None,hover:None,index:[None;2],chat:None,inline:None,target:None}
    }
    pub(super) fn pack(pos:Pos2,p:&Pack)->Self{
        Self{meta:Some(Meta::new(&p.set)),..Self::with(pos,Origin::Card)}
    }
    pub(super) fn shortcut(pos:Pos2,p:&IconPack)->Self{
        Self{meta:Some(Meta::from(p)),..Self::with(pos,Origin::Shortcut)}
    }
    pub(super) fn element(pos:Pos2,p:&Pack,item:&Item)->Self{
        Self{item:Some(item.clone()),origin:Origin::Element,..Self::pack(pos,p)}
    }
    pub(super) fn add(pos:Pos2,p:&Pack)->Self{
        Self{origin:Origin::Plus,..Self::pack(pos,p)}
    }
    pub(super) fn selector(pos:Pos2,key:Option<recent::Key>,item:Option<Item>,chat:Option<i64>)->Self{
        Self{recent:key,item,chat,..Self::with(pos,Origin::Selector)}
    }
    pub(super) fn picker(pos:Pos2,part:Shelf,item:Option<Item>,inline:Option<gif_picker::Key>,chat:i64)->Self{
        Self{item,inline,chat:Some(chat),..Self::with(pos,Origin::Picker(part))}
    }
    pub(super) fn bound(mut self,app:&App,chat:Option<i64>)->Self{
        self.chat=self.chat.or(chat);
        self.target=self.chat.and_then(|id|send_files::target(app,id));
        self.allow_effects=self.target.is_some_and(|t|t.chat>0 && t.direct.is_none())
            && self.item.is_some() && self.inline.is_none()
            && !self.meta.as_ref().is_some_and(|m|m.emoji||m.masks)
            && !matches!(self.origin,Origin::Selector|Origin::Picker(Shelf::Gifs))
            && effects::visible(app,app.context.input(|i|i.modifiers));
        self
    }
    fn destination(&self,app:&App)->Option<Target>{
        self.target.filter(|t|!app.show_settings&&send_files::target(app,t.chat)==Some(*t))
    }
    fn status(&self,app:&App)->bool{
        self.item.as_ref().is_some_and(|doc|app.profile.as_ref().and_then(|p|p.emoji_status)
            .is_some_and(|(choice,_)|choice.collectible.is_none()&&choice.document==doc.doc.id()))
    }
    fn owned(&self,app:&App)->Vec<Entry>{
        if self.meta.as_ref().is_some_and(|p|p.emoji){
            app.emoji_panel.packs.iter().filter(|p|p.set.creator&&!p.set.archived&&p.set.emojis)
                .map(|p|Entry::new(Op::To(Key::new(&p.set)),&p.set.title,"")).collect()
        }else{
            app.emoji_panel.media.editor_sets().iter().filter(|s|s.creator).filter_map(|s|{
                let Shelf::Set(id,access_hash)=s.key else{return None;};
                Some(Entry::new(Op::To(Key{id,access_hash}),&s.title,""))
            }).collect()
        }
    }
    fn submenu(&self,app:&App,op:Op)->Vec<Entry>{
        match op{
            Op::Delete=>vec![
                Entry::new(Op::DeleteAll,tr("lng_stickers_context_delete_pack_everyone","Удалить для всех"),"delete"),
                Entry::new(Op::Remove,tr("lng_stickers_context_delete_pack_self","Удалить у себя"),"remove"),
            ],
            Op::ToSet=>self.owned(app),
            _=>Vec::new()
        }
    }
    fn entries(&self,app:&App)->Vec<Entry>{
        use Op::*;
        let mut result=vec![];
        let mut push=|op,label:&str,image|result.push(Entry::new(op,label,image));
        let id=app.ayu.show_peer_id!=PeerIdDisplay::Hidden;
        match self.origin{
            Origin::Selector|Origin::Element|Origin::Picker(_)=>{
                let card=self.origin==Origin::Element;
                let emoji=self.origin==Origin::Selector||self.meta.as_ref().is_some_and(|m|m.emoji);
                let from_gifs=self.origin==Origin::Picker(Shelf::Gifs);
                let saved=|shelf|self.item.as_ref().is_some_and(|item|app.emoji_panel.media.items(shelf)
                    .is_some_and(|list|list.iter().any(|other|other.doc.id()==item.doc.id())));
                if !emoji&&let Some(target)=self.destination(app){
                    for (choice,label) in schedule::choices(app,&[target.chat]){
                        push(Send(choice),label,choice.icon());
                    }
                }
                if from_gifs{
                    if self.inline.is_none()&&self.item.is_some()&&self.destination(app).is_some(){
                        push(Caption,tr("lng_send_gif_with_caption","Отправить GIF с подписью"),"edit");
                    }
                    if self.item.is_some(){
                        let exists=self.inline.is_none()||saved(Shelf::Gifs);
                        push(SaveGif(!exists),if exists{tr("lng_context_delete_gif","Удалить")}
                            else{tr("lng_context_save_gif","Сохранить GIF")},if exists{"delete"}else{"gif"});
                    }
                    return result;
                }
                if emoji{
                    if self.item.is_some()&&app.account.premium{
                        push(Status,if self.status(app){tr("lng_emoji_status_remove","Убрать статус")}
                            else{tr("lng_emoji_status_for_submit","Установить статус")},"emoji");
                    }
                    if self.item.as_ref().is_none_or(|item|!item.emoji.is_empty()){
                        push(CopyEmoji,if card{tr("lng_mediaview_copy","Копировать")}else{tr("lng_emoji_copy","Копировать эмодзи")},"copy");
                    }
                    if card && id && self.item.as_ref().is_some_and(|item|!item.emoji.is_empty()){push(DocumentId,"Скопировать ID","copy");}
                    if self.recent.is_some() && self.item.as_ref().and_then(Reference::from_item).is_some(){
                        push(View,tr("lng_emoji_view_pack","Просмотреть набор"),"all");
                    }
                }else if self.item.is_some(){
                    let fave=self.origin==Origin::Picker(Shelf::Favorites)||saved(Shelf::Favorites);
                    push(Fave(!fave),if fave{tr("lng_faved_stickers_remove","Удалить из избранных")}
                        else{tr("lng_faved_stickers_add","Добавить в избранные")},if fave{"unfavorite"}else{"favorite"});
                    if let Origin::Picker(part)=self.origin{
                        if matches!(part,Shelf::Recent|Shelf::Favorites|Shelf::Set(..)) ||
                            self.item.as_ref().and_then(Reference::from_item).is_some(){
                            push(View,tr("lng_context_pack_info","Посмотреть набор"),"stickers");
                        }
                        if part==Shelf::Recent{
                            push(ForgetSticker,tr("lng_recent_stickers_remove","Удалить из недавних"),"delete");
                        }
                    }
                }
                if let Some(meta)=&self.meta{
                    if meta.mine{
                        push(DeleteItem,if emoji{tr("lng_emoji_context_delete","Удалить эмодзи")}
                            else{tr("lng_stickers_context_delete","Удалить стикер")},"delete");
                    }else if !self.owned(app).is_empty(){
                        push(ToSet,if emoji{tr("lng_emoji_add_to_set","Добавить в набор")}
                            else{tr("lng_stickers_add_to_set","Добавить в набор")},if emoji{"emoji"}else{"select"});
                    }
                }
                if self.recent.is_some(){
                    push(Forget,tr("lng_emoji_remove_recent","Удалить из недавних"),"cancel");
                    push(Expanded,"","");
                    push(Reset,tr("lng_emoji_reset_recent","Очистить список недавних"),"restore");
                }
            }
            Origin::Card|Origin::Shortcut=>{
                let Some(m)=self.meta.as_ref()else{return result};
                let shortcut=self.origin==Origin::Shortcut;
                if shortcut {
                    if m.slug.is_empty(){return result;}
                    if !m.installed{
                        push(Existing,if m.emoji{tr("lng_stickers_add_emoji","Добавить эмодзи")}
                            else if m.masks{tr("lng_stickers_add_masks","Добавить маски")}
                            else{tr("lng_stickers_add_pack","Добавить стикеры")},"add");
                    }
                }
                if !m.slug.is_empty(){
                    let share=if shortcut{tr("lng_chat_link_share","Поделиться")}
                        else if m.emoji{tr("lng_stickers_share_emoji","Поделиться эмодзи")}
                        else if m.masks{tr("lng_stickers_share_masks","Поделиться масками")}
                        else{tr("lng_stickers_share_pack","Поделиться стикерами")};
                    push(Share,share,"share");
                    push(CopyLink,tr("lng_context_copy_link","Копировать ссылку"),if shortcut{"link"}else{"copy"});
                }
                if shortcut{
                    if m.installed{
                        push(Separator,"","");
                        push(Remove,tr("lng_stickers_remove_pack_confirm","Удалить"),"delete");
                    }
                }else{
                    if m.mine{
                        push(Rename,tr("lng_stickers_context_edit_name","Переименовать"),"edit");
                        push(Edit,tr("lng_stickers_context_reorder","Изменить порядок"),"reorder");
                        push(Delete,tr("lng_stickers_context_delete_pack","Удалить набор"),"delete");
                    }
                    if m.installed&&!m.emoji{push(Archive,if m.masks{tr("lng_masks_archive_pack","Архивировать маски")}
                        else{tr("lng_stickers_archive_pack","Архивировать стикеры")},"archive");}
                    if m.mine{
                        push(Expanded,"","");
                        push(Bot,&tr("lng_stickers_bot_more_options","Больше возможностей в чате с ботом {bot}.").replace("{bot}","@stickers"),"");
                    }
                    if !m.masks{
                        push(Owner,"Владелец","profile");
                        if id{push(PackId,"Скопировать ID","copy");}
                    }
                }
            }
            Origin::Plus=>{
                if self.meta.as_ref().is_some_and(|m|m.emoji){
                    push(New,tr("lng_emoji_create_new","Создать новый эмодзи"),"create");
                    push(Existing,tr("lng_emoji_add_existing","Добавить существующий"),"emoji");
                    push(Adapt,tr("lng_emoji_adapt_sticker","Создать из стикера"),"select");
                }else{
                    push(New,tr("lng_stickers_create_new","Создать новый стикер"),"create");
                    push(Existing,tr("lng_stickers_add_existing","Добавить существующий"),"select");
                }
            }
        }
        result
    }
    fn select(self,op:Op,ui:&Ui,state:&mut State,app:&mut App){
        use crate::telegram::emoji_status::Choice;
        match op{
            Op::View=>{
                let Some(item)=self.item.as_ref()else{return;};
                if let Some(r)=Reference::from_item(item){
                    state.load(app,r,self.chat);
                }else if let Origin::Picker(part)=self.origin{
                    match part{
                        Shelf::Set(id,access_hash)=>state.load(app,Reference::Id(Key{id,access_hash}),self.chat),
                        Shelf::Favorites|Shelf::Recent=>state.load_action(app,Action::FindPack(part,item.doc.id()),self.chat),
                        _=>{}
                    }
                }
            }
            Op::Send(choice)=>if let Some(t)=self.destination(app){
                let document=if let Some(key)=self.inline{delivery::Document::Inline(key)}
                    else if let Some(item)=self.item{delivery::Document::Saved(item,self.origin==Origin::Picker(Shelf::Gifs))}
                    else{return};
                document.choose(app,state,t,choice);
            },
            Op::Caption=>if let Some(t)=self.destination(app)&&let Some(item)=self.item{
                send_files::gif::open(app,t,item);
            },
            Op::SaveGif(add)=>if let Some(item)=self.item{state.request(app,Action::SaveGif(item,add));},
            Op::ForgetSticker=>if let Some(item)=self.item{state.request(app,Action::RemoveRecent(item));},
            Op::Forget=>if let Some(key)=self.recent{recent::hide(ui.ctx(),key);}
            Op::Reset=>state.prompt=Some(Prompt::Reset),
            Op::Status=>if let Some(item)=&self.item{
                let choice=(!self.status(app)).then(||Choice::document(item.doc.id()));
                super::super::status::from_menu(app,choice);
            }
            Op::CopyEmoji=>{
                if let Some(item)=self.item{
                    super::copy_emoji(ui,app,item);
                }else if let Some(recent::Key::Plain(index))=self.recent
                    && let Some(value)=emoji::text(index){ui.ctx().copy_text(value.into());}
            }
            Op::DocumentId|Op::PackId=>{
                let id=if op==Op::PackId{self.meta.as_ref().map(|p|p.key.id)}else{self.item.as_ref().map(|i|i.doc.id())};
                if let Some(id)=id{ui.ctx().copy_text(id.to_string());notice(app,"ID скопирован в буфер обмена.");}
            }
            Op::Fave(add)=>if let Some(item)=self.item{state.request(app,Action::Favorite(item,add));}
            Op::To(key)=>if let Some(item)=self.item{state.request(app,Action::Modify(key,Edit::Add(item)));}
            _=>if let Some(meta)=self.meta{
                let key=meta.key;
                match op{
                    Op::CopyLink=>{ui.ctx().copy_text(meta.link());notice(app,if meta.emoji{
                        tr("lng_stickers_copied_emoji","Ссылка на набор эмодзи скопирована.")
                    }else{tr("lng_stickers_copied","Ссылка скопирована.")});}
                    Op::Share=>crate::ui::forwarding::share_link(app,meta.link()),
                    Op::DeleteAll=>state.prompt=Some(Prompt::Delete(key)),
                    Op::DeleteItem=>if let Some(item)=self.item{state.prompt=Some(Prompt::Item(key,item,meta.emoji));}
                    Op::Rename=>state.prompt=Some(Prompt::rename(key,meta.title)),
                    Op::Edit=>if let Some(v)=&mut state.view{v.editing=true;}
                    Op::Remove=>state.prompt=Some(Prompt::Remove(key,meta.title)),
                    Op::Archive=>{state.request(app,Action::Install(key,Install::Archive));}
                    Op::Owner|Op::Bot=>{
                        let (peer,where_to)=if op==Op::Owner{(PeerTarget::Id((key.id as u64>>32) as i64),Destination::Profile)}
                        else{(PeerTarget::Username("stickers".into()),Destination::Chat)};
                        state.close_view();
                        state.close_list(app);
                        app.open_peer_link(peer,where_to);
                    }
                    Op::Existing if self.origin==Origin::Shortcut=>{state.request(app,Action::Install(key,Install::Add));}
                    Op::New|Op::Existing|Op::Adapt=>{
                        state.add=add::Picker::new(app,key,meta.emoji,op==Op::New,op==Op::Adapt);
                    }
                    _=>{}
                }
            }
        }
    }
}
fn image(ui:&Ui,name:&'static str)->Option<TextureHandle>{
    let data=match name{
        "emoji"=>resource!("menu/emoji"),"all"=>resource!("menu/all_media"),
        "mute"=>resource!("menu/mute"),"unmute"=>resource!("menu/unmute"),
        "calendar"=>resource!("menu/calendar"),"send_when_online"=>resource!("menu/send_when_online"),
        "stickers"=>resource!("menu/stickers"),"gif"=>resource!("menu/gif"),
        "link"=>resource!("menu/link"),"add"=>resource!("menu/add"),"arrow"=>resource!("menu/submenu_arrow"),
        "copy"=>resource!("menu/copy"),"delete"=>resource!("menu/delete"),
        "edit"=>resource!("menu/edit"),"favorite"=>resource!("menu/favorite"),
        "unfavorite"=>resource!("menu/unfavorite"),"share"=>resource!("menu/share"),
        "cancel"=>resource!("menu/cancel"),"restore"=>resource!("menu/restore"),
        "reorder"=>return Some(assets::load_svg_mask(ui.ctx(),"pack-reorder",
            include_bytes!("../../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/reorder.svg"),
            (24.*ui.ctx().pixels_per_point()).round() as u32)),"archive"=>resource!("menu/archive"),
        "profile"=>resource!("menu/profile"),"remove"=>resource!("menu/remove"),
        "select"=>resource!("menu/sticker_select"),"create"=>resource!("menu/sticker_add"),
        _=>return None
    };
    Some(assets::load_adaptive_mask(ui.ctx(),name,data))
}

fn bounds_for(ui:&Ui,entries:&[Entry],anchor:Pos2,card:bool,parent:Option<Rect>)->Rect{
    let screen=ui.ctx().content_rect().shrink(5.);
    let max=entries.iter().filter(|row|!matches!(row.op,Op::Bot|Op::Separator|Op::Expanded)).map(|e|{
        let w=ui.painter().layout_no_wrap(e.title.clone(),FontId::proportional(13.),Color32::WHITE).size().x;
        // MenuWithIcons has 54 + 17 horizontal padding and a 24px arrow at right - 6.
        w+if e.sub(){101.}else{71.}
    }).fold(156f32,f32::max).ceil().min(screen.width()).min(300.);
    let h=(entries.iter().map(Entry::height).sum::<f32>()+10.).min(screen.height());
    let x=if let Some(p)=parent{if p.right()+max>screen.right(){p.left()-max}else{p.right()}}
        else if card{anchor.x-max}else if anchor.x+max+5.>screen.right(){anchor.x-max-5.}else{anchor.x+5.};
    let y=if !card && parent.is_none() && anchor.y+h>screen.bottom(){anchor.y-h}else{anchor.y};
    Rect::from_min_size(pos2(x.min(screen.right()-max).max(screen.left()),y.min(screen.bottom()-h).max(screen.top())),vec2(max,h))
}
fn draw(ui:&mut Ui,app:&mut App,r:Rect,entries:&[Entry],index:&mut Option<usize>,child:bool,active:bool,
    hovered:&mut Option<Op>,open:&mut Option<(Op,Pos2)>,action:&mut Option<Op>){
    let mut child_ui=ui.new_child(egui::UiBuilder::new().id_salt(("pack-menu",child)).max_rect(r));
    child_ui.spacing_mut().item_spacing=Vec2::ZERO;
    let font=FontId::proportional(13.);
    let moved=ui.input(|i|i.pointer.delta()!=Vec2::ZERO);
    let key=|k|active&&ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,k));
    let (down,up)=(key(egui::Key::ArrowDown),key(egui::Key::ArrowUp));
    if (down||up)&&!entries.is_empty(){
        let n=entries.len();
        let mut i=index.unwrap_or(if down{n-1}else{0});
        for _ in 0..n{
            i=if down{(i+1)%n}else{(i+n-1)%n};
            if !matches!(entries[i].op,Op::Separator|Op::Expanded){*index=Some(i);break;}
        }
    }
    let enter=key(egui::Key::Enter);
    let right=key(egui::Key::ArrowRight);
    let elapsed=Duration::from_millis(120);
    crate::ui::chats::popup_frame().inner_margin(0).show(&mut child_ui,|ui|{
        ui.set_width(r.width());
        egui::ScrollArea::vertical().id_salt(("pack-menu-scroll",child)).max_height(r.height()).show(ui,|ui|{
            ui.add_space(5.);
            for (i,e) in entries.iter().enumerate(){
                if matches!(e.op,Op::Separator|Op::Expanded){
                    let line=row(ui,e.height()).shrink2(vec2(0.,if e.op==Op::Expanded{4.}else{5.}));
                    ui.painter().rect_filled(line,0.,color("menuSeparatorFg"));continue;
                }
                let bounds=row(ui,e.height());
                if (down||up)&&*index==Some(i){ui.scroll_to_rect(bounds,None);}
                if !ui.is_rect_visible(bounds){continue;}
                let hit=button(ui,bounds,ui.scope_id().with(i));
                let over=hit.hovered() && (active||!child);
                let hot=if over && moved{*index=Some(i);true}else{*index==Some(i)};
                if hot{ui.painter().rect_filled(bounds,0.,color("windowBgOver"));}
                let fg=color(if e.red(){"attentionButtonFg"}else{"windowFg"});
                let center=bounds.left_center()+vec2(27.,0.);
                if let Op::To(k)=e.op{
                    let doc=app.emoji_panel.packs.iter().find(|p|p.set.id==k.id).and_then(|p|p.cover.clone())
                        .or_else(||app.emoji_panel.media.items(k.shelf())?.first().cloned());
                    if let Some(item)=doc{
                        app.emoji_panel.media.paint_preview(ui,&item,Rect::from_center_size(center,Vec2::splat(24.)),crate::ui::power::effective(ui.ctx()).emoji_panel,fg);
                    }else{app.emoji_panel.media.request_search_sets(std::iter::once(k.shelf()));}
                }else if let Some(img)=image(ui,e.img){
                    assets::paint_icon(ui.painter(),&img,Rect::from_center_size(center,Vec2::splat(24.)),if e.red(){fg}else{color("windowBoldFg")});
                }
                if e.op==Op::Bot{
                    let job=egui::text::LayoutJob::simple(e.title.clone(),FontId::proportional(11.),color("windowSubTextFg"),bounds.width()-24.);
                    let galley=ui.painter().layout_job(job);
                    ui.painter().galley(bounds.min+vec2(12.,6.),galley,color("windowSubTextFg"));
                }else{
                    paint_left_elided(ui,bounds,&e.title,font.clone(),fg,bounds.left()+54.,bounds.right()-if e.sub(){30.}else{8.});
                }
                if e.sub() && let Some(arrow)=image(ui,"arrow"){
                    let a=bounds.right_center()-vec2(18.,0.);
                    assets::paint_icon(ui.painter(),&arrow,Rect::from_center_size(a,Vec2::splat(24.)),color("windowBoldFg"));
                }
                let choose=hit.clicked()||(active&&enter&&hot);
                if over && moved && !child{
                    *hovered=Some(e.op);
                    if !e.sub(){*open=None;}
                    else{ui.ctx().request_repaint_after(elapsed);}
                }
                let delay=over&&e.sub()&&*hovered==Some(e.op)&&ui.input(|i|i.pointer.time_since_last_movement())>=elapsed.as_secs_f32();
                if e.sub()&&(choose||(hot&&right)||delay){
                    *open=Some((e.op,bounds.right_top()-vec2(0.,5.)));*hovered=None;
                }else if choose{*action=Some(e.op);}
            }
            ui.add_space(5.);
        });
    });
}
pub(super) fn show(root:&Ui,app:&mut App,state:&mut State,escape:bool){
    let Some(mut menu)=state.menu.take()else{return;};
    let entries=menu.entries(app);
    if entries.is_empty(){return;}
    let selector=menu.allow_effects && menu.destination(app).is_some()
        && entries.iter().any(|e|matches!(e.op,Op::Send(_)));
    let mut panel=state.effects.prepare(app,selector);
    if escape && panel.as_mut().is_some_and(|p|p.dismiss_submenu()) {
        state.menu=Some(menu);
        return;
    }
    if escape || (menu.sub.is_some()&&root.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::ArrowLeft))){
        if menu.sub.take().is_some(){menu.hover=None;menu.index[1]=None;state.menu=Some(menu);}
        return;
    }
    let mut action=None;
    let mut effect_action=None;
    let mut outside=false;
    let screen=root.ctx().content_rect();
    let id=Id::unique("sticker-popup");
    egui::Modal::new(id).area(egui::Modal::default_area(id).fixed_pos(screen.min))
        .frame(egui::Frame::NONE).backdrop_color(Color32::TRANSPARENT).show(root.ctx(),|ui|{
        ui.set_min_size(screen.size());
        let mut r=bounds_for(ui,&entries,menu.pos,menu.origin==Origin::Card,None);
        let geometry=panel.as_ref().map(|p|p.layout(r,menu.pos,screen));
        if let Some(layout)=geometry { r=layout.menu; }
        let outside_primary=ui.input(|i|i.pointer.any_pressed()&&i.pointer.interact_pos().is_some_and(|p|!r.contains(p)));
        if let (Some(p),Some(layout))=(&mut panel,geometry) {
            let base=p.base_menu();
            if base {
                draw(ui,app,r,&entries,&mut menu.index[0],false,true,&mut menu.hover,&mut menu.sub,&mut action);
            } else if !p.expanded(){
                let mut behind=ui.new_child(egui::UiBuilder::new().disabled());
                draw(&mut behind,app,r,&entries,&mut menu.index[0],false,false,&mut None,&mut None,&mut None);
            }
            let result=p.show(ui,app,layout,&entries);
            outside=result.outside;
            effect_action=result.action;
            return;
        }
        outside=outside_primary;
        let sub=menu.sub;
        draw(ui,app,r,&entries,&mut menu.index[0],false,sub.is_none(),&mut menu.hover,&mut menu.sub,&mut action);
        if let Some((op,anchor))=menu.sub{
            if Some(op)!=sub.map(|s|s.0){menu.index[1]=None;}
            let entries=menu.submenu(app,op);
            let pos=bounds_for(ui,&entries,anchor,false,Some(r));
            if ui.input(|i|i.pointer.interact_pos().is_some_and(|p|pos.contains(p))){outside=false;}
            draw(ui,app,pos,&entries,&mut menu.index[1],true,true,&mut menu.hover,&mut menu.sub,&mut action);
        }
    });
    if outside{return;}
    if let Some(choice)=effect_action {
        match choice {
            effects::Action::Premium=> {
                state.close_view();
                app.open_settings(crate::ui::SettingsPage::Premium);
            }
            effects::Action::Send(row,option)=>{
                let Some(target)=menu.destination(app) else{return;};
                let Some(item)=menu.item else{return;};
                let selection=row.select(target,&item);
                if !selection.permitted(app.account.premium){return;}
                let doc=delivery::Document::WithEffect(item,selection);
                if let Some(option)=option {
                    doc.choose(app,state,target,option);
                } else {
                    doc.primary(app,state,target);
                }
            }
        }
        return;
    }
    if let Some(op)=action{
        menu.select(op,root,state,app);
    }else{state.menu=Some(menu);}
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::telegram::stickers::test_set;
    #[test]
    fn sticker_and_gif_actions_match_the_origin_and_destination(){
        use crate::telegram::{stickers::test_item,gif_picker::test_gif};
        use Op::*;
        let ctx=egui::Context::default();
        let mut app=App::isolated(&ctx);
        app.account.id=7;
        app.selected_chat=Some(13);
        app.chats.push(crate::app::test_dialog(13));
        let picker=|app:&App,part,inline:bool|Menu::picker(Pos2::ZERO,part,Some(test_item(72)),
            inline.then(||test_gif(12,"abc").key),13).bound(app,None);
        let ops=|app:&App,m:Menu|m.entries(app).iter().map(|e|e.op).collect::<Vec<_>>();
        let (mute,later)=(Send(schedule::Choice::Sound(true)),Send(schedule::Choice::When));
        for (shelf,expected) in [
            (Shelf::Favorites,vec![mute,later,Fave(false),View]),
            (Shelf::Recent,vec![mute,later,Fave(true),View,ForgetSticker]),
            (Shelf::Set(82,39),vec![mute,later,Fave(true),View]),
            (Shelf::Gifs,vec![mute,later,Caption,SaveGif(false)])
        ]{assert_eq!(ops(&app,picker(&app,shelf,false)),expected);}
        assert_eq!(ops(&app,picker(&app,Shelf::Gifs,true)),[mute,later,SaveGif(true)]);
        app.emoji_panel.media.page(Shelf::Gifs,Ok(crate::telegram::stickers::Page::Items(vec![test_item(72)])));
        let m=picker(&app,Shelf::Gifs,true);
        assert_eq!(ops(&app,m.clone()),[mute,later,SaveGif(false)]);
        app.auth_generation+=1;
        assert_eq!(ops(&app,m),[SaveGif(false)]);
        app.selected_chat=Some(7);
        let me=Menu::picker(Pos2::ZERO,Shelf::Favorites,Some(test_item(1)),None,7).bound(&app,None);
        assert_eq!(ops(&app,me),[later,Fave(false),View]);
    }
    #[test]
    fn inline_selection_keeps_bot_key_and_old_target_cannot_send(){
        use crate::telegram::{TelegramHandle,stickers::test_item,gif_picker::test_gif};
        let ctx=egui::Context::default();
        let mut app=App::isolated(&ctx);
        let (worker,mut rx)=TelegramHandle::capture();
        app.worker=Some(worker);
        app.account.id=7;
        app.selected_chat=Some(13);
        app.chats.push(crate::app::test_dialog(13));
        let original=test_gif(12,"key").key;
        let menu=Menu::picker(Pos2::ZERO,Shelf::Gifs,Some(test_item(12)),Some(original.clone()),13).bound(&app,None);
        let mut state=State::default();
        let mut run=|m:Menu,app:&mut App,op|{
            let mut output=ctx.run_ui(egui::RawInput::default(),|ui|m.clone().select(op,ui,&mut state,app));
            output.textures_delta.clear();
        };
        let send=Op::Send(schedule::Choice::Sound(true));
        run(menu.clone(),&mut app,Op::Send(schedule::Choice::When));
        assert!(rx.try_recv().is_err());
        app.auth_generation+=1;
        run(menu,&mut app,send);
        assert!(rx.try_recv().is_err());
        let menu=Menu::picker(Pos2::ZERO,Shelf::Gifs,Some(test_item(12)),Some(original.clone()),13).bound(&app,None);
        run(menu,&mut app,send);
        let Command::SendInlineGif{key,target,silent,schedule,..}=rx.try_recv().unwrap()else{panic!("wrong send command")};
        assert_eq!(key,original);
        assert_eq!((target.chat,schedule,silent),(13,None,true));
    }
    #[test]
    fn shortcut_menu_tracks_membership_and_card_uses_different_copy_icon(){
        let ctx=egui::Context::default();
        let app=App::isolated(&ctx);
        let mut pack=IconPack{set:test_set(318,9,true),cover:None};
        let rows=|pack:&IconPack|Menu::shortcut(Pos2::ZERO,pack).entries(&app);
        let ops=|pack:&IconPack|rows(pack).iter().map(|e|e.op).collect::<Vec<_>>();
        assert_eq!(ops(&pack),[Op::Share,Op::CopyLink,Op::Separator,Op::Remove]);
        assert_eq!(rows(&pack)[1].img,"link");
        assert_eq!(rows(&pack).iter().map(Entry::height).sum::<f32>()+10.,123.);
        let mut card=Menu::shortcut(Pos2::ZERO,&pack);
        card.origin=Origin::Card;
        assert_eq!(card.entries(&app)[1].img,"copy");
        pack.set.installed_date=None;
        assert_eq!(ops(&pack),[Op::Existing,Op::Share,Op::CopyLink]);
        pack.set.short_name.clear();
        assert!(rows(&pack).is_empty());
    }
}
