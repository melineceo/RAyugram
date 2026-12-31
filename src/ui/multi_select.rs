//! MultiSelect from ui/widgets/multi_select.cpp and defaultMultiSelect in
//! lib_ui. The same search and keyboard rules apply to calls and exceptions.
use eframe::egui::{self, Align2, FontId, Key, Rect, Sense, Vec2, vec2};
use super::{appearance::{elided_text,source_texture},call_log,paint_icon,scroll,theme::color};
use crate::app::RAyugramApp;

const HEIGHT:f32=32.;
const H_PAD:f32=8.;
const V_PAD:f32=6.;
const GAP:f32=8.;
const ITEM_EXTRA:f32=HEIGHT+6.+12.;
const ITEM_MAX:f32=128.;
const CANCEL:f32=40.;
const FIELD_MIN:f32=42.+CANCEL;

#[derive(Default)]
pub(super) struct Selection{
    active:Option<usize>,
    length:Option<usize>,
    in_call:bool,
    search:Option<egui::Id>,
    list_height:Option<f32>,
}

impl Selection{
    // PeerListBox::prepare measures the unfiltered rows just once. A query
    // or expanded chip field changes the scroll area, not the outer box.
    pub(super) fn list_size(&mut self,root:&egui::Ui,content:impl FnOnce()->f32)->Vec2 {
        let height=self.list_height(content);
        vec2(364.,height).min((super::window::body_rect(root).size()-vec2(20.,22.)).max(Vec2::ZERO))
    }
    pub(super) fn list_height(&mut self,content:impl FnOnce()->f32)->f32 {
        *self.list_height.get_or_insert_with(|| {
            const MAX_LIST:f32=492.;
            48. + content().clamp(MAX_LIST,3.*MAX_LIST) + 54.
        })
    }

    pub(super) fn search_input(&mut self,id:egui::Id){
        self.search=Some(id);
    }
    pub(super) fn for_call()->Self{Self{in_call:true,..Self::default()}}
    fn key(&mut self,k:Key,count:usize)->Option<usize>{
        let Some(i)=self.active.filter(|&i|i<count) else {
            self.active=match k{ Key::ArrowLeft|Key::Backspace=>count.checked_sub(1),_=>None };
            return None;
        };
        match k{
            Key::Delete|Key::Backspace=>{
                self.active=(i+1<count).then_some(i);
                return Some(i);
            }
            Key::ArrowLeft=>self.active=Some(i.saturating_sub(1)),
            Key::ArrowRight=>self.active=(i+1<count).then_some(i+1),
            Key::Escape=>self.active=None,
            _=>{}
        }
        None
    }
}

fn geometry(top:Rect,widths:impl Iterator<Item=f32>,max_width:f32)->(Vec<Rect>,Rect){
    let start=top.min+vec2(H_PAD,V_PAD);
    let mut next=start;
    let edge=top.right()-H_PAD;
    let mut chips=Vec::new();
    for w in widths{
        let w=(w.ceil()+ITEM_EXTRA).min(max_width).min((edge-start.x).max(1.));
        if next.x+w>edge{next.x=start.x;next.y+=HEIGHT+GAP;}
        let r=Rect::from_min_size(next,vec2(w,HEIGHT));
        next.x=r.right()+GAP;
        chips.push(r);
    }
    if chips.is_empty(){next.x+=36.;}
    else if next.x+FIELD_MIN>edge{next.x=start.x;next.y+=HEIGHT+GAP;}
    (chips,Rect::from_min_size(next,vec2((edge-next.x).max(1.),HEIGHT)))
}

pub(super) fn deleted_userpic(ui:&egui::Ui,app:&RAyugramApp,center:egui::Pos2,id:i64,size:f32){
    if app.ayu.streamer_mode{return;}
    let r=Rect::from_center_size(center,Vec2::splat(size));
    if let Some(bg)=crate::ui::cached_fallback_texture(ui.ctx(),id,app.ayu.avatar_corners){
        paint_icon(ui.painter(),&bg,r,egui::Color32::WHITE);
    }else{
        ui.painter().circle_filled(center,size*0.5,super::theme::avatar_gradient(id).0);
    }
    let ghost=source_texture(ui,include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/inaccessible_userpic@2x.png"));
    paint_icon(ui.painter(),&ghost,r,color("historyPeerUserpicFg"));
}

pub(super) fn cross(ui:&egui::Ui,center:egui::Pos2,amount:f32,fg:egui::Color32){
    let scale=(0.3+0.7*amount)*5.5;
    for offset in [vec2(scale,scale),vec2(-scale,scale)]{
        ui.painter().line_segment([center-offset,center+offset],(1.5,fg.gamma_multiply(amount)));
    }
}

impl Selection{
    pub(super) fn show(&mut self,ui:&mut egui::Ui,app:&RAyugramApp,top:Rect,selected:&[(i64,&str,bool)],query:&mut String,focus:&mut bool)->(f32,Option<usize>,bool){
        self.render(ui,app,top,selected,query,focus,None)
    }
    pub(super) fn countries(&mut self,ui:&mut egui::Ui,app:&RAyugramApp,top:Rect,selected:&[(i64,&str,bool)],query:&mut String,focus:&mut bool,flags:&[u32])->(f32,Option<usize>,bool){
        self.render(ui,app,top,selected,query,focus,Some(flags))
    }
    fn render(&mut self,ui:&mut egui::Ui,app:&RAyugramApp,top:Rect,selected:&[(i64,&str,bool)],query:&mut String,focus:&mut bool,flags:Option<&[u32]>)->(f32,Option<usize>,bool){
        let input_id=self.search.unwrap_or_else(||ui.scope_id().with("multiselect-input"));
        let max_width=if self.search.is_some(){200.}else{ITEM_MAX};
        let in_call=self.in_call;
        let list=self.list_height.is_some()||flags.is_some();
        let fg=color(if in_call{"groupCallMembersFg"}else{"windowFg"});
        let icon=color(if in_call{"groupCallMemberNotJoinedStatus"}else{"menuIconFg"});
        let active_bg=color(if in_call{"groupCallActiveFg"}else{"activeButtonBg"});
        let active_fg=color(if in_call{"groupCallMembersFg"}else{"activeButtonFg"});
        let count=selected.len();
        let added=self.length.is_some_and(|n|n<count);
        self.length=Some(count);
        if added||self.active.is_some_and(|i|i>=count){self.active=None;}
        let mut remove=None;
        let mut reveal=added;
        if (!list || !egui::Popup::is_any_open(ui.ctx())) && (self.active.is_some()||query.is_empty()&&ui.memory(|m|m.has_focus(input_id))){
            for k in [Key::ArrowLeft,Key::ArrowRight,Key::Backspace,Key::Delete,Key::Escape]{
                if self.active.is_none()&&(!matches!(k,Key::ArrowLeft|Key::Backspace)||count==0){continue;}
                if ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,k)){
                    remove=self.key(k,count);
                    *focus=self.active.is_none();
                    reveal=true;
                    break;
                }
            }
        }
        let font=FontId::proportional(13.);
        let labels:Vec<_>=selected.iter().map(|(_,label,_)|{
            let raw=app.display_text(label);
            let full=ui.painter().layout_no_wrap(raw.to_string(),font.clone(),color("windowFg")).size().x;
            let text=elided_text(ui,raw,font.clone(),color("windowFg"),max_width-ITEM_EXTRA).0;
            (text,full)
        }).collect();
        let (chips,field)=geometry(top,labels.iter().map(|c|c.1),max_width);
        let height=field.bottom()+V_PAD-top.top();
        let animate=super::power::effective(ui.ctx()).interface;
        let shown=ui.ctx().animate_value_with_time(input_id.with("height"),height.min(104.),if animate{0.15}else{0.});
        let clip=Rect::from_min_size(top.min,vec2(top.width(),shown));
        let mut panel=ui.new_child(egui::UiBuilder::new().max_rect(clip));
        panel.set_clip_rect(clip.intersect(ui.clip_rect()));
        let edit=scroll::vertical(&panel,"multi-select",true).auto_shrink([false,false]).show(&mut panel,|ui|{
            let (inner,_)=ui.allocate_exact_size(vec2(top.width(),height),Sense::hover());
            let offset=inner.min-top.min;
            if selected.is_empty(){
                let search=source_texture(ui,include_bytes!("../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_search@2x.png"));
                paint_icon(ui.painter(),&search,Rect::from_min_size(inner.min+vec2(18.,15.),Vec2::splat(16.)),icon);
            }
            for (i,((id,label,deleted),r)) in selected.iter().zip(chips).enumerate(){
                let r=r.translate(offset);
                if reveal&&self.active==Some(i){ui.scroll_to_rect(r.expand(V_PAD),None);}
                if !ui.is_rect_visible(r){continue;}
                let hit=ui.interact(r,ui.scope_id().with(("choice",id)),Sense::click());
                let pos=r.left_center()+vec2(16.,0.);
                let on_avatar=hit.hovered()&&ui.input(|s|s.pointer.hover_pos().is_some_and(|p|p.x<r.left()+HEIGHT));
                if on_avatar{ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);}
                if hit.clicked()||hit.secondary_clicked(){
                    if on_avatar{remove=Some(i);self.active=None;*focus=true;}
                    else{self.active=Some(i);}
                }
                let active=self.active==Some(i);
                ui.painter().rect_filled(r,16.,if active{active_bg}else{color(if in_call{"groupCallMembersBgRipple"}else{"contactsBgOver"})});
                if let Some(flag)=flags.and_then(|f|f.get(i)){
                    super::emoji_panel::emoji::paint_emoji(ui.painter(),*flag,Rect::from_center_size(pos,Vec2::splat(16.)),egui::Color32::WHITE);
                }
                else if *id==0{super::settings_privacy::category_icon(ui,app,pos,32.,label,true);}
                else if *deleted{deleted_userpic(ui,app,pos,*id,32.);}
                else if *id==app.account.id && *label=="Избранное"{
                    paint_icon(ui.painter(),&app.assets.saved,Rect::from_center_size(pos,Vec2::splat(32.)),egui::Color32::WHITE);
                }
                else{call_log::avatar(ui,app,pos,*id,label,32.);}
                let over=ui.ctx().animate_bool_with_time(hit.id.with("delete"),hit.hovered(),if animate{0.15}else{0.});
                if over>0. {
                    ui.painter().circle_filled(pos,16.,active_bg.gamma_multiply(over));
                    cross(ui,pos,over,active_fg);
                }
                ui.painter().text(r.left_center()+vec2(38.,0.),Align2::LEFT_CENTER,&labels[i].0,font.clone(),if active{active_fg}else{fg});
            }
            let mut edit=field.translate(offset);
            if reveal&&self.active.is_none(){ui.scroll_to_rect(edit.expand(V_PAD),None);}
            let mut cleared=false;
            if !query.is_empty(){
                let clear=Rect::from_center_size(inner.right_top()+vec2(-22.,edit.center().y-inner.top()),Vec2::splat(44.));
                let hit=ui.interact(clear,input_id.with("clear"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                cross(ui,clear.center(),1.,if in_call{if hit.hovered(){fg}else{icon}}else{color(if hit.hovered(){"boxTitleCloseFgOver"}else{"boxTitleCloseFg"})});
                if hit.clicked(){query.clear();cleared=true;*focus=true;self.active=None;}
                edit.max.x-=CANCEL;
            }
            if self.search.is_some()||list{edit=edit.translate(vec2(if selected.is_empty(){2.}else{0.},-3.));}
            let resp=ui.put(edit,egui::TextEdit::singleline(query).id(input_id).margin(egui::Margin::symmetric(2,0))
                .font(font).text_color(fg).frame(egui::Frame::NONE)
                .hint_text({
                    let hint=egui::RichText::new(if selected.is_empty(){"Поиск"}else{""});
                    if in_call{hint.color(icon)}else if list{hint.color(color("placeholderFg"))}else{hint}
                }).align(Align2::LEFT_CENTER));
            let edited=list&&super::appearance::input_menu::show(&resp,query,usize::MAX);
            if resp.clicked()||resp.changed()||edited{self.active=None;}
            if self.active.is_some(){resp.surrender_focus();}
            else if *focus&&ui.memory(|m|m.allows_interaction(ui.layer_id())){resp.request_focus();*focus=false;}
            if resp.changed(){resp.scroll_to_me(None);}
            resp.changed()||cleared||edited
        });
        scroll::overlay(&panel,&edit,scroll::Kind::Dialogs);
        if self.search.is_none(){ui.painter().hline(clip.x_range(),clip.bottom(),(1.,color("shadowFg")));}
        (shown,remove,edit.inner)
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn peer_list_keeps_unfiltered_height_while_searching_and_reclamps_on_resize(){
        let ctx=egui::Context::default();
        let mut picker=Selection::default();
        for (height,expected) in [(1024.,1002.),(630.,608.),(1800.,1578.)]{
            let mut frame=ctx.run_ui(egui::RawInput{
                screen_rect:Some(Rect::from_min_size(egui::pos2(0.,24.),vec2(960.,height))),
                ..Default::default()
            },|ui|{
                assert_eq!(picker.list_size(ui,||20.+56.*53.),vec2(364.,expected));
                assert_eq!(picker.list_size(ui,||panic!("filtered rows must not resize the dialog")),vec2(364.,expected));
                assert_eq!(Selection::default().list_size(ui,||20.),vec2(364.,594.));
                assert_eq!(Selection::default().list_size(ui,||20.+56.*13.),vec2(364.,850_f32.min(height-22.)));
            });
            frame.textures_delta.clear();
        }
    }
    #[test]
    fn wraps_chips_and_reserves_cancel_and_search_space(){
        let r=Rect::from_min_size(egui::Pos2::ZERO,vec2(364.,44.));
        let (chips,edit)=geometry(r,[51.,180.,28.,23.,30.].into_iter(),ITEM_MAX);
        assert_eq!(chips[1].width(),128.);
        assert_eq!(chips.iter().map(|r|r.left_top()).collect::<Vec<_>>(),
            [(8.,6.),(117.,6.),(253.,6.),(8.,46.),(89.,46.)].map(|(x,y)|egui::pos2(x,y)));
        assert_eq!(edit.min,egui::pos2(177.,46.));
        let (_,edit)=geometry(r,[78.,78.].into_iter(),ITEM_MAX);
        assert_eq!(edit.min,egui::pos2(8.,46.));
    }
    #[test]
    fn first_backspace_selects_and_escape_restores_input(){
        let mut field=Selection::default();
        assert_eq!(field.key(Key::Backspace,0),None);
        assert_eq!(field.key(Key::Backspace,5),None);
        assert_eq!(field.active,Some(4));
        assert_eq!(field.key(Key::ArrowLeft,5),None);
        assert_eq!(field.key(Key::Delete,5),Some(3));
        assert_eq!(field.active,Some(3));
        assert_eq!(field.key(Key::Escape,4),None);
        assert_eq!(field.active,None);
        field.key(Key::ArrowLeft,4);
        assert_eq!(field.key(Key::Backspace,4),Some(3));
        assert_eq!(field.active,None);
    }
}
