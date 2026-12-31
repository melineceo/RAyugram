//! Shared selector body. The field belongs to the scroll area, the
//! category bar does not. Keep the same input state while scrolling.
use super::{*,super::{EmojiSearch,Words,IconGroup,IconPack,OrderedResults,avatar,grid,packs,update_search}};
use crate::{
    telegram::{gif_picker,settings_security::labels::tr},
    ui::{scroll,assets,channel_tools::resource},
};
use eframe::egui::{Ui,Response,vec2};

const HOLD:f64=0.5;
const TOP:f32=48.;
const SKIP:f32=11.;
const HEADING:f32=33.;
const FOOTER:f32=37.;

pub(super) struct Press{
    id:egui::Id,
    since:f64,
    preview:Option<Item>,
    remove:bool,
}
impl Library{
    pub(in crate::ui::emoji_panel) fn show(&mut self,ui:&mut Ui,tab:Tab,chat:i64,mut body:Rect,words:&Words,groups:&[IconGroup],connected:bool,send:bool){
        let poll = !send && tab == Tab::Stickers;
        let owner=(chat,send,poll);
        if self.gallery_owner.is_some_and(|last|last!=owner){
            self.cancel_inline_gifs();
            self.sticker_query=Default::default();
            self.matches.cancel();
            self.sticker_jump=Some(Shelf::Recent);
            self.held=None;
        }
        self.gallery_owner=Some(owner);
        let gif=tab==Tab::Gifs;
        let footer = if poll {
            let r=Rect::from_min_size(body.min,vec2(body.width(),FOOTER));
            body.min.y=r.bottom();
            self.mark_inline_grid_visible();
            r
        } else {
            let r=Rect::from_min_size(body.left_bottom()-vec2(0.,FOOTER),vec2(body.width(),FOOTER));
            body.max.y=r.top();
            body.min.y+=1.;
            r
        };
        if !body.is_positive(){return;}
        if gif{
            if connected{self.request(Shelf::GifSections);}
            self.gif_body(ui,chat,body,groups,send);
        }else{
            self.request(Shelf::Favorites);
            self.request(Shelf::Recent);
            self.request(Shelf::Installed);
            if connected{self.request(Shelf::StickerGroups);}
            self.sticker_body(ui,chat,body,words,connected);
        }
        self.footer(ui,footer,chat,gif,send);
        if !ui.input(|i|i.pointer.primary_down()){
            self.held=None;
        }else if let Some(press)=&self.held{
            if let Some(item)=press.preview.clone(){self.enlarge(ui,&item);}
            else if !press.remove{
                let remaining=HOLD-(ui.input(|i|i.time)-press.since);
                if remaining>0.{ui.ctx().request_repaint_after(Duration::from_secs_f64(remaining));}
            }
        }
    }

    fn in_poll(&self) -> bool {
        matches!(self.gallery_owner, Some((_, _, true)))
    }

    pub(in crate::ui::emoji_panel) fn take_poll_choice(&mut self) -> Option<Item> {
        self.poll_choice.take()
    }

    pub(in crate::ui) fn close_poll_picker(&mut self) {
        if self.in_poll() {
            self.matches.cancel();
            self.poll_choice = None;
            self.held = None;
            self.sticker_jump = Some(Shelf::Recent);
            self.sticker_query = Default::default();
            self.gallery_owner = None;
        }
    }

    pub(super) fn action(&mut self,ui:&Ui,hit:&Response,part:Shelf,item:Option<&Item>,
        inline:Option<&gif_picker::Key>,chat:i64,send:bool)->bool{
        let (now,down,pressed,point)=ui.input(|i|(i.time,i.pointer.primary_down(),i.pointer.primary_pressed(),i.pointer.interact_pos()));
        let can_remove=send && inline.is_none() && matches!(part,Shelf::Favorites|Shelf::Gifs);
        let remove=can_remove && hit.contains_pointer() && delete_corner(ui,hit.rect,point);
        if hit.is_pointer_button_down_on() && pressed && down{
            self.held=Some(Press{id:hit.id,since:now,preview:None,remove});
        }
        if let Some(press)=&mut self.held{
            if down && !press.remove && now-press.since>=HOLD
                && hit.contains_pointer() && (press.preview.is_some()||press.id==hit.id)
                && let Some(item)=item{
                press.preview=Some(item.clone());
            }
            if press.preview.is_some()||press.id!=hit.id||press.remove!=remove||now-press.since>=HOLD{return false;}
        }
        if send{packs::picker(ui,hit,part,item,inline,chat);}
        if !hit.clicked(){return false;}
        if remove{
            if let Some(item)=item{packs::forget(ui,chat,part,item.doc.id());}
            return false;
        }
        true
    }
    fn sticker_body(&mut self,ui:&mut Ui,chat:i64,body:Rect,words:&Words,connected:bool){
        let mut search=std::mem::take(&mut self.sticker_query);
        search.stickers=true;
        let groups=self.sticker_groups.clone().unwrap_or_default();
        let mut container=ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt(("sticker-panel",chat,self.in_poll())));
        container.shrink_clip_rect(body);
        container.spacing_mut().item_spacing=Vec2::ZERO;
        let grid=Cells::new(body.width());
        let mut area=scroll::vertical(&container,"sticker-documents",false).auto_shrink([false,false]).max_height(body.height());
        if let Some(key)=self.sticker_jump.take(){
            let offset=self.sections(grid).find(|(part,_,_,_)|*part==key).map_or(0.,|(_,y,_,_)|y);
            area=area.vertical_scroll_offset(if key==Shelf::Recent{0.}else{offset});
        }
        let scroll=area.show(&mut container,|ui|{
            let origin=ui.next_widget_position();
            let mut field=Rect::from_min_size(origin,body.size()-vec2(3.,0.));
            let changed=avatar::search_field(ui,&mut search,&groups,self,&mut field,"sticker-query",vec2(8.,10.));
            update_search(ui,&mut search,words,&groups,self,connected,changed);
            if changed{self.sticker_jump=Some(Shelf::Recent);}
            ui.allocate_space(vec2(body.width(),TOP));
            if search.active(){
                if connected && !search.sticker_keys.is_empty() {
                    let sets=self.sets.iter().map(|s|s.key).collect::<Vec<_>>();
                    self.request_search_sets(sets.into_iter());
                }
                let owner=self.search_owner.filter(|_|connected && search.pack.is_none());
                if self.matches.update(&search.sticker_keys,owner,ui.input(|i|i.time),|cmd|self.commands.push(cmd)){
                    search.ordered=None;
                }
                self.results(ui,chat,grid,&mut search);
            }else{
                self.matches.cancel();
                self.sections_body(ui,chat,body,grid,origin);
            }
            ui.add_space(SKIP);
        });
        scroll::overlay(&container,&scroll,scroll::Kind::Dialogs);
        if scroll.state.clamped_offset().y+body.height()*5.>scroll.content_size.y
            && search.pack.is_none() && search.loading.is_none() && let Some(next)=search.search_next.take()
            && let Some(query)=search.requested.as_mut(){
            search.loading=Some(Instant::now());
            query.offset=next;
            self.commands.push(Command::SearchComposerEmoji{query:query.clone()});
        }
        self.sticker_query=search;
    }

    fn sections(&self,grid:Cells)->impl Iterator<Item=(Shelf,f32,f32,usize)>+'_{
        let faves=self.items(Shelf::Favorites).map_or(0,<[Item]>::len);
        let recent=visible_recent(&self.recent,self.unlimited_recent).len();
        let mut top=TOP;
        [(Shelf::Favorites,faves),(Shelf::Recent,recent)].into_iter()
            .chain(self.sets.iter().map(|set|(set.key,self.items(set.key).map_or(set.info.set.count.max(0)as usize,<[Item]>::len))))
            .filter(|(_,n)|*n>0)
            .map(move |(key,n)|{
                let header=match key{
                    Shelf::Favorites=>SKIP,
                    Shelf::Recent if faves==0=>SKIP,
                    _=>HEADING,
                };
                let y=top;
                top+=header+grid.height(n);
                (key,y,header,n)
            })
    }
    fn sections_body(&mut self,ui:&mut Ui,chat:i64,body:Rect,grid:Cells,origin:egui::Pos2){
        let mut active=Shelf::Recent;
        let mut height=TOP;
        let mut visible=Vec::new();
        let mut last_top=0.;
        let clip=ui.clip_rect();
        for (part,top,header,count) in self.sections(grid){
            last_top=top;
            height=top+header+grid.height(count);
            if origin.y+top<=clip.top()+0.5{active=part;}
            if origin.y+height>clip.top()&&origin.y+top<clip.bottom(){
                visible.push((part,top,header,count));
            }
        }
        self.active=if active==Shelf::Favorites{Shelf::Recent}else{active};
        if height<=TOP{
            if let Some(key)=[Shelf::Installed,Shelf::Recent,Shelf::Favorites].into_iter().find(|s|self.errors.contains_key(s)){
                ui.label(&self.errors[&key]);
                if ui.button(tr("lng_retry","Повторить")).clicked(){self.errors.remove(&key);}
            }else if !self.in_poll()&&self.installed&&self.items(Shelf::Recent).is_some()&&self.items(Shelf::Favorites).is_some(){
                ui.vertical_centered(|ui|{
                    if ui.link(tr("lng_stickers_manage","Управление стикерами")).clicked(){packs::settings(ui);}
                });
            }
            return;
        }
        let total=height.max(last_top+body.height()-SKIP);
        ui.allocate_space(vec2(body.width(),total-TOP));
        for (part,y,header,n) in visible{
            let row=Rect::from_min_size(origin+vec2(0.,y),vec2(body.width(),header));
            if header==HEADING&&ui.is_rect_visible(row){
                if part==Shelf::Recent{grid::header(ui,row,tr("lng_recent_stickers","Недавние"));}
                else if let Some(set)=self.sets.iter().find(|s|s.key==part){
                    grid::header(ui,row,&set.title);
                    if !self.in_poll(){packs::heading(ui,row.translate(vec2(5.,-3.)),&set.info,chat);}
                }
            }
            if let Some(err)=self.errors.get(&part){
                let mut retry=ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(row.left_bottom(),vec2(body.width(),grid.width))));
                retry.label(err);
                if retry.button(tr("lng_retry","Повторить")).clicked(){self.errors.remove(&part);}
                continue;
            }
            if !self.pages.contains_key(&part)&&self.requests.len()<3{self.request(part);}
            let start=row.left_bottom();
            for i in grid.visible(clip,start,n){
                let index=if part==Shelf::Recent{self.recent[i]}else{i};
                let item=self.items(part).and_then(|v|v.get(index)).cloned();
                self.sticker(ui,chat,grid.rect(start,i),part,item.as_ref(),false);
            }
        }
    }

    fn sticker(&mut self,ui:&mut Ui,chat:i64,cell:Rect,part:Shelf,item:Option<&Item>,found:bool){
        let art=cell.shrink(3.);
        let Some(item)=item else{
            ui.painter().rect_filled(art,5.,palette_color("windowBgOver"));
            return;
        };
        let id=egui::Id::unique(("selector-document",chat,part,item.doc.id()));
        let id=if self.in_poll(){id.with("poll")}else{id};
        let response=ui.interact(cell,if found{id.with("cloud")}else{id},Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.hovered(){ui.painter().rect_filled(cell,8.,palette_color("windowBgOver"));}
        if !self.paint_grid_preview(ui,item,art,crate::ui::power::effective(ui.ctx()).panel_stickers,Color32::WHITE,Self::STICKER_RADIUS){
            if self.preview_failed(item.doc.id())&&let Some(index)=super::super::emoji::index_of(&item.emoji){
                super::super::emoji::paint_emoji(ui.painter(),index,Rect::from_center_size(cell.center(),Vec2::splat(24.)),Color32::WHITE);
            }else{
                ui.painter().rect_filled(art,5.,palette_color("windowBgOver"));
            }
        }
        if item.premium_sticker(){super::super::input::stickers::mark(ui,cell,self.premium);}
        let poll=self.in_poll();
        if self.action(ui,&response,part,Some(item),None,chat,!poll){
            if poll { self.poll_choice=Some(item.clone()); }
            else { self.picked=Some(item.clone()); }
        }
    }
}

#[derive(Clone,Copy)]
struct Cells{width:f32,left:f32,cols:usize,full:f32}
impl Cells{
    fn new(full:f32)->Self{
        let available=(full.floor()-19.).max(1.);
        let cols=(available/64.).floor().max(1.)as usize;
        let width=(available/cols as f32).floor();
        let left=((full-width*cols as f32)*0.5).ceil();
        Self{width,left,cols,full}
    }
    fn height(self,n:usize)->f32{self.width*n.div_ceil(self.cols)as f32}
    fn rect(self,origin:egui::Pos2,i:usize)->Rect{
        Rect::from_min_size(origin+vec2(self.left+(i%self.cols)as f32*self.width,(i/self.cols)as f32*self.width),Vec2::splat(self.width))
    }
    fn visible(self,clip:Rect,origin:egui::Pos2,count:usize)->std::ops::Range<usize>{
        let start=((clip.top()-origin.y)/self.width).floor().max(0.)as usize;
        let end=((clip.bottom()-origin.y)/self.width).ceil().max(0.)as usize;
        (start*self.cols).min(count)..(end*self.cols).min(count)
    }
}

fn delete_corner(ui:&Ui,r:Rect,pointer:Option<egui::Pos2>)->bool{
    let mask=assets::load_adaptive_mask(ui.ctx(),"sticker-remove-bg",resource!("emoji/emoji_delete_bg"));
    let glyph=assets::load_adaptive_mask(ui.ctx(),"sticker-remove",resource!("emoji/emoji_delete"));
    let size=Vec2::splat(14.);
    let rect=Rect::from_min_size(r.right_top()-vec2(size.x,0.),size);
    let over=pointer.is_some_and(|pos|rect.contains(pos));
    for (image,color,alpha) in [(&mask,"stickerPanDeleteBg",if over{0.5}else{0.3}),(&glyph,"stickerPanDeleteFg",if over{1.}else{0.8})]{
        assets::paint_icon(ui.painter(),image,rect,palette_color(color).gamma_multiply(alpha));
    }
    over
}

fn key(pack:&IconPack)->Shelf{Shelf::Set(pack.set.id,pack.set.access_hash)}
impl Library{
    fn matching_stickers(&self,state:&EmojiSearch,revision:(u64,usize,usize,bool,bool))->OrderedResults{
        use crate::telegram::stickers::packs::Reference;
        let installed=self.sets.iter().map(|s|s.info.set.id).collect::<HashSet<_>>();
        let mut seen=HashSet::new();
        let shortcuts=self.sets.iter().map(|s|&s.info)
            .filter(|p|state.group.is_none()&&avatar::matching_pack(p,state.query.trim()))
            .chain(&state.search_packs)
            .filter(|p|(!self.only_added||installed.contains(&p.set.id))&&seen.insert(p.set.id))
            .cloned().collect();
        // AyuGram lays out the ranked emoji matches and the text search
        // response as separate grids. The second section starts on a new row.
        let mut items=self.matches.ranked(self,&state.sticker_keys);
        let filtered_count=items.len();
        // fillFoundStickersRow is independent of fillFilteredStickersRow.
        // Keep Telegram's grid intact even if it repeats a local match.
        for item in &state.search{
            if self.only_added&&!matches!(Reference::from_item(item),Some(Reference::Id(k))if installed.contains(&k.id)){continue;}
            items.push(item.clone());
        }
        OrderedResults{revision,recents:Vec::new(),filtered_count,items,shortcuts}
    }

    fn results(&mut self,ui:&mut Ui,chat:i64,cells:Cells,state:&mut EmojiSearch){
        let revision=(self.page_revision,state.search.len(),state.search_packs.len(),self.only_added,self.premium);
        if state.ordered.as_ref().is_none_or(|o|o.revision!=revision){
            state.ordered=Some(self.matching_stickers(state,revision));
        }
        let ordered=state.ordered.as_ref().unwrap();
        let current=state.pack.filter(|s|ordered.shortcuts.iter().any(|p|key(p)==*s));
        let target=(!self.in_poll()).then_some(chat);
        let toggle=avatar::sticker_shortcuts(ui,self,cells.full,&ordered.shortcuts,current,target);
        if let Some(s)=current{self.request(s);}
        if ordered.shortcuts.is_empty(){ui.add_space(SKIP);}
        let part=current.unwrap_or(Shelf::Installed);
        let count=if current.is_some(){
            self.items(part).map_or(0,<[Item]>::len)
        }else{ordered.items.len()};
        if let Some(error)=current.and_then(|s|self.errors.get(&s)).or(state.search_error.as_ref()){
            ui.label(error);
            if ui.button(tr("lng_retry","Повторить")).clicked(){
                if let Some(s)=current{self.errors.remove(&s);}
                else if let Some(query)=state.requested.clone(){
                    state.search_error=None;
                    state.loading=Some(Instant::now());
                    self.commands.push(Command::SearchComposerEmoji{query});
                }
            }
        }else if count==0&&state.loading.is_none()&&state.search_after.is_none()&&current.is_none(){
            let p=ui.clip_rect().center();
            ui.painter().text(p,egui::Align2::CENTER_CENTER,tr("lng_stickers_nothing_found","Стикеры не найдены"),egui::FontId::proportional(13.),palette_color("emojiPanHeaderFg"));
        }
        let first=if current.is_some(){count}else{ordered.filtered_count};
        for section in [0..first,first..count].into_iter().filter(|range|!range.is_empty()){
            if section.start!=0{ui.add_space(SKIP);}
            let start=ui.next_widget_position();
            ui.allocate_space(vec2(cells.full,cells.height(section.len())));
            for slot in cells.visible(ui.clip_rect(),start,section.len()){
                let i=section.start+slot;
                let item=if current.is_some(){self.items(part).and_then(|items|items.get(i)).cloned()}else{Some(ordered.items[i].clone())};
                self.sticker(ui,chat,cells.rect(start,slot),part,item.as_ref(),i>=first);
            }
        }
        if let Some(next)=toggle{
            state.pack=next;
            self.sticker_jump=Some(Shelf::Recent);
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::{
        telegram::{TelegramHandle,stickers::{test_item,test_set,packs::Action}},
        app::RAyugramApp as App,
    };
    #[test]
    fn rows_use_source_sizes_and_scroll_targets_in_both_panels(){
        let mut lib=Library::default();
        let set=test_set(6,30,false);
        lib.page(Shelf::Installed,Ok(Page::Sets(vec![Set{key:Shelf::Set(6,123),creator:false,installed:42,hash:0,
            title:set.title.clone(),info:IconPack{set,cover:None}}])));
        lib.page(Shelf::Favorites,Ok(Page::Items((1..=5).map(test_item).collect())));
        lib.page(Shelf::Recent,Ok(Page::Items((1..=20).map(test_item).collect())));
        let grid=Cells::new(292.);
        assert_eq!(grid.cols,4);
        assert_eq!(grid.width,68.);
        assert_eq!(grid.left,10.);
        let sections=lib.sections(grid).collect::<Vec<_>>();
        assert_eq!(sections,[(Shelf::Favorites,48.,11.,5),(Shelf::Recent,195.,33.,15),(Shelf::Set(6,123),500.,33.,30)]);
        assert_eq!(grid.rect(egui::pos2(960.,127.),0).center(),egui::pos2(1004.,161.));
        let wide=Cells::new(345.);
        assert_eq!(wide.cols,5);
        assert_eq!(wide.width,65.);
        lib.page(Shelf::Favorites,Ok(Page::Items(Vec::new())));
        assert_eq!(lib.sections(grid).next(),Some((Shelf::Recent,48.,11.,20)));
    }

    fn draw(ctx:&egui::Context,app:&mut App,tab:Tab,time:f64,pos:Option<(egui::Pos2,Option<bool>)>){
        let mut events=Vec::new();
        if let Some((pos,button))=pos{
            events.push(egui::Event::PointerMoved(pos));
            if let Some(pressed)=button{
                events.push(egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE});
            }
        }
        let mut out=ctx.run_ui(egui::RawInput{events,time:Some(time),..Default::default()},|ui|{
            app.emoji_panel.media.show(ui,tab,81,Rect::from_min_size(egui::pos2(10.,24.),vec2(292.,417.)),&Words::default(),&[],false,true);
            app.emoji_panel.media.end_preview_frame();
            packs::show(ui,app);
        });
        out.textures_delta.clear();
    }
    fn sample(ctx:&egui::Context,shelf:Shelf)->App{
        crate::ui::theme::install_theme(ctx);
        let mut app=App::isolated(ctx);
        app.account.id=7;
        app.selected_chat=Some(81);
        app.emoji_panel.media.page(shelf,Ok(Page::Items(vec![test_item(100),test_item(101)])));
        app
    }
    fn rect(ctx:&egui::Context,s:Shelf,id:i64)->Rect{
        ctx.read_response(egui::Id::unique(("selector-document",81_i64,s,id))).expect("document in view").rect
    }
    #[test]
    fn poll_selector_handles_a_favorite_in_place_without_sending_or_forgetting() {
        let ctx = egui::Context::default();
        let mut app = sample(&ctx, Shelf::Favorites);
        let (worker,mut rx) = TelegramHandle::capture();
        app.worker = Some(worker);
        let gallery = &mut app.emoji_panel.media;
        gallery.page(Shelf::Recent,Ok(Page::Items(vec![test_item(100),test_item(102)])));
        let frame = |gallery: &mut Library, events| {
            let mut out = ctx.run_ui(egui::RawInput {events,..Default::default()}, |ui| {
                let bounds = Rect::from_min_size(egui::pos2(308.,374.),vec2(344.,322.));
                gallery.show(ui,Tab::Stickers,81,bounds,&Words::default(),&[],false,false);
                gallery.end_preview_frame();
            });
            out.textures_delta.clear();
        };
        frame(gallery,vec![]);
        frame(gallery,vec![]);
        let hit = |shelf,doc:i64| ctx.read_response(
            egui::Id::unique(("selector-document",81_i64,shelf,doc)).with("poll")
        );
        let favorite = hit(Shelf::Favorites,100).unwrap().rect;
        assert_eq!(favorite.center(),egui::pos2(350.5,502.5));
        assert!(hit(Shelf::Recent,100).is_none());
        assert_eq!(hit(Shelf::Recent,102).unwrap().rect.center().y,600.5);
        let pos = favorite.right_top()+vec2(-6.,6.);
        for button in [egui::PointerButton::Secondary, egui::PointerButton::Primary] {
            for pressed in [true,false] {
                frame(gallery,vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton{pos,button,pressed,modifiers:Default::default()},
                ]);
            }
            let choice = gallery.take_poll_choice().map(|v|v.doc.id());
            assert_eq!(choice,(button==egui::PointerButton::Primary).then_some(100));
            assert!(gallery.picked.is_none() && rx.try_recv().is_err());
            assert_eq!(gallery.items(Shelf::Favorites).unwrap().len(),2);
        }
        gallery.close_poll_picker();
        assert!(!gallery.in_poll() && gallery.held.is_none());
    }

    #[test]
    fn search_field_reserves_only_one_row_before_the_first_gif(){
        let ctx=egui::Context::default();
        let mut app=sample(&ctx,Shelf::Gifs);
        for t in [0.,0.25] {
            draw(&ctx,&mut app,Tab::Gifs,t,None);
            let hit=rect(&ctx,Shelf::Gifs,100);
            assert_eq!(hit.min,egui::pos2(18.,78.));
            assert_eq!(hit.height(),96.);
        }
    }
    #[test]
    fn favorite_and_gif_corners_remove_only_the_chosen_document_without_sending(){
        for (tab,shelf) in [(Tab::Stickers,Shelf::Favorites),(Tab::Gifs,Shelf::Gifs)]{
            for same_chat in [true,false]{
                let ctx=egui::Context::default();
                let mut app=sample(&ctx,shelf);
                let (worker,mut rx)=TelegramHandle::capture();
                app.worker=Some(worker);
                draw(&ctx,&mut app,tab,0.,None);
                draw(&ctx,&mut app,tab,0.1,None);
                let pos=rect(&ctx,shelf,101).right_top()+vec2(-6.,6.);
                draw(&ctx,&mut app,tab,0.15,Some((pos,Some(true))));
                assert!(rx.try_recv().is_err());
                if !same_chat{app.selected_chat=Some(82);}
                draw(&ctx,&mut app,tab,0.22,Some((pos,Some(false))));
                assert!(app.emoji_panel.media.picked.is_none());
                if same_chat{
                    let Ok(Command::StickerPacks(request))=rx.try_recv() else{panic!("no removal");};
                    assert_eq!(request.account,7);
                    match (request.action,shelf){
                        (Action::Favorite(item,false),Shelf::Favorites)|(Action::SaveGif(item,false),Shelf::Gifs)=>assert_eq!(item.doc.id(),101),
                        _=>panic!("wrong removal"),
                    }
                }
                assert!(rx.try_recv().is_err());
            }
        }
    }
    #[test]
    fn long_press_moves_between_visible_documents_and_release_sends_nothing(){
        let ctx=egui::Context::default();
        let mut app=sample(&ctx,Shelf::Favorites);
        let mut step=|t,evt|draw(&ctx,&mut app,Tab::Stickers,t,evt);
        step(0.,None);
        step(0.1,None);
        let p=rect(&ctx,Shelf::Favorites,100).center();
        let q=rect(&ctx,Shelf::Favorites,101).center();
        step(0.12,Some((p,Some(true))));
        step(0.66,Some((p,None)));
        step(0.76,Some((q,None)));
        step(0.8,Some((q,Some(false))));
        let lib=&app.emoji_panel.media;
        assert!(lib.picked.is_none() && lib.full.is_none());
        assert_eq!(lib.commands.iter().filter_map(|c|if let Command::AvatarSticker{item,..}=c{Some(item.doc.id())}else{None}).collect::<Vec<_>>(),[100,101]);
    }
    #[test]
    fn matching_uses_secondary_labels_local_priority_and_installed_filter(){
        use crate::telegram::stickers::suggestions::Index;
        let mut library=Library::default();
        let mut index=Index::default();
        index.labels.push(("💙".to_owned(),vec![100]));
        library.page(Shelf::Recent,Ok(Page::Indexed(vec![test_item(100)],index)));
        let mut search=EmojiSearch{stickers:true,search:vec![test_item(100),test_item(104)],..Default::default()};
        search.sticker_keys.push(super::super::super::emoji::find("💙").unwrap().index);
        let ids=|lib:&Library|lib.matching_stickers(&search,(0,0,0,false,false)).items.iter().map(|i|i.doc.id()).collect::<Vec<_>>();
        assert_eq!(ids(&library),[100,100,104]);
        assert_eq!(library.matching_stickers(&search,(0,0,0,false,false)).filtered_count,1);
        library.only_added=true;
        // Neither document belongs to an installed set.
        assert!(ids(&library).is_empty());
    }
}
