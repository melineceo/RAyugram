//! The editor occupies a separate right column. A draft is never a saved
//! selection and closing the column restores the original palette.
use super::{App,Package,Key,Theme,Pending,Request,request,dialogs::{self,Dialog,FileAction},cards::item};
use crate::ui::{theme::{self,ROLES,color,semibold},ayu_settings::header_button,settings_search,scroll,window};
use eframe::egui::{self,Ui,Rect,Vec2,Align2,Id,Sense,FontId,Key as K,vec2};

pub(super) struct Editor {
    pub package:Package,
    pub original: Option<Theme>,
    pub changed:bool,
    query:String,
    selected:Option<usize>,
    focus:bool,
}
impl Editor {
    pub fn key(&self)->Option<Key>{self.original.as_ref().map(|t|t.key)}
}
fn draft(app:&App)->Package {
    let mut p=app.themes.current(&app.settings).cloned().unwrap_or_else(||Package::current(None,false));
    if app.settings.wallpaper_file.is_some() || p.wallpaper.is_none(){
        p.wallpaper=Some(app.wallpapers.snapshot());
    }
    p.tiled=app.appearance.wallpaper_tiled;
    p
}
pub(super) fn begin(app:&mut App,original:Option<Theme>,import:Option<Package>){
    if app.themes.editor.is_some(){super::editing_warning(app);return;}
    window::third::palette_column(&app.context,true);
    let changed=import.is_some();
    let mut package=import.unwrap_or_else(||draft(app));
    if package.wallpaper.is_none(){package.wallpaper=draft(app).wallpaper;}
    app.themes.editor=Some(Editor{original,package,changed,query:String::new(),selected:None,focus:true});
    app.settings.system_night=false;
    app.settings_save_after=Some(std::time::Instant::now());
    preview(app);
}
pub(super) fn preview(app:&mut App){
    if let Some(e)=app.themes.editor.as_ref(){
        e.package.base().select_custom(&app.context,&e.package.colors);
        if let Some(image)=&e.package.wallpaper{
            app.assets.background=crate::ui::assets::wallpaper_texture(&app.context,"editor-background",image,egui::TextureOptions::LINEAR_REPEAT);
        }
        app.refresh_theme_colors();
    }
}
pub(super) fn close(app:&mut App){
    if app.themes.editor.take().is_none(){return;}
    window::third::palette_column(&app.context,false);
    app.themes.dialog=None;
    super::apply_current(app);
    app.wallpapers.restore_override(&app.context,&mut app.assets.background,app.settings.wallpaper_blurred);
    app.refresh_theme_colors();
}
pub(super) fn import(app:&mut App,mut p:Package){
    if let Some(editor)=app.themes.editor.as_mut(){
        editor.query.clear();editor.selected=None;
        if p.wallpaper.is_none(){p.wallpaper=editor.package.wallpaper.clone();p.tiled=editor.package.tiled;}
        editor.package=p;editor.changed=true;
        preview(app);
    }
}
enum Action {Close, Save, Row(usize), File(FileAction), Reveal}
fn reveal(app:&mut App){
    let Some(e)=app.themes.editor.as_ref()else{return;};
    #[cfg(windows)]{
        let Some(path)=app.paths.as_ref().map(|p|p.settings.with_file_name("editing.tdesktop-palette")) else{return;};
        if let Err(error)=crate::storage::atomic::write_atomic(&path,e.package.palette_text().as_bytes())
            .and_then(|_|crate::storage::downloads::opener::reveal_file(&path)) { app.themes.message=Some(error.to_string()); }
    }
}
fn header(ui:&mut Ui,e:&mut Editor,action:&mut Option<Action>){
    let r=ui.allocate_exact_size(vec2(ui.available_width(),44.),Sense::hover()).0;
    ui.painter().text(r.left_center()+vec2(17.,0.),Align2::LEFT_CENTER,"Изменить цветовую палитру",semibold(16.),color("boxTitleFg"));
    let right=r.right_top();
    if header_button(ui,Rect::from_min_size(right-vec2(44.,0.),Vec2::splat(44.)),"Закрыть","theme-editor-close",6.,Vec2::splat(32.),
        crate::ui::channel_tools::resource!("info/info_close"),false).clicked(){*action=Some(Action::Close);}
    let menu=header_button(ui,Rect::from_min_size(right-vec2(88.,0.),Vec2::splat(44.)),"Действия","theme-editor-menu",18.,vec2(8.,20.),[
        include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots.png"),
        include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots@2x.png"),
        include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots@3x.png")],false);
    egui::Popup::menu(&menu).anchor(Rect::from_min_size(right+vec2(-13.,37.),Vec2::ZERO)).align(egui::RectAlign::BOTTOM_END)
        .frame(crate::ui::history_menu::history_popup_frame()).style(crate::ui::history_menu::menu_style).show(|ui|{
            ui.set_width(234.);ui.spacing_mut().item_spacing=Vec2::ZERO;
            if item(ui,"Экспортировать тему","export-theme",crate::ui::channel_tools::resource!("menu/export_theme")){*action=Some(Action::File(FileAction::Export));}
            if item(ui,"Импортировать тему","import-theme",crate::ui::channel_tools::resource!("menu/import_theme")){*action=Some(Action::File(FileAction::Import));}
            if item(ui,"Показать файл с палитрой","palette-file",crate::ui::channel_tools::resource!("menu/palette")){*action=Some(Action::Reveal);}
        });
    let id=Id::unique("theme-editor-search");
    if std::mem::take(&mut e.focus){ui.memory_mut(|m|m.request_focus(id));}
    let old=e.query.clone();
    settings_search::search_field(ui,&mut e.query,id);
    if old!=e.query{e.selected=None;scroll::reset(ui,"palette");}
}
fn rows(ui:&mut Ui,e:&mut Editor,action:&mut Option<Action>,height:f32){
    let query=e.query.to_lowercase();
    let visible=ROLES.iter().enumerate().filter_map(|(i,(k,_,_,desc))|{
        (query.is_empty() || query.split_whitespace().all(|word|k.to_lowercase().contains(word)||desc.to_lowercase().contains(word))).then_some(i)
    }).collect::<Vec<_>>();
    let focused=ui.memory(|m|m.has_focus(Id::unique("theme-editor-search")));
    let mut scroll_to=None;
    if focused && !visible.is_empty() && ui.memory(|m|m.top_modal_layer().is_none()){
        let page=(height/99.).floor().max(1.) as isize;
        for (key,skip) in [(K::ArrowDown,1),(K::ArrowUp,-1),(K::PageUp,-page),(K::PageDown,page)]{
            if ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,key)){
                let n=e.selected.map_or(-1,|n|n as isize);
                let selected=(n+skip).clamp(0,visible.len() as isize-1) as usize;
                e.selected=Some(selected);
                scroll_to=Some(selected);
            }
        }
        if ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,K::Enter)){
            *action=Some(Action::Row(visible[e.selected.unwrap_or_default().min(visible.len()-1)]));
        }
        if ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,K::Escape)){
            if e.query.is_empty(){ui.memory_mut(|m|m.surrender_focus(Id::unique("theme-editor-search")));}
            else{e.query.clear();e.selected=None;scroll::reset(ui,"palette");}
        }
    }
    let mut area=scroll::vertical(ui,"palette",false).max_height(height).auto_shrink([false,false]);
    if let Some(index)=scroll_to{area=area.vertical_scroll_offset((index as f32*99.-height/2.+49.).max(0.));}
    let result=area.show_rows(ui,99.,visible.len(),|ui,range|{
        let pointer=ui.input(|i|i.pointer.delta().length()>0.);
        for pos in range{
            let (name,index,_,desc)=ROLES[visible[pos]];
            let (r,res)=ui.allocate_exact_size(vec2(ui.available_width(),99.),Sense::click());
            let res=res.on_hover_cursor(egui::CursorIcon::PointingHand);
            if res.hovered() && pointer{e.selected=Some(pos);}
            if res.clicked()||res.secondary_clicked(){*action=Some(Action::Row(visible[pos]));}
            let selected=e.selected==Some(pos);
            let p=ui.painter().with_clip_rect(ui.clip_rect().intersect(r));
            if selected{p.rect_filled(r,0.,color("windowBgOver"));}
            let text=crate::ui::appearance::elided_text(ui,name,semibold(15.),color("windowFg"),r.width()-140.).0;
            p.text(r.min+vec2(17.,10.),Align2::LEFT_TOP,text,semibold(15.),color("windowFg"));
            let desc=crate::ui::appearance::elided_text(ui,desc,FontId::proportional(13.),color("windowSubTextFg"),r.width()-34.).0;
            p.text(r.min+vec2(17.,71.),Align2::LEFT_TOP,desc,FontId::proportional(13.),color("windowSubTextFg"));
            let swatch=Rect::from_min_size(r.right_top()+vec2(-107.,10.),vec2(90.,51.));
            p.rect_filled(swatch.expand(2.),3.,Color32::from_black_alpha(55));
            let sample=e.package.colors[index];
            if sample.a()!=255{theme::picker::checker(ui,swatch);}
            p.rect_filled(swatch,1.,sample);
        }
    });
    scroll::overlay(ui,&result,scroll::Kind::Dialogs);
}
use egui::Color32;
pub(crate) fn split(root:&mut Ui,app:&mut App)->Option<Rect>{
    let blocked=app.themes.modal();
    let e=app.themes.editor.as_mut()?;
    let bounds=root.available_rect_before_wrap();
    let mut main=bounds;
    main.max.x=(bounds.right()-window::WINDOW_MIN_WIDTH).max(bounds.left());
    let rect=Rect::from_min_max(main.right_top(),bounds.max);
    let mut action=None;
    egui::Area::new(Id::unique("theme-editor-column")).order(egui::Order::Middle).fixed_pos(rect.min)
      .default_size(rect.size()).constrain(false).fade_in(false).show(root.ctx(),|ui|{
        ui.set_clip_rect(rect);ui.set_width(rect.width());ui.set_height(rect.height());
        ui.spacing_mut().item_spacing=Vec2::ZERO;
        ui.painter().rect_filled(rect,0.,color("windowBg"));
        if blocked{ui.disable();}
        header(ui,e,&mut action);
        rows(ui,e,&mut action,(rect.height()-90.-47.).max(1.));
        let bottom=Rect::from_min_size(rect.left_bottom()-vec2(0.,47.),vec2(rect.width(),47.));
        let res=ui.interact(bottom,ui.scope_id().with("save"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(bottom,0.,color(if res.hovered(){"activeButtonBgOver"}else{"activeButtonBg"}));
        ui.painter().text(bottom.center(),Align2::CENTER_CENTER,"Сохранить тему",semibold(14.),color("activeButtonFg"));
        if res.clicked(){action=Some(Action::Save);}
    });
    match action{
        Some(Action::Close) if e.changed=>app.themes.dialog=Some(Dialog::Discard),
        Some(Action::Close)=>close(app),
        Some(Action::Row(key))=>{
            let old=e.package.colors[ROLES[key].1];
            app.themes.dialog=Some(Dialog::Color(key,Box::new(theme::picker::Editor::rgba(old))));
        }
        Some(Action::Save)=>{
            if let Some(key)=e.key(){request(app,Pending::Inspect,Request::Inspect(key));}
            else{dialogs::save(app,None);}
        }
        Some(Action::File(a))=>dialogs::file(app,a),
        Some(Action::Reveal)=>reveal(app),
        None=>{}
    }
    Some(main)
}
