//! One scroll surface, as in EmojiListWidget. A footer jump doesn't create
//! a search, so the sections before and after a pack stay reachable.
pub(super) mod reactions;
use super::*;
use crate::telegram::settings_security::labels::tr;
use egui::Ui;
use std::ops::Range;

const STATIC:usize=8;
pub(super) const SEARCH_H:f32=47.;

#[derive(Clone, Copy)]
struct Cells { count:usize, size:Vec2, left:f32 }
impl Cells{
    fn new(width:f32,reactions:bool)->Self{
        let (padding,step)=if reactions{(14.,REACTION_CELL)}else{(PADDING_LEFT+PADDING_RIGHT,GRID_CELL)};
        let inner=(width-padding).max(1.);
        let count=(inner/step).floor().max(1.) as usize;
        let w=(inner/count as f32).floor().max(3.);
        let left=PADDING_LEFT+((inner-w*count as f32)*0.5).floor();
        let h=if reactions{step}else{w-2.*VERTICAL_SIZE_SUB};
        Self{count,left,size:egui::vec2(w,h)}
    }
    fn height(&self,n:usize)->f32{n.div_ceil(self.count) as f32 * self.size.y}
    fn rect(&self,origin:Pos2,i:usize)->Rect{
        Rect::from_min_size(origin+egui::vec2(self.left+self.size.x*(i%self.count) as f32,self.size.y*(i/self.count) as f32),self.size)
    }
    fn visible(&self,clip:Rect,origin:Pos2,n:usize)->Range<usize>{
        let a=((clip.top()-origin.y)/self.size.y).floor().max(0.) as usize*self.count;
        let b=((clip.bottom()-origin.y)/self.size.y).ceil().max(0.) as usize*self.count;
        a.min(n)..b.min(n)
    }
}

fn title(section:usize)->&'static str{
    match section{
        1=>tr("lng_emoji_category1","Смайлы и люди"),
        2=>tr("lng_emoji_category2","Животные и природа"),
        3=>tr("lng_emoji_category3","Еда и напитки"),
        4=>tr("lng_emoji_category4","Спорт и занятия"),
        5=>tr("lng_emoji_category5","Путешествия и места"),
        6=>tr("lng_emoji_category6","Предметы"),
        _=>tr("lng_emoji_category7","Символы и флаги"),
    }
}
fn shelf(pack:&IconPack)->Shelf{Shelf::Set(pack.set.id,pack.set.access_hash)}

pub(super) fn header(ui:&Ui,r:Rect,value:&str){
    let font=crate::ui::theme::semibold(13.);
    let label=crate::ui::chats::ellipsize(ui,value,font.clone(),(r.width()-52.).max(8.));
    ui.painter().text(r.min+egui::vec2(14.,10.),egui::Align2::LEFT_TOP,label,font,palette_color("emojiPanHeaderFg"));
}
pub(super) fn section_header(ui:&mut Ui,width:f32,value:&str){
    let (r,_)=ui.allocate_exact_size(egui::vec2(width,HEADER_HEIGHT),Sense::hover());
    if ui.is_rect_visible(r){header(ui,r,value);}
}

fn plain_cell(ui:&mut Ui,slot:Rect,id:egui::Id,index:u32)->egui::Response{
    let response=ui.interact(slot,id,Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered(){
        ui.painter().rect_filled(Rect::from_center_size(slot.center(),AREA),8.,palette_color("windowBgOver"));
        if super::input::enabled(ui.ctx()) && let Some(alias)=emoji::keywords::tooltip(index){
            response.clone().on_hover_text(alias);
        }
    }
    emoji::paint_emoji(ui.painter(),index,Rect::from_center_size(slot.center(),Vec2::splat(EMOJI_SIZE_LARGE)),Color32::WHITE);
    response
}

// A pack may contain hundreds of documents. Only copy items that will actually
// be painted. The preview cache is mutable and independent of the TL document.
fn item_at(media:&Library,key:Shelf,index:usize)->Option<Item>{
    media.items(key)?.get(index).cloned()
}

pub(super) fn results(ui:&mut Ui,width:f32,reactions:Option<reactions::Panel<'_>>,plain:&[u32],items:&[Item],media:&mut Library,selected:Option<Shelf>,picked:&mut Option<EmojiChoice>,chat:Option<i64>)->bool{
    let cells=Cells::new(width,reactions.is_some_and(|p|!p.settings));
    let total=selected.map_or(plain.len()+items.len(),|s|media.items(s).map_or(0,<[Item]>::len));
    let (r,_)=ui.allocate_exact_size(egui::vec2(width,cells.height(total)),Sense::hover());
    let range=cells.visible(ui.clip_rect(),r.min,total);
    let near=range.end+2*cells.count>=total;
    for i in range{
        let slot=cells.rect(r.min,i);
        let id=ui.scope_id().with(("emoji-search-result",i));
        if let Some(&value)=plain.get(i) {
            let hit=if let Some(panel)=reactions {
                panel.reaction(value).is_some_and(|rid|panel.cell(ui,slot,media,rid))
            }else{plain_cell(ui,slot,id,value).clicked()};
            if hit {*picked=Some(EmojiChoice::Plain(value));}
            continue;
        }
        let from_pack=selected.and_then(|key|item_at(media,key,i));
        if let Some(item)=from_pack.as_ref().or_else(||items.get(i-plain.len())) {
            let hit=if let Some(panel)=reactions {
                panel.custom(ui,slot,id,media,item)
            }else{custom_cell(ui,media,slot,id,item,chat.map(|chat|(chat,false)),false)};
            if hit { *picked=Some(EmojiChoice::Custom(item.clone())); }
        }
    }
    near
}

pub(super) fn catalog(ui:&mut Ui,state:&mut EmojiPanelState,chat:i64,rect:Rect,online:bool){
    match catalog_view(ui, state, chat, rect, online, Layout::Composer) {
        Some(EmojiChoice::Plain(index)) => insert(ui, chat, index),
        Some(EmojiChoice::Custom(item)) => state.custom_choice = Some(item),
        None => {}
    }
}

// The pack strip is next to the toggle, above a drop-down grid or
// below an upward-opening one. The article column
// keeps the strip below the grid and reserves space for a close button
// on the search row only (WindowHost::setupEmojiColumn).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Layout { Composer, Field, FieldAbove, Article, Plain }
impl Layout {
    fn search_width(self, width:f32)->f32 {
        if self == Self::Article { (width - 47.).max(0.) } else { width }
    }
}

// Return the selection to its owner. It must never become a chat action.
pub(super) fn catalog_view(ui: &mut Ui, state: &mut EmojiPanelState, chat: i64, rect: Rect,
                           online: bool, layout: Layout) -> Option<EmojiChoice> {
    let field = layout != Layout::Composer;
    let top = layout == Layout::Field;
    let bar = if top { rect.min } else { rect.left_bottom() - egui::vec2(0., FOOTER_HEIGHT) };
    let footer = Rect::from_min_size(bar, egui::vec2(rect.width(), FOOTER_HEIGHT));
    let body = if top { Rect::from_min_max(footer.left_bottom(), rect.max) }
        else { Rect::from_min_max(rect.min,footer.right_top()) };
    let jump = state.jump_to.take();
    let mut picked = None;
    if state.search.active() {
        let mut remaining = body;
        remaining.set_width(layout.search_width(body.width()));
        emoji_search(ui,&mut state.search,&state.words,&state.groups,&mut state.media,&mut remaining,online,false);
        if state.search.active() {
            remaining.set_right(body.right());
            picked = emoji_results(ui,&mut state.search,&state.packs,&mut state.media,remaining,None,
                field || state.premium,&state.custom_recents,(!field).then_some(chat));
        } else {
            state.jump_to = Some(0);
            ui.ctx().request_repaint();
        }
    } else {
        picked = sections(ui,state,chat,body,jump,Some(online),layout);
    }
    let chosen=if state.packs.is_empty(){
        paint_footer(ui,state,chat,footer)
    }else{
        footer_with_packs(ui,state,chat,footer)
    };
    if let Some(section)=chosen{
        state.search=EmojiSearch::default();
        state.tones.close();
        state.jump_to=Some(section);
        ui.ctx().request_repaint();
    }
    picked
}

pub(super) fn plain(ui:&mut Ui,state:&mut EmojiPanelState,chat:i64,body:Rect,jump:Option<usize>)->Option<u32>{
    match sections(ui,state,chat,body,jump,None,Layout::Plain)? {
        EmojiChoice::Plain(index) => Some(index),
        EmojiChoice::Custom(_) => None,
    }
}

fn sections(ui:&mut Ui,state:&mut EmojiPanelState,chat:i64,body:Rect,jump:Option<usize>,composer:Option<bool>,layout:Layout)->Option<EmojiChoice>{
    let menus=layout==Layout::Composer;
    if body.width()<=0.||body.height()<=0.{return None;}
    let cells=Cells::new(body.width(),false);
    let mut recent=recent::all(ui.ctx());
    recent.retain(|key|match key{
        recent::Key::Plain(_)=>true,
        recent::Key::Custom(id)=>composer.is_some()&&state.custom_recents.iter().any(|item|item.doc.id()==*id),
    });
    let total=STATIC+if composer.is_some(){state.packs.len()}else{0};
    let mut counts=Vec::with_capacity(total);
    let mut starts=Vec::with_capacity(total);
    let field=if composer.is_some(){SEARCH_H}else{0.};
    let mut height=field;
    for section in 0..total{
        let len=if section==0{recent.len()}else if section<STATIC{emoji::section_indices(section-1).len()}else{
            let p=&state.packs[section-STATIC];
            state.media.items(shelf(p)).map_or_else(||p.set.count.max(0) as usize,<[Item]>::len)
        };
        starts.push(if section==0{0.}else{height});
        counts.push(len);
        if section>0{height+=HEADER_HEIGHT;}
        height+=cells.height(len);
    }
    height=(height+PADDING_BOTTOM).max(starts[total-1]+body.height());
    let mut child=ui.new_child(egui::UiBuilder::new().max_rect(body));
    child.shrink_clip_rect(body);
    child.spacing_mut().item_spacing=Vec2::ZERO;
    let mut scroll=egui::ScrollArea::vertical().id_salt(("emoji-sections",chat,composer.is_some()))
        .auto_shrink([false,false]).max_height(body.height());
    if let Some(&target)=jump.and_then(|i|starts.get(i)){
        scroll=scroll.vertical_scroll_offset(target);
    }
    if state.tones.shown(){ scroll=scroll.scroll_source(egui::scroll_area::ScrollSource::NONE); }
    let mut picked=None;
    scroll.show_viewport(&mut child,|ui,viewport|{
        let (r,_)=ui.allocate_exact_size(egui::vec2(body.width(),height),Sense::hover());
        let clip=ui.clip_rect().intersect(body);
        ui.shrink_clip_rect(clip);
        let top=viewport.top().max(0.);
        let active=starts.partition_point(|&at|at<=top+0.5).saturating_sub(1);
        if state.section!=active{state.section=active;ui.ctx().request_repaint();}
        if let Some(online)=composer{
            let mut search=Rect::from_min_size(r.min,egui::vec2(layout.search_width(body.width()),field));
            emoji_search(ui,&mut state.search,&state.words,&state.groups,&mut state.media,&mut search,online,false);
            if state.search.active(){
                state.tones.close();
                ui.ctx().request_repaint();
                return;
            }
        }
        for section in active..total{
            let start=r.min+egui::vec2(0.,starts[section]);
            if start.y>=clip.bottom(){break;}
            let pack=section.checked_sub(STATIC).and_then(|i|state.packs.get(i));
            let origin=start+egui::vec2(0.,if section>0{HEADER_HEIGHT}else{field});
            if section>0 && origin.y>clip.top(){
                let row=Rect::from_min_size(start,egui::vec2(body.width(),HEADER_HEIGHT));
                header(ui,row,pack.map_or_else(||title(section),|p|p.set.title.as_str()));
                if menus && let Some(pack)=pack{packs::heading(ui,row,pack,chat);}
                if section==1{
                    let button=Rect::from_center_size(row.right_center()+egui::vec2(-25.,2.),Vec2::splat(24.));
                    state.tones.header(ui,button,cells.size);
                }
            }
            if let Some(pack)=pack{state.media.request(shelf(pack));}
            for i in cells.visible(clip,origin,counts[section]){
                let slot=cells.rect(origin,i);
                let id=egui::Id::unique(("emoji-cell",chat,section,i));
                let entry=if section==0{
                    match recent[i]{
                        recent::Key::Plain(index)=>Some(index),
                        recent::Key::Custom(doc)=>{
                            if let Some(item)=state.custom_recents.iter().find(|item|item.doc.id()==doc)
                                && custom_cell(ui,&mut state.media,slot,id,item,menus.then_some((chat,true)),false) && !state.tones.shown(){
                                picked=Some(EmojiChoice::Custom(item.clone()));
                            }
                            None
                        }
                    }
                }else if let Some(pack)=pack{
                    if let Some(item)=item_at(&state.media,shelf(pack),i)
                        && custom_cell(ui,&mut state.media,slot,id,&item,menus.then_some((chat,false)),false) && !state.tones.shown(){
                        picked=Some(EmojiChoice::Custom(item));
                    }
                    None
                }else{
                    Some(state.tones.display(emoji::section_indices(section-1)[i]))
                };
                if let Some(index)=entry{
                    let response=plain_cell(ui,slot,id,index);
                    if section==0&&menus{packs::selector(ui,&response,Some(recent::Key::Plain(index)),None,chat);}
                    if state.tones.press(ui,&response,index,i%cells.count,cells.count){picked=Some(EmojiChoice::Plain(index));}
                }
            }
        }
    });
    state.tones.paint(ui,body).map(EmojiChoice::Plain).or(picked)
}

pub(super) fn category_icon(ui:&mut Ui,r:Rect,id:egui::Id,index:usize,active:bool)->bool{
    let response=ui.interact(r,id,Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered()||active{
        ui.painter().rect_filled(Rect::from_center_size(r.center(),Vec2::splat(ICON_AREA)),panel_radius(),palette_color("windowBgRipple"));
    }
    if let Some(texture)=emoji::icons::texture(ui.ctx(),index){
        ui.painter().image(texture.id(),Rect::from_center_size(r.center(),emoji::icons::icon_size(ui.ctx(),index)),
            Rect::from_min_max(Pos2::ZERO,Pos2::new(1.,1.)),palette_color(if active{"emojiSubIconFgActive"}else{"emojiIconFg"}));
    }
    response.clicked()
}

fn footer_with_packs(ui:&mut Ui,state:&mut EmojiPanelState,chat:i64,footer:Rect)->Option<usize>{
    // StickersListFooter::refreshSubiconsGeometry leaves half an icon
    // visible on a clipped category strip.
    let w=30.;
    let active=if state.search.active(){0}else{state.section};
    let id=egui::Id::unique(("emoji-footer",chat));
    let width=(footer.width()+w-(state.packs.len()+2) as f32*w).clamp(5.5*w,7.*w);
    let expanded=if width<7.*w{(width/w-0.5).floor()*w+w*0.5}else{width};
    let open=(1..STATIC).contains(&active);
    let progress=ui.ctx().animate_bool_with_time(id.with("expanded"),open,crate::ui::power::interface_duration(ui.ctx(),0.2));
    let categories=egui::lerp(w..=expanded,progress);
    let changed=ui.ctx().data_mut(|d|{
        let previous=d.get_temp::<usize>(id);
        d.insert_temp(id,active);
        previous!=Some(active)
    });
    let mut jump=None;
    let mut bar=ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(footer));
    bar.shrink_clip_rect(footer);
    bar.spacing_mut().item_spacing=Vec2::ZERO;
    let mut scroll=egui::ScrollArea::horizontal().id_salt("packs")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).auto_shrink([false,true]);
    if changed{
        let center=if active<STATIC{0.}else{ICON_SKIP+w+categories+(active-STATIC) as f32*w+w*0.5};
        scroll=scroll.horizontal_scroll_offset((center-footer.width()*0.5).max(0.));
    }
    scroll.show(&mut bar,|ui|{
        let origin=ui.next_widget_position()+egui::vec2(ICON_SKIP,0.);
        ui.allocate_space(egui::vec2(ICON_SKIP*2.+w+categories+state.packs.len() as f32*w,FOOTER_HEIGHT));
        let size=egui::vec2(w,FOOTER_HEIGHT);
        if category_icon(ui,Rect::from_min_size(origin,size),id.with(0),0,active==0){jump=Some(0);}
        let area=Rect::from_min_size(origin+egui::vec2(w,0.),egui::vec2(categories,FOOTER_HEIGHT));
        let mut sub=ui.new_child(egui::UiBuilder::new().max_rect(area));
        sub.shrink_clip_rect(area);
        let left=((active.saturating_sub(1) as f32+0.5)*w-expanded*0.5).clamp(0.,7.*w-expanded)*progress;
        for i in 1..STATIC{
            let r=Rect::from_min_size(area.min+egui::vec2((i-1) as f32*w-left,0.),size);
            if sub.is_rect_visible(r)&&category_icon(&mut sub,r,id.with(i),i,i==active){jump=Some(i);}
        }
        for (i,pack) in state.packs.iter().enumerate(){
            let r=Rect::from_min_size(area.right_top()+egui::vec2(i as f32*w,0.),size);
            if !ui.is_rect_visible(r){continue;}
            let key=shelf(pack);
            let response=ui.interact(r,id.with(key),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if active==i+STATIC||response.hovered(){
                ui.painter().rect_filled(Rect::from_center_size(r.center(),Vec2::splat(ICON_AREA)),panel_radius(),palette_color("windowBgRipple"));
            }
            if let Some(item)=pack.cover.clone().or_else(||item_at(&state.media,key,0)){
                state.media.paint_preview(ui,&item,Rect::from_center_size(r.center(),Vec2::splat(24.)),crate::ui::power::effective(ui.ctx()).emoji_panel && !state.manager.active(),palette_color("windowFg"));
            }else{state.media.request(key);}
            if response.on_hover_text(&pack.set.title).clicked(){jump=Some(i+STATIC);}
        }
    });
    jump
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn dock_and_floating_panels_use_source_cell_sizes(){
        let dock=Cells::new(292.,false);
        assert_eq!((dock.count,dock.size,dock.left),(7,egui::vec2(40.,38.),7.));
        let floating=Cells::new(345.,false);
        assert_eq!(floating.count,9);
        assert_eq!(floating.size,egui::vec2(37.,35.));
        let clip=Rect::from_min_size(egui::pos2(0.,38.),egui::vec2(292.,38.));
        assert_eq!(dock.visible(clip,Pos2::ZERO,1000),7..14);
        assert_eq!(dock.visible(clip,Pos2::ZERO,8),7..8);
    }
}

#[cfg(test)]
mod interaction_tests {
    use super::*;
    use egui::{Context,Event,PointerButton,Modifiers};
    fn run(ctx:&Context,state:&mut EmojiPanelState,events:Vec<Event>){
        let screen=Rect::from_min_size(Pos2::ZERO,egui::vec2(292.,646.));
        let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,..Default::default()}, |ui|{
            paint_selector(ui,state,42,screen,false);
        });
        out.textures_delta.clear();
    }
    #[test]
    fn search_preserves_focus_through_switch_to_results(){
        let ctx=Context::default();
        crate::ui::theme::install_theme(&ctx);
        let mut state=EmojiPanelState{docked:true,..Default::default()};
        run(&ctx,&mut state,vec![]);
        let pos=egui::pos2(77.,68.);
        for pressed in [true,false]{
            run(&ctx,&mut state,vec![Event::PointerMoved(pos),Event::PointerButton{
                pos,button:PointerButton::Primary,pressed,modifiers:Modifiers::NONE
            }]);
        }
        for s in ["к","о","т"]{
            run(&ctx,&mut state,vec![Event::Text(s.into())]);
        }
        assert_eq!(state.search.query,"кот");
    }
    #[test]
    fn footer_jump_to_installed_section_keeps_previous_sections_scrollable(){
        let ctx=Context::default();
        crate::ui::theme::install_theme(&ctx);
        let mut state=EmojiPanelState{docked:true,..Default::default()};
        let set=crate::telegram::stickers::test_set(3,130,true);
        state.packs.push(IconPack{set,cover:None});
        run(&ctx,&mut state,vec![]);
        state.jump_to=Some(STATIC);
        run(&ctx,&mut state,vec![]);
        run(&ctx,&mut state,vec![]);
        assert_eq!(state.section,STATIC);
        assert!(!state.search.active());
        let pos=egui::pos2(100.,285.);
        run(&ctx,&mut state,vec![Event::PointerMoved(pos),Event::MouseWheel{
            phase:egui::TouchPhase::Move,source:egui::MouseWheelSource::Unknown,
            unit:egui::MouseWheelUnit::Point,delta:egui::vec2(0.,94.),modifiers:Modifiers::NONE
        }]);
        for _ in 0..5{run(&ctx,&mut state,vec![]);}
        assert_eq!(state.section,STATIC-1);
    }
}
