use super::{App,Theme,Pending,Request,Key,Package,dialogs::Dialog,document,prefetch,request,mobile,editor};
use crate::ui::{theme::color,appearance as rows,assets,chats,history_menu};
use eframe::egui::{self,Align2,Color32,FontId,Rect,Sense,Ui,Vec2,pos2,vec2};
use std::sync::Arc;

pub(crate) fn menu(ui:&mut Ui,app:&mut App){
    ui.set_width(156.);
    if item(ui,"Создать тему","menu/colors",crate::ui::channel_tools::resource!("menu/colors")){
        if app.themes.editing(){super::editing_warning(app)}
        else{app.themes.dialog=Some(Dialog::Create(None));}
    }
}
pub(super) fn item(ui:&mut Ui,title:&str,key:&'static str,masks:[&[u8];3])->bool{
    let icon=assets::load_adaptive_mask(ui.ctx(),key,masks);
    let response=chats::menu_row_with_padding(ui,Some(&icon),title,color("windowFg"),13.);
    if response.clicked() || response.secondary_clicked(){ui.close();true}else{false}
}

pub(crate) fn content(ui:&mut Ui,app:&mut App){
    rows::divider_bar(ui);
    if !app.ayu.streamer_mode && let Some(mut enabled)=app.themes.content {
        ui.add_space(6.);
        rows::subsection_title(ui,"Материалы деликатного характера");
        if rows::toggle_row(ui,"Показывать материалы 18+",&mut enabled,!app.themes.busy(Pending::SetContent)){
            request(app,Pending::SetContent,Request::Content(Some(enabled)));
        }
        ui.add_space(6.);
        rows::compact_divider_text(ui,"Не скрывать медиафайлы, предназначенные только для взрослых.");
    }
}

fn caption(ui:&Ui,title:&str,w:f32,active:bool)->Arc<egui::Galley>{
    let mut job=egui::text::LayoutJob::simple(title.to_owned(),FontId::proportional(13.),color(if active{"windowActiveTextFg"}else{"windowSubTextFg"}),w);
    job.halign=egui::Align::Center;
    job.wrap.max_rows=2;
    ui.painter().layout_job(job)
}
pub(crate) fn section(ui:&mut Ui,app:&mut App){
    prefetch(app);
    if app.ayu.streamer_mode{return;}
    let selection=app.themes.selection(&app.settings).clone();
    let active=if selection.account==app.account.id{selection.cloud}else{0};
    let mut list=app.themes.list.clone();
    if app.themes.current(&app.settings).is_some() && !list.iter().any(|t|t.key.id==active){
        list.push(Theme{key:Key{id:active,hash:0},title:selection.title,slug:String::new(),owner:false,emoji:None,doc:None,settings:vec![]});
    }
    if list.is_empty(){return;}
    rows::divider_bar(ui);
    ui.add_space(14.);
    let p=ui.next_widget_position();
    rows::subsection_title(ui,"Пользовательские темы");
    if !app.themes.expanded && list.len()>4 {
        let r=Rect::from_min_size(p+vec2(ui.available_width()-130.,0.),vec2(108.,34.));
        let hit=ui.interact(r,ui.scope_id().with("more-themes"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().text(r.right_center(),Align2::RIGHT_CENTER,"Показать все",FontId::proportional(13.),color("windowActiveTextFg"));
        if hit.clicked(){app.themes.expanded=true;}
        else{
            if let Some(i)=list.iter().position(|e|e.key.id==active) && i>=4{list.swap(3,i);}
            list.truncate(4);
        }
    }
    ui.add_space(10.);
    let w=(ui.available_width()-44.).max(1.);
    let width=((w-12.)/4.).floor().clamp(1.,80.);
    let gap=(w-width*4.)/3.;
    for row in list.chunks(4){
        let labels:Vec<_>=row.iter().map(|t|caption(ui,&t.title,width,active==t.key.id)).collect();
        let height=if labels.iter().any(|g|g.rows.len()>1){147.}else{129.};
        let area=ui.allocate_exact_size(vec2(ui.available_width(),height),Sense::hover()).0;
        for (i,(t,label)) in row.iter().zip(labels).enumerate(){
            let origin=area.min+vec2(22.+(i as f32*(width+gap)).round(),0.);
            let rect=Rect::from_min_size(origin,vec2(width,92.));
            let hit=ui.interact(Rect::from_min_size(origin,vec2(width,height-8.)),ui.scope_id().with(("cloud-theme",t.key.id)),Sense::click());
            if ui.is_rect_visible(rect){document(app,t);}
            let selected=t.key.id==active;
            let waiting=app.themes.busy(Pending::File(t.key));
            hit.widget_info(||egui::WidgetInfo::selected(egui::Role::RadioButton,ui.is_enabled()&&!waiting,selected,&t.title));
            let mobile=t.emoji.is_some() && t.doc.is_none() && t.setting(app.settings.embedded_theme.dark()).is_some();
            let alternate=if mobile{t.setting(app.settings.embedded_theme.dark()).map(|s|mobile_package(app,s))}else{None};
            let data=if selected{app.themes.current(&app.settings)}else{app.themes.docs.get(&t.key).and_then(|d|d.as_ref().ok()).or(alternate.as_ref())};
            if ui.is_rect_visible(rect){
                card(ui,rect,data,selected,waiting,t);
                ui.painter().galley(pos2(rect.center().x,rect.top()+99.),label,color("windowSubTextFg"));
            }
            let hit=if !waiting && (t.doc.is_some()||mobile||t.owner||!t.settings.is_empty()){
                hit.on_hover_cursor(egui::CursorIcon::PointingHand)
            }else{hit};
            if hit.clicked() && !waiting && !selected {
                if app.themes.editing(){super::editing_warning(app);}
                else if let Some(data)=data && !mobile{app.themes.dialog=Some(Dialog::Preview(t.clone(),data.clone()));}
                else if let Some(Err(e))=app.themes.docs.get(&t.key){
                    app.themes.message=Some(e.clone());
                    app.themes.docs.remove(&t.key);
                }
                else if t.owner && !mobile{app.themes.dialog=Some(Dialog::Create(Some(t.clone())));}
                else if mobile {request_mobile(app,t);}
                else if !t.settings.is_empty(){app.themes.dialog=Some(Dialog::Mobile(t.clone()));}
                else if t.doc.is_none(){app.themes.message=Some("У этой темы пока нет версии для ПК.".into());}
            }
            context(app,t,&hit,selected,mobile);
        }
    }
}
fn mobile_package(app:&App,s:&grammers_tl_types::types::ThemeSettings)->Package{mobile(app.settings.embedded_theme.dark(),s)}
pub(super) fn request_mobile(app:&mut App,t:&Theme){
    if let Some(s)=t.setting(app.settings.embedded_theme.dark()){
        request(app,Pending::Mobile,Request::Mobile(t.key,Box::new(s.clone())));
    }
}
fn card(ui:&Ui,r:Rect,data:Option<&Package>,selected:bool,waiting:bool,t:&Theme){
    let painter=ui.painter().with_clip_rect(ui.clip_rect().intersect(r));
    let Some(p)=data else{
        painter.rect_filled(r,6.,color("windowBgOver"));
        if waiting{egui::Spinner::new().size(20.).paint_at(ui,Rect::from_center_size(r.center(),Vec2::splat(20.)));}
        else{
            let brush=assets::load_adaptive_mask(ui.ctx(),"theme-preview",crate::ui::channel_tools::resource!("theme_preview"));
            assets::paint_icon(&painter,&brush,Rect::from_center_size(r.center(),Vec2::splat(48.)),color("menuIconFg"));
        }
        return;
    };
    let mut bg=p.color("windowBgOver");
    if let Some(img)=&p.wallpaper {
        let bytes=img.get_pixel(img.width()/2,img.height()/2).0;
        bg=Color32::from_rgb(bytes[0],bytes[1],bytes[2]);
    }
    painter.rect_filled(r,6.,bg);
    for (x,y,c) in [(6.,8.,"msgInBg"),(r.width()-46.,28.,"msgOutBg")]{
        painter.rect_filled(Rect::from_min_size(r.min+vec2(x,y),vec2(40.,14.)),2.,p.color(c));
    }
    let center=r.center_bottom()-vec2(0.,23.);
    let accent=p.color("windowBgActive");
    if let Some(emoji)=t.emoji.as_deref().filter(|_|t.doc.is_none()){
        painter.text(center,Align2::CENTER_CENTER,emoji,FontId::proportional(22.),p.color("windowFg"));
        if selected{painter.rect_stroke(r,6.,(2.,accent),egui::StrokeKind::Inside);}
    }else{
        painter.circle_stroke(center,8.,(2.,accent));
        if selected{painter.circle_filled(center,5.,accent);}
    }
}
fn context(app:&mut App,t:&Theme,r:&egui::Response,selected:bool,mobile:bool){
    let id=r.id.with("theme-actions");
    let Some(origin)=history_menu::context_anchor(r,id) else {return;};
    let url=t.url();
    let edit=selected && t.owner && t.doc.is_some();
    let count=url.is_some() as usize + edit as usize + (!mobile) as usize;
    if count==0{return;}
    let screen=r.ctx.content_rect();
    let w=156f32.min(screen.width());
    let h=count as f32*34.+10.;
    let x=if origin.x+w+5.<=screen.right(){origin.x+5.}else{origin.x-w-5.};
    let y=origin.y.min(screen.bottom()-h).max(screen.top());
    egui::Popup::context_menu(r).id(id).at_position(pos2(x.max(screen.left()),y))
        .align_alternatives(&[]).frame(history_menu::history_popup_frame()).style(history_menu::menu_style)
        .show(|ui|{
            ui.set_width(w);
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            if let Some(url)=url && item(ui,"Поделиться","theme-share",crate::ui::channel_tools::resource!("menu/share")){
                ui.ctx().copy_text(url);app.suggestion.link_copied();
            }
            if edit && item(ui,"Изменить","theme-edit",crate::ui::channel_tools::resource!("menu/colors")){
                editor::begin(app,Some(t.clone()),None);
            }
            if !mobile && item(ui,"Удалить","theme-remove",crate::ui::channel_tools::resource!("menu/delete")){
                app.themes.dialog=Some(Dialog::Delete(t.clone()));
            }
        });
}

#[cfg(test)]
#[test]
fn theme_context_menu_only_opens_confirmation() {
    for button in [egui::PointerButton::Primary,egui::PointerButton::Secondary] {
        let ctx=egui::Context::default();
        let mut app=App::isolated(&ctx);
        let theme=Theme{key:Key{id:23,hash:42},slug:"custom".into(),title:"Saved".into(),
            owner:false,emoji:None,doc:None,settings:vec![]};
        history_menu::exercise_context_menu(&ctx,"Удалить",button,|r|{
            context(&mut app,&theme,r,false,false);
        });
        assert!(matches!(app.themes.dialog,Some(Dialog::Delete(ref t)) if t.key==theme.key));
        assert!(app.themes.pending.is_empty());
    }
}
