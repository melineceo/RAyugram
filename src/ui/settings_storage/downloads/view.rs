use super::*;
use crate::ui::{controls,power::interface_duration};
use chrono::{Datelike,Local};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum Choice{Jump,Reveal,Open,Cancel,Forward,Delete,Select,Clear}

pub(super) fn choices(active:bool,linked:bool,selection:bool,over_selected:bool,forward:bool)->Vec<Choice>{
    let mut actions=Vec::with_capacity(5);
    if linked{actions.push(Choice::Jump);}
    actions.push(if active{Choice::Cancel}else{Choice::Reveal});
    if !selection||over_selected{
        if forward{actions.push(Choice::Forward);}
        actions.push(Choice::Delete);
    }
    actions.push(if over_selected{Choice::Clear}else{Choice::Select});
    actions
}

fn context_menu(ui:&mut egui::Ui,options:&[Choice],selected:bool)->Option<Choice>{
    let entries=options.iter().map(|&choice|{
        let (label,icon)=match choice {
            Choice::Jump=>(tr("lng_context_to_msg","Перейти к сообщению"),icon!("menu/show_in_chat")),
            Choice::Reveal=>(tr("lng_context_show_in_folder","Открыть папку с файлом"),icon!("menu/show_in_folder")),
            Choice::Cancel=>(tr("lng_context_cancel_download","Отменить загрузку"),icon!("menu/cancel")),
            Choice::Forward if selected=>(tr("lng_context_forward_selected","Переслать выбранное"),icon!("menu/forward")),
            Choice::Forward=>(tr("lng_context_forward_msg","Переслать"),icon!("menu/forward")),
            Choice::Delete=>(tr("lng_context_delete_from_disk","Удалить с диска"),icon!("menu/delete")),
            Choice::Select=>(tr("lng_context_select_msg","Выделить"),icon!("menu/select")),
            Choice::Clear=>(tr("lng_context_clear_selection","Отменить выбор"),icon!("menu/select")),
            Choice::Open=>unreachable!(),
        };
        (label,icon,choice)
    }).collect::<Vec<_>>();
    let fg=color("windowFg");
    let width=entries.iter().map(|(label,..)|ui.painter().layout_no_wrap(
        (*label).to_owned(),FontId::proportional(13.),fg).size().x+71.).fold(160.,f32::max);
    ui.set_width(width.ceil());
    ui.spacing_mut().item_spacing=Vec2::ZERO;
    let mut result=None;
    for (label,icon,choice) in entries{
        if chats::menu_row(ui,Some(&appearance::source_texture(ui,icon)),label,fg).clicked(){
            result=Some(choice);
            ui.close();
        }
    }
    result
}

fn empty(ui:&mut egui::Ui,height:f32,search:bool){
    let top=(height/3.-32.).max(0.);
    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),top+120.),Sense::hover());
    let icon=appearance::source_texture(ui,icon!("info/info_media_file_empty"));
    let tint=color("windowSubTextFg");
    paint_icon(ui.painter(),&icon,Rect::from_center_size(r.center_top()+vec2(0.,top+32.),vec2(96.,64.)),tint);
    let label=if search{tr("lng_media_file_empty_search","Файлы не найдены")}else{tr("lng_media_file_empty","Здесь пока нет файлов")};
    ui.painter().text(r.center_top()+vec2(0.,top+80.),Align2::CENTER_TOP,label,FontId::proportional(13.),tint);
}

fn date(ms:i64)->String{
    let Some(t)=chrono::DateTime::from_timestamp_millis(ms).map(|time|time.with_timezone(&Local)) else{return String::new();};
    let month=["янв","фев","мар","апр","мая","июн","июл","авг","сен","окт","нояб","дек"][t.month0() as usize];
    let year=if t.year()==Local::now().year(){String::new()}else{format!(" {}",t.year())};
    format!("{} {month}{year} в {}",t.day(),t.format("%-H:%M"))
}

fn tile(ui:&egui::Ui,id:egui::Id,rect:Rect,thumb:Option<egui::TextureHandle>,r:&Row,
    name:&str,selecting:bool,selected:bool){
    let p=ui.painter();
    if let Some(image)=thumb{
        let dim=image.size_vec2();
        let span=Vec2::splat(dim.x.min(dim.y))/dim;
        let uv=Rect::from_center_size(pos2(0.5,0.5),span);
        p.add(egui::epaint::RectShape::filled(rect,2.,Color32::WHITE).with_texture(image.id(),uv));
    }else{
        let (extension,tone)=media_view::document_preview(name,"");
        p.rect_filled(rect,2.,color(["msgFile1Bg","msgFile2Bg","msgFile3Bg","msgFile4Bg"][tone]));
        if !r.active(){
            let fg=color("windowFgActive");
            let (ext,_)=appearance::elided_text(ui,&extension,semibold(18.),fg,60.);
            p.text(rect.center(),Align2::CENTER_CENTER,ext,semibold(18.),fg);
        }
    }
    if r.active(){
        let center=rect.center();
        let fraction=r.received() as f32/r.total.max(1) as f32;
        let from=-std::f32::consts::FRAC_PI_2;
        let sweep=fraction.clamp(0.01,1.)*std::f32::consts::TAU;
        let tint=color("windowFgActive");
        p.circle_filled(center,19.,Color32::from_black_alpha(86));
        p.add(egui::Shape::line((0..=40).map(|i|center+Vec2::angled(from+sweep*i as f32/40.)*17.).collect(),
            egui::Stroke::new(2.,tint)));
        let cancel=appearance::source_texture(ui,icon!("history_audio_cancel"));
        paint_icon(p,&cancel,Rect::from_center_size(center,cancel.size_vec2()),tint);
    }
    let visible=ui.ctx().animate_bool_with_time(id.with("selecting"),selecting,interface_duration(ui.ctx(),0.12));
    if visible>0. {
        let center=rect.right_bottom()-Vec2::splat(15.);
        let on=ui.ctx().animate_bool_with_time(id.with("checked"),selected,interface_duration(ui.ctx(),0.12));
        let bg=color("overviewCheckBg").lerp_to_gamma(color("overviewCheckBgActive"),on);
        p.circle(center,9.,bg.gamma_multiply(visible),(2.,color("overviewCheckBorder").gamma_multiply(visible)));
        if on>0.{
            paint_icon(p,&controls::check_icon(ui),Rect::from_center_size(center,vec2(14.,10.)),
                color("overviewCheckFgActive").gamma_multiply(on*visible));
        }
    }
}

fn item(ui:&mut egui::Ui,app:&App,panel:&mut Panel,index:usize,bounds:Rect,divider:bool,can_forward_all:bool)->Option<Choice>{
    let row=&panel.rows[index];
    let key=Key::of(row);
    let id=ui.scope_id().with(("download",key.0,key.1));
    let hit=ui.interact(bounds,id,Sense::click());
    let selected=panel.selected.contains(&key);
    let selecting=!panel.selected.is_empty();
    let name=row.name();
    let linked=super::linked(app,row);
    hit.widget_info(||egui::WidgetInfo::selected(egui::Role::Button,true,selected,&name));
    let tile_rect=Rect::from_min_size(bounds.min+vec2(14.,3.),Vec2::splat(70.));
    let image=panel.thumbnails.get(ui,app,row);
    tile(ui,id,tile_rect,image,row,&name,selecting,selected);
    let left=bounds.left()+100.;
    let right=bounds.right()-14.;
    let label_width=appearance::paint_left_elided(ui,bounds.translate(vec2(0.,16.-bounds.height()/2.)),&name,
        semibold(13.),color("windowFg"),left,right);
    let title=Rect::from_min_size(pos2(left,bounds.top()+7.),vec2(label_width,18.));
    let status=if row.active(){
        if row.total>0{format!("{} / {}",size(row.received()),size(row.total))}else{size(row.received())}
    }else{size(row.total)};
    let fg=color("windowSubTextFg");
    ui.painter().text(pos2(left,bounds.top()+24.),Align2::LEFT_TOP,status,FontId::proportional(13.),fg);
    let date=ui.painter().text(pos2(left,bounds.top()+49.),Align2::LEFT_TOP,date(row.started),FontId::proportional(13.),fg);
    if divider{
        ui.painter().hline(left..=right,bounds.bottom()-1.,(1.,color("shadowFg")));
    }
    let pointer=hit.interact_pointer_pos().or_else(||hit.hover_pos());
    let on_date=linked&&pointer.is_some_and(|p|date.contains(p));
    let on_title=pointer.is_some_and(|p|title.contains(p));
    let on_file=on_title||pointer.is_some_and(|p|tile_rect.contains(p));
    if hit.hovered()&&(on_date||on_file||selecting){
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if !selecting&&(on_date||on_title){
            let line=if on_date{date}else{title};
            ui.painter().hline(line.x_range(),line.bottom()-2.,(1.,if on_date{fg}else{color("windowFg")}));
        }
    }
    let mut action=None;
    if hit.clicked(){
        if selecting||ui.input(|i|i.modifiers.command||i.modifiers.shift){
            action=Some(Choice::Select);
        }else if on_date{action=Some(Choice::Jump);}
        else if on_file||hit.has_focus()&&pointer.is_none(){
            action=Some(if row.active(){Choice::Cancel}else{Choice::Open});
        }
    }
    egui::Popup::context_menu(&hit).frame(history_menu::history_popup_frame()).style(history_menu::menu_style)
        .show(|ui|{
            let actions=choices(row.active(),linked,selecting,selected,
                if selected{can_forward_all}else{can_forward(app,row)});
            if let Some(clicked)=context_menu(ui,&actions,selected){action=Some(clicked);}
        });
    action
}

pub(super) fn rows(ui:&mut egui::Ui,app:&mut App,panel:&mut Panel,full_height:f32)->bool{
    if let Some(error)=&panel.error{
        appearance::divider_text(ui,error);
        if appearance::no_icon_settings_row(ui,"Повторить",None,true).clicked(){
            panel.error=None;
            panel.initialized=false;
        }
    }
    let visible=panel.rows.iter().enumerate().filter(|(_,r)|{
        if panel.query_words.is_empty(){return true;}
        let original=(r.account==app.account.id).then(||app.message(r.origin.chat,r.origin.message)).flatten()
            .and_then(|m|m.media.as_ref()).filter(|m|m.id==r.origin.media).and_then(|m|m.file_name.as_deref()).unwrap_or_default();
        found(&format!("{} {original}",r.name()),&panel.query_words)
    }).map(|(i,_)|i).collect::<Vec<_>>();
    if visible.is_empty(){
        if panel.initialized && panel.error.is_none(){empty(ui,full_height,!panel.query_words.is_empty());}
        else if !panel.initialized{ui.add_space(80.);}
        return false;
    }
    let all_allowed=!panel.selected.is_empty()&&panel.selected.iter().all(|k|panel.by_key(*k).is_some_and(|r|can_forward(app,r)));
    ui.add_space(6.);
    let mut chosen=None;
    for (n,&index) in visible.iter().enumerate(){
        let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),77.),Sense::hover());
        if ui.is_rect_visible(r)&&let Some(choice)=item(ui,app,panel,index,r,n+1<visible.len(),all_allowed){
            chosen=Some((index,choice));
        }
    }
    let Some((index,choice))=chosen else{return false;};
    let row=&panel.rows[index];
    let key=Key::of(row);
    match choice{
        Choice::Jump=>{jump(app,row);return true;}
        Choice::Open=>{
            if row.account==app.account.id&&let Some(message)=app.message(row.origin.chat,row.origin.message)
                &&media_view::openable(app,message)
                &&message.media.as_ref().is_some_and(|m|m.id==row.origin.media&&matches!(m.kind,
                    crate::model::MediaKind::Photo|crate::model::MediaKind::Video|crate::model::MediaKind::Gif)){
                media_view::open_history(app,row.origin.chat,row.origin.message);
                if app.media_viewer.is_some(){return false;}
            }
            let intent=Intent::for_path(&row.path,&app.settings.downloads);
            if intent.warning.is_some(){
                panel.dialog=Some(Dialog::Open{key,intent,remember:false});
            }else{
                panel.open(ui.ctx(),app,key,intent.action);
            }
        }
        Choice::Cancel=>row.cancel(),
        Choice::Reveal=>panel.open(ui.ctx(),app,key,opener::Action::Reveal),
        Choice::Delete if panel.selected.contains(&key)=>panel.confirm_selected(),
        Choice::Delete=>panel.confirm(vec![key],false),
        Choice::Clear=>{panel.back();}
        Choice::Select=>{
            let keys=visible.into_iter().map(|i|Key::of(&panel.rows[i])).collect::<Vec<_>>();
            panel.select(key,&keys,ui.input(|i|i.modifiers.shift));
        }
        Choice::Forward if panel.selected.contains(&key)=>panel.forward_selected(),
        Choice::Forward=>panel.dialog=Some(Dialog::Forward(vec![key])),
    }
    false
}
