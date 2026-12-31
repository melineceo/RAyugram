use super::*;
use crate::ui::{appearance,history_menu,power,theme::color};
use egui::{Color32,Pos2,Vec2,vec2,Sense,Id};
use std::time::Duration;

const SIZE:f32=64.;
const PAD:f32=11.;
const MAX:f32=4.5*40.;
const HOLD:f64=0.5;

fn layout(field:Rect,clip:Rect,count:usize)->(usize,f32,Rect){
    let columns=(((field.width()-PAD*2.)/SIZE) as usize).max(1);
    let total=PAD+SIZE*count.div_ceil(columns) as f32;
    let height=total.min(MAX).min((field.top()-clip.top()).max(0.));
    let bounds=Rect::from_min_size(field.left_top()-vec2(0.,height),vec2(field.width(),height));
    (columns,total,bounds)
}

fn step(selected:Option<usize>,key:Key,cols:usize,count:usize)->Option<usize>{
    if count==0{return None;}
    let distance=match key{
        Key::ArrowUp|Key::ArrowDown=>cols.max(1),
        _=>1,
    };
    let backward=matches!(key,Key::ArrowLeft|Key::ArrowUp);
    match selected{
        Some(i) if backward=>i.checked_sub(distance),
        Some(i)=>(i+distance<count).then_some(i+distance),
        None if backward=>Some((count-1)/distance*distance),
        None=>Some(0),
    }
}

#[derive(Default)]
pub(super) struct Grid{
    cols:usize,
    selection:Option<usize>,
    mouse:bool,
    reveal:bool,
    scroll_y:f32,
    commit:Option<i64>,
    down:Option<(i64,f64)>,
    pub(super) preview:Option<i64>,
}
impl Grid{
    pub fn busy(&self,ctx:&egui::Context)->bool{
        self.down.is_some() || self.commit.is_some() || egui::Popup::is_any_open(ctx)
    }
    pub fn clear_press(&mut self){
        self.down=None;
        self.preview=None;
        self.commit=None;
    }
    pub fn reconcile(&mut self,old:&[Item],next:&[Item]){
        self.selection=self.selection.and_then(|i|old.get(i))
            .and_then(|old|next.iter().position(|item|item.doc.id()==old.doc.id()));
    }
    pub fn keys(&mut self,root:&Ui,items:&[Item])->bool{
        let mut close=false;
        root.input_mut(|i|{
            i.events.retain(|e|{
                let egui::Event::Key{key,modifiers,pressed:true,..}=e else{return true;};
                if close||!modifiers.is_none(){return true;}
                match *key{
                    Key::Escape=>{self.clear_press();close=true;}
                    Key::ArrowUp|Key::ArrowDown|Key::ArrowLeft|Key::ArrowRight if self.down.is_none()=>{
                        self.selection=step(self.selection,*key,self.cols,items.len());
                        self.mouse=false;
                        self.reveal=true;
                    }
                    Key::Enter|Key::Tab if self.down.is_none() && (*key==Key::Tab||!self.mouse)=>{
                        let Some(selected)=self.selection.and_then(|i|items.get(i))else{return true;};
                        self.commit=Some(selected.doc.id());
                    }
                    _=>return true,
                }
                false
            });
        });
        close
    }
    pub fn show(&mut self,root:&Ui,app:&mut App,query:&Query,items:&[Item],field:Rect)
        ->Option<(i64,schedule::Entry)>{
        let (cols,total,bounds)=layout(field,root.ctx().content_rect(),items.len());
        self.cols=cols;
        if !bounds.is_positive(){return None;}
        app.emoji_panel.media.mark_inline_grid_visible();
        let (now,moved,pressed,down,up)=root.input(|i|(i.time,
            i.pointer.delta()!=Vec2::ZERO||i.smooth_scroll_delta!=Vec2::ZERO,
            i.pointer.primary_pressed(),i.pointer.primary_down(),i.pointer.primary_released()));
        let mut result=self.commit.take().map(|id|(id,schedule::Entry::Send(Options::default())));
        let mut hovered=None;
        let id=Id::unique(("stickers-by-emoji",query.target,query.emoji));
        let animate=power::effective(root.ctx()).panel_stickers;
        egui::Area::new(id).fixed_pos(bounds.min).order(egui::Order::Foreground)
            .movable(false).constrain(false).sense(Sense::click()).show(root.ctx(),|ui|{
            ui.set_min_size(bounds.size());
            ui.set_max_size(bounds.size());
            ui.painter().rect_filled(bounds,0.,color("windowBg"));
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            let mut scroll=egui::ScrollArea::vertical().id_salt("grid").max_height(bounds.height())
                .auto_shrink([false,false]);
            if self.reveal && let Some(i)=self.selection{
                let row=i/cols;
                let y=if row==0{0.}else{PAD+row as f32*SIZE};
                self.scroll_y=self.scroll_y.max(PAD+(row+1)as f32*SIZE-bounds.height()).min(y);
                scroll=scroll.vertical_scroll_offset(self.scroll_y);
            }
            self.reveal=false;
            scroll.show_viewport(ui,|ui,range|{
                self.scroll_y=range.top();
                let (body,_)=ui.allocate_exact_size(vec2(bounds.width(),total),Sense::hover());
                let start=(((range.top()-PAD)/SIZE)as usize)*cols;
                let end=((((range.bottom()-PAD)/SIZE).ceil()as usize)*cols).min(items.len());
                for (i,item) in items.iter().enumerate().take(end).skip(start){
                    let pos=body.min+vec2(PAD+SIZE*(i%cols)as f32,PAD+SIZE*(i/cols)as f32);
                    let cell=Rect::from_min_size(pos,Vec2::splat(SIZE));
                    let doc=item.doc.id();
                    let hit=ui.interact(cell,id.with(doc),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    let over=hit.contains_pointer();
                    if over{
                        hovered=Some(i);
                        if pressed{self.down=Some((doc,now));}
                        if self.preview.is_some(){self.preview=Some(doc);}
                    }
                    if (over && (moved||pressed||self.mouse))||(!self.mouse&&!moved&&self.selection==Some(i))||hit.context_menu_opened(){
                        ui.painter().rect_filled(cell,3.,color("windowBgOver"));
                    }
                    app.emoji_panel.media.paint_grid_preview(ui,item,cell.shrink(3.),animate&&self.preview.is_none(),Color32::WHITE,0);
                    if item.premium_sticker(){mark(ui,cell,app.account.premium);}
                    if hit.clicked() && self.preview.is_none() && self.down.is_none_or(|p|p.0==doc&&now-p.1<HOLD){
                        result=Some((doc,schedule::Entry::Send(Options::default())));
                    }
                    if self.down.is_none() && (hit.secondary_clicked()||hit.context_menu_opened()){
                        if hit.context_menu_opened() && ui.input(|i|i.key_pressed(Key::Escape)) {
                            ui.memory_mut(|m|m.request_focus(crate::ui::chats::compose_field_id(query.target.chat)));
                        }
                        let peers=[query.target.chat];
                        let width=schedule::standalone_width(ui,app,&peers);
                        egui::Popup::context_menu(&hit).width(width).frame(history_menu::history_popup_frame())
                            .style(history_menu::menu_style).show(|ui|{
                                ui.set_width(width);
                                ui.spacing_mut().item_spacing=Vec2::ZERO;
                                let entry=schedule::actions(ui,app,&peers);
                                if !matches!(entry,schedule::Entry::None){result=Some((doc,entry));}
                            });
                    }
                }
            });
        });
        if moved||pressed{
            self.mouse=true;
            self.selection=hovered;
        }
        if up||!down{
            self.clear_press();
        }else if let Some((doc,at))=self.down{
            if now-at>=HOLD{
                self.preview.get_or_insert(doc);
            }else{root.ctx().request_repaint_after(Duration::from_secs_f64(HOLD-(now-at)));}
        }
        if let Some(preview)=self.preview.and_then(|id|items.iter().find(|i|i.doc.id()==id)){
            app.emoji_panel.media.enlarge(root,preview);
        }
        result
    }
}

pub(in crate::ui::emoji_panel) fn mark(ui:&Ui,cell:Rect,premium:bool){
    let lock=appearance::source_texture(ui,include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),
        "/.upstream/AyuGramDesktop/Telegram/Resources/icons/emoji/premium_lock.png")));
    let size=lock.size_vec2();
    let rect=Rect::from_min_size(cell.max-size-Vec2::splat(3.),size);
    ui.painter().circle_filled(rect.center(),size.x/2.,color("windowSubTextFg"));
    if premium{
        crate::ui::settings_store::premium_star(ui,rect.shrink(size.x/5.),true);
    }else{
        ui.painter().image(lock.id(),rect,Rect::from_min_max(Pos2::ZERO,egui::pos2(1.,1.)),color("premiumButtonFg"));
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn geometry_and_keyboard_edges_follow_field_autocomplete(){
        let screen=Rect::from_min_size(Pos2::ZERO,vec2(802.,656.));
        let field=Rect::from_min_size(egui::pos2(333.,610.),vec2(469.,46.));
        assert_eq!(layout(field,screen,6).2.height(),75.);
        assert_eq!(layout(field,screen,7).2.height(),139.);
        let (cols,total,area)=layout(field,screen,14);
        assert_eq!((cols,total,area.height(),area.bottom()),(6,203.,180.,610.));
        assert_eq!(step(None,Key::ArrowUp,cols,14),Some(12));
        assert_eq!(step(Some(12),Key::ArrowDown,cols,14),None);
        assert_eq!(step(None,Key::ArrowLeft,cols,14),Some(13));
        assert_eq!(step(None,Key::ArrowRight,cols,14),Some(0));
        assert_eq!(step(Some(0),Key::ArrowUp,cols,14),None);
        assert_eq!(step(None,Key::ArrowDown,cols,14),Some(0));
    }
}
