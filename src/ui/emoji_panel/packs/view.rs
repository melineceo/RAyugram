use super::*;
pub(super) struct View{
    pub(super) pack:Option<Pack>,
    pub(super) editing:bool,
    chat:Option<i64>,
    drag:Option<(usize,usize)>,
    held:Option<(i64,Instant)>,
    preview:Option<usize>,
}
impl View{
    pub(super) fn new(chat:Option<i64>)->Self{
        Self{pack:None,editing:false,chat,drag:None,held:None,preview:None}
    }
}
#[derive(Debug,PartialEq,Eq,Copy,Clone)]
enum Footer{Install,Unlock,Edit,Remove,Done}
impl Footer{
    fn for_pack(pack:&Pack,editing:bool,premium:bool)->Self{
        if editing{Self::Done}
        else if !pack.installed(){
            if !premium && pack.set.emojis && pack.items.first().is_some_and(|s|!s.free_custom_emoji()){Self::Unlock}
            else{Self::Install}
        }else if pack.set.creator{Self::Edit}
        else if pack.set.short_name.is_empty(){Self::Done}
        else{Self::Remove}
    }
    fn text(self,emoji:bool,masks:bool)->&'static str{
        match self{
            Self::Install if emoji=>tr("lng_stickers_add_emoji","Добавить эмодзи"),
            Self::Install if masks=>tr("lng_stickers_add_masks","Добавить маски"),
            Self::Install=>tr("lng_stickers_add_pack","Добавить стикеры"),
            Self::Unlock=>tr("lng_premium_unlock_emoji","Разблокировать эмодзи"),
            Self::Edit if emoji=>tr("lng_custom_emoji_edit_pack_button","Изменить эмодзи"),
            Self::Edit if masks=>tr("lng_masks_edit_pack_button","Изменить маски"),
            Self::Edit=>tr("lng_stickers_edit_pack_button","Изменить стикеры"),
            Self::Remove if emoji=>tr("lng_custom_emoji_remove_pack_button","Удалить эмодзи"),
            Self::Remove if masks=>tr("lng_masks_remove_pack_button","Удалить маски"),
            Self::Remove=>tr("lng_stickers_remove_pack_button","Удалить стикеры"),
            Self::Done=>tr("lng_box_done","Готово"),
        }
    }
}
fn footer(ui:&mut Ui,pack:&Pack,action:Footer,enabled:bool)->bool{
    let r=row(ui,66.).shrink2(vec2(16.,12.));
    let hit=button(ui,r,ui.scope_id().with("pack-action"));
    let remove=action==Footer::Remove;
    let bg=if remove{if hit.hovered(){"windowBgOver"}else{"windowBg"}}else if hit.hovered(){"activeButtonBgOver"}else{"activeButtonBg"};
    let fg=color(if remove{"attentionButtonFg"}else{"activeButtonFg"});
    let label=action.text(pack.set.emojis,pack.set.masks);
    let count=pack.items.len().to_string();
    let badge=if matches!(action,Footer::Install|Footer::Remove){(count.len() as f32*7.+9.).max(18.)}else{0.};
    ui.painter().rect_filled(r,21.,color(bg));
    let w=ui.painter().layout_no_wrap(label.into(),semibold(13.),fg).size().x;
    let left=r.center().x-(w+badge+if badge>0.{6.}else{0.})/2.;
    paint_left_elided(ui,r,label,semibold(13.),fg,left.max(r.left()),r.right()-badge);
    if badge>0.{
        let tag=Rect::from_center_size(pos2(left+w+6.+badge/2.,r.center().y),vec2(badge,18.));
        ui.painter().rect_filled(tag,9.,fg);
        text(ui,&count,tag.center(),Align2::CENTER_CENTER,semibold(12.),color(if remove{"activeButtonFg"}else{"activeButtonBg"}));
    }
    enabled&&hit.clicked()
}
macro_rules! ui_icon{($file:literal)=>{[
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),"/.upstream/AyuGramDesktop/Telegram/lib_ui/icons/",$file,".png")) as &[u8],
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),"/.upstream/AyuGramDesktop/Telegram/lib_ui/icons/",$file,"@2x.png")),
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),"/.upstream/AyuGramDesktop/Telegram/lib_ui/icons/",$file,"@3x.png")),
]}}
pub(super) fn heading(ui:&mut Ui,title:&str,has_menu:bool)->(bool,Option<Pos2>){
    let r=row(ui,48.);
    let close=button(ui,Rect::from_min_size(r.right_top()-vec2(48.,0.),Vec2::splat(48.)),ui.scope_id().with("close"));
    let fg=|hover|color(if hover{"boxTitleCloseFgOver"}else{"boxTitleCloseFg"});
    let cross=assets::load_adaptive_mask(ui.ctx(),"pack-close",ui_icon!("box_button_close"));
    assets::paint_icon(ui.painter(),&cross,Rect::from_center_size(close.rect.center(),Vec2::splat(16.)),fg(close.hovered()));
    let mut at=None;
    if has_menu{
        let menu=button(ui,Rect::from_min_size(r.right_top()-vec2(88.,0.),vec2(40.,48.)),ui.scope_id().with("more"));
        let dots=assets::load_adaptive_mask(ui.ctx(),"title-menu-dots",ui_icon!("title_menu_dots"));
        assets::paint_icon(ui.painter(),&dots,Rect::from_center_size(menu.rect.center(),vec2(8.,20.)),fg(menu.hovered()));
        if menu.clicked(){at=Some(menu.rect.right_bottom()-vec2(5.,2.));}
    }
    paint_left_elided(ui,r,title,semibold(16.),color("windowFg"),r.left()+24.,r.right()-24.-if has_menu{88.}else{48.});
    (close.clicked(),at)
}
enum Intent{
    Menu(Menu),Move(Edit),Choose(Item),Footer(Footer),Close,
}
fn plus(ui:&Ui,r:Rect,emoji:bool){
    let d=if emoji{13.}else{22.};
    let c=r.center();
    ui.painter().circle_filled(c,if emoji{16.}else{28.},color("windowBgOver"));
    for v in [vec2(d/2.,0.),vec2(0.,d/2.)]{
        ui.painter().line_segment([c-v,c+v],(2.,color("windowActiveTextFg")));
    }
}
fn grid(ui:&mut Ui,pack:&Pack,media:&mut Library,h:f32,enabled:bool,editing:bool,
        drag:&mut Option<(usize,usize)>,held:&mut Option<(i64,Instant)>,preview:&mut Option<usize>,
        can_send:bool)->Option<Intent>{
    let mut out=None;
    let emoji=pack.set.emojis;
    let (cell,padding)=if emoji{(vec2(42.,39.),vec2(12.,0.))}else{(Vec2::splat(64.),vec2(19.,13.))};
    let side=if emoji{27.}else{58.};
    let radius=if emoji || pack.set.masks{0}else{Library::STICKER_RADIUS};
    let columns=(((ui.available_width()-2.*padding.x)/cell.x) as usize).max(1);
    let count=pack.items.len()+usize::from(pack.can_add()&&!editing);
    let before=preview.is_some();
    let pressed=ui.input(|i|i.pointer.primary_down());
    if !pressed{*held=None;*preview=None;}
    let area=crate::ui::scroll::vertical(ui,("sticker-grid",pack.set.id),false).max_height(h).auto_shrink([false,false])
        .show_viewport(ui,|ui,range|{
        let body=row(ui,cell.y*count.div_ceil(columns) as f32+2.*padding.y);
        let pos=|index:usize|body.min+padding+vec2((index%columns)as f32*cell.x,(index/columns)as f32*cell.y)+cell*0.5;
        let start=(((range.top()-padding.y)/cell.y)as usize)*columns;
        let end=((((range.bottom()-padding.y)/cell.y).ceil()as usize)*columns).min(count);
        for i in start..end{
            let center=pos(i);
            let rect=Rect::from_center_size(center,cell);
            let id=ui.scope_id().with(("pack-cell",pack.set.id,i));
            let Some(item)=pack.items.get(i) else{
                plus(ui,rect,emoji);
                let hit=button(ui,rect,id);
                if enabled&&hit.clicked(){out=Some(Intent::Menu(Menu::add(hit.interact_pointer_pos().unwrap_or(center),pack)));}
                continue;
            };
            let hit=ui.interact(rect,id,if editing{Sense::click_and_drag()}else{Sense::click()})
                .on_hover_cursor(if editing{egui::CursorIcon::Grab}else{egui::CursorIcon::PointingHand});
            let over=enabled && hit.contains_pointer();
            if over{
                ui.painter().rect_filled(rect.shrink2(vec2(1.,2.)),8.,color("windowBgOver"));
            }
            if enabled && !pack.set.masks && hit.secondary_clicked() && (emoji||can_send){
                out=Some(Intent::Menu(Menu::element(hit.interact_pointer_pos().unwrap_or(center),pack,item)));
            }
            if enabled && editing{
                if hit.drag_started_by(egui::PointerButton::Primary){*drag=Some((i,i));}
                if over && let Some((_,to))=drag{*to=i;}
            }else if enabled{
                if hit.is_pointer_button_down_on() && pressed{
                    let start=held.get_or_insert((item.doc.id(),Instant::now()));
                    let delay=Duration::from_millis(500);
                    if start.1.elapsed()>=delay{*preview=Some(i);}
                    else{ui.ctx().request_repaint_after(delay.saturating_sub(start.1.elapsed()));}
                }
                if over && preview.is_some(){*preview=Some(i);}
                if !before && hit.clicked() && can_send && !pack.set.masks{out=Some(Intent::Choose(item.clone()));}
            }
            let tint=if item.uses_text_color(){color("windowFg")}else{Color32::WHITE};
            let mut painted_at=center;
            if let Some((from,to))=*drag{
                if from==i{continue;}
                if i>from && i<=to{painted_at=pos(i-1);}
                if i<from && i>=to{painted_at=pos(i+1);}
            }
            media.paint_grid_preview(ui,item,Rect::from_center_size(painted_at,Vec2::splat(side)),enabled&&preview.is_none(),tint,radius);
        }
        if let Some((from,to))=*drag{
            if let Some(item)=pack.items.get(from) && let Some(point)=ui.input(|i|i.pointer.interact_pos()){
                media.paint_grid_preview(ui,item,Rect::from_center_size(point,Vec2::splat(side)),false,Color32::WHITE,radius);
                if point.y<ui.clip_rect().top()+15.||point.y>ui.clip_rect().bottom()-15.{
                    ui.scroll_with_delta(vec2(0.,if point.y<ui.clip_rect().center().y{8.}else{-8.}));
                    ui.ctx().request_repaint();
                }
                if !pressed && enabled && from!=to && to<pack.items.len(){
                    out=Some(Intent::Move(Edit::Reorder{document:item.doc.id(),position:to}));
                }
            }
            if !pressed{*drag=None;}
        }
    });
    crate::ui::scroll::overlay(ui,&area,crate::ui::scroll::Kind::Dialogs);
    out
}
pub(super) fn show(root:&Ui,app:&mut App,state:&mut State,top:bool,escape:bool){
    let free=top&&!state.busy();
    let Some(v)=state.view.as_mut()else{return};
    let mut intent=None;
    let emoji=v.pack.as_ref().is_some_and(|p|p.set.emojis);
    let size=bounds(root,if emoji{311.}else{434.});
    let can_send=!app.show_settings && v.chat.is_some_and(|id|crate::ui::send_files::target(app,id).is_some());
    let layer=overlay(Id::unique("sticker-view")).show(root.ctx(),|ui|{
        ui.spacing_mut().item_spacing=Vec2::ZERO;
        ui.set_width(size.x);
        let Some(pack)=&v.pack else{
            let (close,_)=heading(ui,tr("lng_contacts_loading","Загрузка…"),false);
            if close{intent=Some(Intent::Close);}
            row(ui,(size.y-48.).max(1.));return;
        };
        let (close,menu)=heading(ui,&pack.set.title,!v.editing&&!pack.set.short_name.is_empty());
        intent=grid(ui,pack,&mut app.emoji_panel.media,(size.y-114.).max(1.),free,v.editing,
            &mut v.drag,&mut v.held,&mut v.preview,can_send);
        let action=Footer::for_pack(pack,v.editing,app.account.premium);
        if footer(ui,pack,action,free){intent=Some(Intent::Footer(action));}
        if close{intent=Some(Intent::Close);}
        else if let Some(pos)=menu{intent=Some(Intent::Menu(Menu::pack(pos,pack)));}
        if let Some(item)=v.preview.and_then(|i|pack.items.get(i)){
            app.emoji_panel.media.enlarge(ui,item);
        }
    });
    if !top{return;}
    if escape||layer.backdrop_response.clicked()||matches!(intent,Some(Intent::Close)){
        state.close_view();return;
    }
    let Some(pack)=&v.pack else{return};
    let key=pack.key();
    match intent{
        Some(Intent::Menu(m))=>state.menu=Some(m.bound(app,v.chat)),
        Some(Intent::Move(edit))=>{state.request(app,Action::Modify(key,edit));}
        Some(Intent::Choose(item))=>if let Some(id)=v.chat && can_send{
            state.close_view();
            if emoji{app.emoji_panel.custom_choice=Some(item);}
            else{crate::ui::send_confirmation::document(app,id,item,false);}
        }
        Some(Intent::Footer(action))=>match action{
            Footer::Install=>{state.request(app,Action::Install(key,Install::Add));}
            Footer::Unlock=>{state.close_view();app.open_settings(crate::ui::SettingsPage::Premium);app.store_settings.emoji_status_preview();}
            Footer::Edit=>v.editing=true,
            Footer::Remove=>state.prompt=Some(Prompt::remove(pack)),
            Footer::Done if v.editing=>v.editing=false,
            Footer::Done=>state.close_view(),
        }
        _=>{}
    }
}
