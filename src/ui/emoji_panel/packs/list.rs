use super::*;
use crate::telegram::settings_security::labels::counted;

#[derive(Default,PartialEq,Eq,Copy,Clone,Hash,Debug)]
enum Tab{#[default] Installed,Featured,Archived}
impl Tab{
    fn label(self)->&'static str{match self{
        Self::Installed=>tr("lng_stickers_installed_tab","Стикеры"),
        Self::Featured=>tr("lng_stickers_featured_tab","Популярные"),
        Self::Archived=>tr("lng_stickers_archived_tab","Архив"),
    }}
}
#[derive(Default)]
pub(super) struct List{
    data:Manager,
    pub(super) attached:Option<Vec<Key>>,
    ready:bool,
    tab:Tab,
    initial:Vec<Key>,
    removed:HashSet<i64>,
    drag:Option<i64>,
    pub(super) archived_done:bool,
    pub(super) featured_done:bool,
    read:HashSet<i64>,
    read_at:Option<Instant>,
    old_offset:i32,
}
impl List{
    pub(super) fn known_count(&self)->usize{self.data.featured.packs.len()}
    pub(super) fn used(keys:Vec<Key>,items:Vec<IconPack>)->Self{
        let initial=items.iter().filter(|p|p.set.installed_date.is_some()&&!p.set.archived).map(|p|Key::new(&p.set)).collect();
        let mut list=Self{attached:Some(keys),ready:!items.is_empty(),initial,tab:Tab::Featured,featured_done:true,..Self::default()};
        list.data.featured.packs=items;
        list
    }
    pub(super) fn add_known(&mut self,items:Vec<IconPack>){
        for p in &items{
            let key=Key::new(&p.set);
            if p.set.installed_date.is_some()&&!p.set.archived&&!self.initial.contains(&key){self.initial.push(key);}
        }
        self.ready=!items.is_empty();
        self.data.featured.packs=items;
    }
    pub(super) fn replace(&mut self,data:Manager){
        self.initial=data.installed.iter().map(|p|Key::new(&p.set)).collect();
        self.ready=true;
        self.archived_done=data.archived.packs.len()>=data.archived.total;
        self.featured_done=data.featured.packs.len()>=data.featured.total;
        self.data=data;
    }
    pub(super) fn changes(&self)->Changes{
        let order=self.data.installed.iter().map(|p|p.set.id)
            .filter(|id|!self.removed.contains(id)).collect();
        let remove=self.initial.iter().copied().filter(|k|self.removed.contains(&k.id)).collect();
        Changes{initial:self.initial.clone(),order,remove,clear_recent:self.removed.contains(&0)}
    }
    fn tabs(&self)->impl Iterator<Item=Tab>{
        [Tab::Installed,Tab::Featured,Tab::Archived].into_iter().filter(|t|match t{
            Tab::Installed=>true,Tab::Featured=>!self.data.featured.packs.is_empty(),
            Tab::Archived=>!self.data.archived.packs.is_empty(),
        }||*t==self.tab)
    }
    pub(super) fn extend(&mut self,page:Listing,archive:bool){
        let (data,done)=if archive{(&mut self.data.archived,&mut self.archived_done)}
            else{self.old_offset+=page.packs.len() as i32;(&mut self.data.featured,&mut self.featured_done)};
        let before=data.packs.len();
        let mut ids=data.packs.iter().map(|p|p.set.id).collect::<HashSet<_>>();
        data.packs.extend(page.packs.into_iter().filter(|p|ids.insert(p.set.id)));
        data.unread.extend(page.unread);
        *done=data.packs.len()==before || data.packs.len()>=data.total;
    }
    pub(super) fn refresh(&mut self,pack:&Pack){
        for p in self.data.installed.iter_mut().chain(&mut self.data.archived.packs).chain(&mut self.data.featured.packs){
            if p.set.id==pack.set.id{
                p.set=pack.set.clone();
                p.cover=pack.items.first().cloned();
            }
        }
    }
    fn remove(&mut self,id:i64,archive:bool){
        self.removed.remove(&id);
        self.initial.retain(|k|k.id!=id);
        if let Some(i)=self.data.installed.iter().position(|p|p.set.id==id){
            let pack=self.data.installed.remove(i);
            if archive && !self.data.archived.packs.iter().any(|p|p.set.id==id){
                self.data.archived.packs.insert(0,pack);
                self.data.archived.total+=1;
            }
        }
    }
    pub(super) fn installed(&mut self,key:Key,op:Install,visible:Option<&Pack>,archived:&[i64]){
        if self.attached.is_some(){
            self.initial.retain(|k|*k!=key&&!archived.contains(&k.id));
            if op==Install::Add{self.initial.push(key);}
            for p in &mut self.data.featured.packs{
                if p.set.id==key.id&&op!=Install::Add||archived.contains(&p.set.id){p.set.installed_date=None;}
            }
            return;
        }
        if op==Install::Add && !self.initial.contains(&key){
            let pack=self.data.archived.packs.iter().chain(&self.data.featured.packs).find(|p|p.set.id==key.id).cloned()
                .or_else(||visible.map(|p|IconPack{set:p.set.clone(),cover:p.items.first().cloned()}));
            if let Some(p)=pack && !p.set.emojis&&!p.set.masks{
                self.initial.insert(0,key);
                self.data.installed.insert(0,p);
                if let Some(i)=self.data.archived.packs.iter().position(|p|p.set.id==key.id){
                    self.data.archived.packs.remove(i);
                    self.data.archived.total=self.data.archived.total.saturating_sub(1);
                }
            }
        }else if op!=Install::Add{
            self.remove(key.id,op==Install::Archive);
        }
        for id in archived{self.remove(*id,true);}
    }
    fn reposition(&mut self,id:i64,to:usize){
        if let Some(i)=self.data.installed.iter().position(|p|p.set.id==id)
            && to!=i && to<self.data.installed.len(){
            let row=self.data.installed.remove(i);
            self.data.installed.insert(to,row);
        }
    }
}
pub(super) fn count(n:usize,emoji:bool)->String{
    if emoji{counted("lng_custom_emoji_count",n,["{count} эмодзи";3])}
    else{counted("lng_stickers_count",n,["{count} стикер","{count} стикера","{count} стикеров"])}
}
fn tabs(ui:&mut Ui,list:&mut List,enabled:bool){
    let r=row(ui,43.);
    let tabs=list.tabs().collect::<Vec<_>>();
    let width=r.width()/tabs.len() as f32;
    let unread=list.data.featured.unread.len();
    for (i,tab) in tabs.into_iter().enumerate(){
        let cell=Rect::from_min_size(r.min+vec2(i as f32*width,0.),vec2(width,r.height()));
        let hit=button(ui,cell,ui.scope_id().with(("tab",tab)));
        if enabled && hit.clicked(){list.tab=tab;list.drag=None;}
        let active=tab==list.tab;
        let show_count=tab==Tab::Featured && unread>0;
        let badge=if show_count{(unread.ilog10()+1) as f32*7.+8.}else{0.};
        let max=cell.width()-badge-8.;
        let (title,w)=crate::ui::appearance::elided_text(ui,tab.label(),semibold(13.),color("windowFg"),max);
        let center=cell.center()-vec2(badge*0.5,0.);
        text(ui,&title,center,Align2::CENTER_CENTER,semibold(13.),color(if active{"activeButtonBg"}else{"windowSubTextFg"}));
        if active{ui.painter().rect_filled(Rect::from_center_size(pos2(center.x,r.bottom()-1.5),vec2(w+4.,3.)),1.,color("activeButtonBg"));}
        if show_count{
            let tag=Rect::from_center_size(pos2(center.x+(w+badge)*0.5+4.,center.y-2.),vec2(badge,15.));
            ui.painter().rect_filled(tag,7.5,color("activeButtonBg"));
            text(ui,&unread.to_string(),tag.center(),Align2::CENTER_CENTER,semibold(12.),color("activeButtonFg"));
        }
    }
}
enum Intent{View(Key),Install(Key),Move(i64,usize),Page(bool)}
fn cover(ui:&Ui,media:&mut Library,pack:Option<&IconPack>,recent:&[Item],center:Pos2,enabled:bool)->bool{
    let item=match pack{
        None=>recent.first().cloned(),
        Some(p)=>p.cover.clone().or_else(||{
            let shelf=Key::new(&p.set).shelf();
            media.request_search_sets(std::iter::once(shelf));
            media.items(shelf)?.iter().min_by_key(|i|p.set.thumb_document_id!=Some(i.doc.id())).cloned()
        }),
    };
    item.is_some_and(|item|{
        media.paint_preview(ui,&item,Rect::from_center_size(center,Vec2::splat(32.)),enabled,Color32::WHITE)
            || media.preview_failed(item.doc.id())
    })
}
fn body(ui:&mut Ui,list:&mut List,media:&mut Library,enabled:bool,h:f32)->Option<Intent>{
    let tab=list.tab;
    let installed=tab==Tab::Installed;
    let skip=usize::from(installed&&!list.data.recent.is_empty());
    let rows=match tab{Tab::Installed=>&list.data.installed,Tab::Featured=>&list.data.featured.packs,Tab::Archived=>&list.data.archived.packs};
    let n=rows.len()+skip;
    let mut intent=None;
    egui::ScrollArea::vertical().id_salt(("stickers",tab)).max_height(h).auto_shrink([false,false])
        .show_rows(ui,52.,n,|ui,range|{
        let top=ui.cursor().min.y-range.start as f32*52.;
        if n>0 && range.end+3>=n && enabled{
            if tab==Tab::Featured&&!list.featured_done{intent=Some(Intent::Page(false));}
            if tab==Tab::Archived&&!list.archived_done{intent=Some(Intent::Page(true));}
        }
        for i in range{
            let r=row(ui,52.);
            let pack=i.checked_sub(skip).and_then(|j|rows.get(j));
            let id=pack.map_or(0,|p|p.set.id);
            let uid=ui.scope_id().with(("sticker-set",id));
            let removed=list.removed.contains(&id);
            let (left,right)=if installed{(38.,if removed{92.}else{55.})}else{(0.,105.)};
            let action=Rect::from_min_size(pos2(r.right()-right,r.top()),vec2(right,52.));
            let drag=Rect::from_min_size(r.min,vec2(50.,52.));
            let hit=button(ui,Rect::from_min_max(pos2(if installed{drag.right()}else{r.left()},r.top()),action.left_bottom()),uid);
            if hit.hovered()||list.drag==Some(id){ui.painter().rect_filled(r,0.,color("windowBgOver"));}
            if enabled && (hit.clicked()||hit.secondary_clicked()) && let Some(p)=pack{
                intent=Some(Intent::View(Key::new(&p.set)));
            }
            let mid=r.center().y;
            let toggle=button(ui,action,uid.with("action"));
            let action_color=color(if toggle.hovered(){"windowFg"}else{"windowSubTextFg"});
            if installed && pack.is_some(){
                let handle=ui.interact(drag,uid.with("move"),Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab);
                icon(ui,pos2(r.left()+28.,mid),"stickers_reorder",resource!("stickers_reorder"),action_color);
                if enabled && handle.drag_started_by(egui::PointerButton::Primary){list.drag=Some(id);}
            }
            if installed {
                if removed{text(ui,tr("lng_stickers_return","Вернуть"),pos2(r.right()-17.,mid),Align2::RIGHT_CENTER,semibold(13.),color("windowActiveTextFg"));}
                else {icon(ui,pos2(r.right()-32.,mid),"sticker-remove",resource!("info/info_media_delete"),action_color);}
                if enabled && toggle.clicked() && !list.removed.remove(&id){list.removed.insert(id);}
            }else if let Some(p)=pack{
                let key=Key::new(&p.set);
                let added=list.initial.contains(&key)&&!removed;
                let label=if added{tr("lng_stickers_featured_installed","Добавлено")}else{tr("lng_stickers_featured_add","Добавить")};
                let rect=Rect::from_center_size(pos2(r.right()-56.,mid),vec2(81.,26.));
                if !added{ui.painter().rect_filled(rect,13.,color(if toggle.hovered(){"activeButtonBgOver"}else{"activeButtonBg"}));}
                text(ui,label,rect.center(),Align2::CENTER_CENTER,semibold(13.),color(if added{"windowActiveTextFg"}else{"activeButtonFg"}));
                if enabled&&!added&&toggle.clicked()&&!list.removed.remove(&id){intent=Some(Intent::Install(key));}
            }
            let loaded=cover(ui,media,pack,&list.data.recent,pos2(r.left()+left+34.,mid),enabled);
            let title=pack.map_or(tr("lng_recent_title","Недавние"),|p|p.set.title.as_str());
            let n=pack.map_or(list.data.recent.len(),|p|p.set.count.max(0) as usize);
            let x=r.left()+left+66.;
            let unread=tab==Tab::Featured&&list.data.featured.unread.contains(&id);
            let w=paint_left_elided(ui,r.translate(vec2(0.,-10.)),title,semibold(13.),color("windowFg"),x,action.left()-if unread{13.}else{3.});
            paint_left_elided(ui,r.translate(vec2(0.,9.)),&count(n,pack.is_some_and(|p|p.set.emojis)),FontId::proportional(13.),color("windowSubTextFg"),x,action.left()-3.);
            if unread{
                ui.painter().circle_filled(pos2(x+w+7.5,mid-10.),2.5,color("msgFileInBg"));
                if enabled && loaded && ui.clip_rect().contains_rect(r){
                    list.read.insert(id);
                    list.read_at.get_or_insert_with(Instant::now);
                }
            }
            if removed{ui.painter().rect_filled(Rect::from_min_max(r.left_top(),action.left_bottom()),0.,color("windowBg").gamma_multiply(0.6));}
        }
        if let Some(id)=list.drag && let Some(pos)=ui.input(|i|i.pointer.interact_pos()){
            let to=(((pos.y-top)/52.) as usize).saturating_sub(skip).min(rows.len().saturating_sub(1));
            if !ui.input(|i|i.pointer.primary_down()){list.drag=None;}
            if enabled{intent=Some(Intent::Move(id,to));}
            if pos.y<ui.clip_rect().top()+18. || pos.y>ui.clip_rect().bottom()-18.{
                ui.scroll_with_delta(vec2(0.,if pos.y<ui.clip_rect().center().y{10.}else{-10.}));
                ui.ctx().request_repaint();
            }
        }
    });
    intent
}
pub(super) fn show(root:&Ui,app:&mut App,state:&mut State,top:bool,escape:bool){
    let free=top&&!state.busy();
    let Some(list)=state.list.as_mut() else{return};
    let size=bounds(root,546.);
    let mut intent=None;
    let layer=overlay(Id::unique("sticker-list")).show(root.ctx(),|ui|{
        ui.spacing_mut().item_spacing=Vec2::ZERO;
        ui.set_width(size.x);
        let attached=list.attached.is_some();
        if attached{
            let title=row(ui,48.);
            text(ui,tr("lng_custom_emoji_used_sets","Наборы эмодзи"),title.left_center()+vec2(24.,0.),Align2::LEFT_CENTER,semibold(16.),color("windowFg"));
        }else if list.ready{tabs(ui,list,free);}
        let h=(size.y-54.-if attached{48.}else if list.ready{43.}else{0.}).max(1.);
        if list.ready{intent=body(ui,list,&mut app.emoji_panel.media,free,h);}
        else{let rect=row(ui,h);loading(ui,rect);}
        let footer=row(ui,54.);
        modal_footer_button(ui,footer,footer.right()-10.,if attached{tr("lng_close","Закрыть")}else{tr("lng_about_done","Готово")},free).0
    });
    let mut action=None;
    match intent{
        Some(Intent::View(k))=>action=Some(Action::Load(Reference::Id(k))),
        Some(Intent::Install(k))=>action=Some(Action::Install(k,Install::Add)),
        Some(Intent::Move(id,to))=>list.reposition(id,to),
        Some(Intent::Page(a))=>if !state.pending.values().any(|op|matches!(op,Action::FeaturedPage(_)|Action::ArchivePage(_))){
            action=Some(if a{Action::ArchivePage(list.data.archived.packs.last().map_or(0,|p|p.set.id))}else{Action::FeaturedPage(list.old_offset)});
        }
        None=>{}
    }
    let close=top&&(layer.inner||escape||layer.backdrop_response.clicked());
    if let Some(at)=list.read_at && (close||at.elapsed()>=Duration::from_secs(1)) && free{
        let ids=list.read.drain().collect::<Vec<_>>();
        for id in &ids{list.data.featured.unread.remove(id);}
        list.read_at=None;
        state.request(app,Action::MarkFeatured(ids));
    }else if list.read_at.is_some(){root.ctx().request_repaint_after(Duration::from_millis(500));}
    if close{state.close_list(app);}
    else if let Some(Action::Load(r))=action{state.load(app,r,None);}
    else if let Some(action)=action{state.request(app,action);}
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::telegram::stickers::test_set;
    fn pack(id:i64)->IconPack{IconPack{set:test_set(id,5,false),cover:None}}
    #[test]
    fn undo_removal_and_cancel_reorder_are_net_noops(){
        let mut list=List::default();
        list.replace(Manager{installed:vec![pack(11),pack(12),pack(13)],..Default::default()});
        list.removed.extend([0,11]);
        let changes=list.changes();
        assert!(changes.clear_recent&&changes.dirty());
        assert!(!changes.reordered());
        assert_eq!(changes.order,[12,13]);
        list.removed.clear();
        assert!(!list.changes().dirty());
        list.reposition(13,0);
        assert_eq!(list.changes().order,[13,11,12]);
        list.reposition(13,2);
        assert!(!list.changes().dirty());
        list.data.archived.packs.push(pack(27));
        list.data.archived.total=1;
        list.installed(Key::new(&pack(27).set),Install::Add,None,&[12]);
        let changes=list.changes();
        assert!(!changes.dirty());
        assert_eq!(changes.order,[27,11,13]);
        assert_eq!(list.data.archived.total,1);
        assert_eq!(list.data.archived.packs[0].set.id,12);
    }
}
