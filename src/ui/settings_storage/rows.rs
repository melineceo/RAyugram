use super::*;
use crate::ui::{controls,paint_icon,power::interface_duration};

pub(super) fn about(ui:&mut egui::Ui,text:&str){
    let mut job=egui::text::LayoutJob::simple(text.to_owned(),FontId::proportional(13.),color("windowSubTextFg"),ui.available_width()-56.);
    job.sections[0].format.line_height=Some(18.);
    let galley=ui.painter().layout_job(job);
    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),galley.size().y.ceil()+21.),Sense::hover());
    ui.painter().galley(r.min+vec2(28.,9.),galley,color("windowSubTextFg"));
}
fn percent(bytes:u64,capacity:u64)->String{
    if bytes==0||capacity==0{return "0%".into();}
    let part=bytes as f64/capacity as f64;
    if part<0.001{"<0.1%".into()}else if part<0.005{"<1%".into()}else{format!("{}%",(100.*part).round())}
}
pub(super) fn storage_size(value:u64)->String{
    if value<GB{return size(value);}
    let x=u128::from(value)*10/u128::from(GB);
    format!("{}.{} GB",x/10,x%10)
}

pub(super) fn tooltip(ui:&egui::Ui,id:&'static str,anchor:Pos2,lines:&[(String,String)]){
    if !ui.clip_rect().contains(anchor){return;}
    let painter=ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip,egui::Id::unique(id)));
    let fg=color("toastFg");
    let items:Vec<_>=lines.iter().map(|(pre,key)|{
        let a=painter.layout_no_wrap(pre.clone(),FontId::proportional(13.),fg);
        let b=painter.layout_no_wrap(key.clone(),semibold(13.),fg);
        (a,b)
    }).collect();
    let width=items.iter().map(|(a,b)|a.size().x+b.size().x).fold(0.,f32::max)+24.;
    let height=18.*lines.len() as f32+14.;
    let below=anchor.y-height-8.<ui.clip_rect().top();
    let sign=if below{1.}else{-1.};
    let body=Rect::from_center_size(anchor+vec2(0.,(8.+height*0.5)*sign),vec2(width,height));
    let point=anchor+vec2(0.,sign*9.);
    painter.rect_filled(body,6.,color("toastBg"));
    painter.add(egui::Shape::convex_polygon(vec![anchor,point+vec2(-7.,0.),point+vec2(7.,0.)],color("toastBg"),egui::Stroke::NONE));
    for (i,(a,b)) in items.into_iter().enumerate(){
        let pos=body.min+vec2(12.,7.+18.*i as f32);
        let width=a.size().x;
        painter.galley(pos,a,fg);
        painter.galley(pos+vec2(width,0.),b,fg);
    }
}

pub(super) fn usage(ui:&mut egui::Ui,data:&Snapshot){
    let Some((total,free))=data.disk.filter(|(n,_)|*n>0)else{return;};
    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),48.),Sense::hover());
    let top=r.center_top();
    let own=data.total();
    let title=tr("lng_local_storage_device_usage","Telegram занимает {percent} места на устройстве.").replace("{percent}",&percent(own,total));
    ui.painter().text(top+vec2(0.,11.),Align2::CENTER_CENTER,title,FontId::proportional(13.),color("windowSubTextFg"));
    let bar=Rect::from_center_size(top+vec2(0.,31.),vec2(174.,4.));
    ui.painter().rect_filled(bar,2.,color("windowBgRipple"));
    let used=total-free;
    for (amount,fg) in [(used,"scrollBg"),(own,"activeButtonBg")]{
        let width=bar.width()*(amount as f32/total as f32).min(1.);
        let clip=Rect::from_min_size(bar.min,vec2(width,bar.height()));
        if width>0.{ui.painter().with_clip_rect(clip).rect_filled(bar,2.,color(fg));}
    }
    if ui.interact(bar.expand(6.),ui.scope_id().with("disk-usage"),Sense::hover()).hovered(){
        let values=[
            (tr("lng_local_storage_device_telegram","Кэш Telegram"),own),
            (tr("lng_local_storage_device_other","Другие данные"),used.saturating_sub(own)),
            (tr("lng_local_storage_device_free","Свободно"),free),
            (tr("lng_local_storage_device_total","Всего"),total),
        ];
        tooltip(ui,"device-storage-tooltip",bar.center_top(),&values.map(|(title,n)|(format!("{title}: "),storage_size(n))));
    }
}

fn toggle(selection:&mut Selection, sizes:[u64;CATEGORIES],index:usize)->bool{
    if selection[index] && !sizes.iter().enumerate().any(|(i,n)|i!=index&&selection[i]&&*n>0){return false;}
    selection[index]=!selection[index];
    true
}

fn card(ui:&mut egui::Ui,height:f32)->Rect{
    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),height),Sense::hover());
    let r=r.shrink2(vec2(12.,0.));
    ui.painter().rect_filled(r,6.,color("windowBg"));
    r
}

pub(super) fn categories(ui:&mut egui::Ui,state:&mut Device,data:&Snapshot)->bool{
    let shown=data.usage.iter().filter(|v|v.bytes>0).count();
    let r=card(ui,44.*shown as f32+59.);
    let mut y=r.top();
    let sizes=data.sizes(ALL);
    let mut percent=chart::percentages(data.sizes(state.selection));
    for (i,&bytes) in sizes.iter().enumerate(){
        if bytes==0{continue;}
        let row=Rect::from_min_size(pos2(r.left(),y),vec2(r.width(),44.));
        y+=44.;
        let hit=ui.interact(row,ui.scope_id().with(("storage-category",i)),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if hit.clicked(){
            if toggle(&mut state.selection,sizes,i){
                percent=chart::percentages(data.sizes(state.selection));
                state.chart.hide();
            }else{
                state.shake=Some((i,Instant::now()));
            }
        }
        let checked=state.selection[i];
        hit.widget_info(||egui::WidgetInfo::selected(egui::Role::CheckBox,ui.is_enabled(),checked,name(i)));
        if !ui.is_rect_visible(row){continue;}
        if hit.is_pointer_button_down_on(){ui.painter().rect_filled(row,6.,color("windowBgRipple"));}
        let mut center=row.left_center()+vec2(32.,0.);
        if let Some((index,time))=state.shake && i==index{
            let p=time.elapsed().as_secs_f32()/0.35;
            if p<1. && crate::ui::power::effective(ui.ctx()).interface{
                center.x+=4.*(p*std::f32::consts::TAU*3.).sin()*(1.-p);
                ui.ctx().request_repaint();
            }else{state.shake=None;}
        }
        let active=ui.ctx().animate_bool_with_time(hit.id.with("active"),checked,interface_duration(ui.ctx(),0.12));
        let tint=color("checkboxFg").lerp_to_gamma(ink(i),active);
        ui.painter().circle(center,9.,tint.gamma_multiply(active),(2.,tint));
        if active>0.{
            paint_icon(ui.painter(),&controls::check_icon(ui),Rect::from_center_size(center,vec2(14.,10.)),color("overviewCheckFgActive").gamma_multiply(active));
        }
        let right=ui.painter().text(row.right_center()-vec2(20.,0.),Align2::RIGHT_CENTER,size(bytes),FontId::proportional(13.),color("windowActiveTextFg"));
        let label=row.left_center()+vec2(56.,0.);
        let fg=color("windowBoldFg");
        let value=if percent[i]>0{format!("{}%",percent[i])}else{String::new()};
        let part=ui.painter().layout_no_wrap(value,semibold(13.),ink(i));
        let label_text=crate::ui::chats::ellipsize(ui,name(i),FontId::proportional(13.),right.left()-label.x-16.-part.size().x);
        let title=ui.painter().text(label,Align2::LEFT_CENTER,label_text,FontId::proportional(13.),fg);
        ui.painter().galley(title.right_center()+vec2(8.,-part.size().y/2.),part,ink(i));
    }
    let button=Rect::from_min_size(pos2(r.left()+12.,y+6.),vec2(r.width()-24.,38.));
    let amount=data.sizes(state.selection).into_iter().sum::<u64>();
    let enabled=amount>0&&state.clearing.is_none();
    let label=if state.selection==ALL{tr("lng_local_storage_clear","Очистить всё")}else{tr("lng_local_storage_clear_selected","Очистить выбранное")};
    let hit=ui.interact(button,ui.scope_id().with("clear-cache"),if enabled{Sense::click()}else{Sense::hover()});
    hit.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,enabled,label));
    let bg=if !enabled{color("windowBgRipple")}else if hit.is_pointer_button_down_on(){color("activeButtonBgRipple")}else{color("activeButtonBg")};
    ui.painter().rect_filled(button,19.,bg);
    let fg=if enabled{color("activeButtonFg")}else{color("windowSubTextFg")};
    let left=ui.painter().layout_no_wrap(label.to_owned(),semibold(13.),fg);
    let right=ui.painter().layout_no_wrap(size(amount),semibold(13.),fg.gamma_multiply(0.6));
    let origin=button.center()-vec2((left.size().x+7.+right.size().x)/2.,left.size().y/2.);
    let offset=left.size().x+7.;
    ui.painter().galley(origin,left,fg);
    ui.painter().galley(origin+vec2(offset,0.),right,fg);
    enabled && hit.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn quota(n:u64)->String{
    if n>=GB{format!("{} GB",n/GB)}else{format!("{} MB",n/MB)}
}
fn retention(time:u8)->String{
    match time {
        0=>"1 неделя".to_owned(),
        1..=2=>format!("{} недели",time+1),
        3=>"1 месяц".to_owned(),
        4..=6=>format!("{} месяца",time-2),
        7..=14=>format!("{} месяцев",time-2),
        _=>tr("lng_local_storage_limit_never","Никогда").to_owned()
    }
}

pub(super) fn limits(ui:&mut egui::Ui,limits:&mut Limits)->bool{
    let r=card(ui,239.);
    let x=r.left()+22.;
    let edge=r.right()-20.;
    ui.painter().text(pos2(x,r.top()+23.),Align2::LEFT_CENTER,tr("lng_local_storage_manage_title","Ограничения"),semibold(13.),color("windowActiveTextFg"));
    let titles=[
        tr("lng_local_storage_size_limit_title","Общее ограничение по размеру"),
        tr("lng_local_storage_media_limit_title","Ограничение по размеру медиа"),
        tr("lng_local_storage_time_limit_title","Удаление файлов из кэша спустя")];
    let mut held=false;
    // MediaSlider accepts the primary button. A secondary press must never
    // silently shrink the quota and trigger eviction.
    let secondary=ui.input(|i|i.pointer.secondary_down() || i.pointer.secondary_clicked()||i.pointer.button_down(egui::PointerButton::Middle));
    for (i,current) in [limits.total,limits.media,limits.time].into_iter().enumerate(){
        let y=r.top()+87.+i as f32*64.;
        let rect=Rect::from_min_size(pos2(x,y-7.5),vec2(edge-x,15.));
        let mut value=current as u16;
        let mut sub=ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt(("device-quota",i)));
        let response=controls::settings_slider(&mut sub,ui.scope_id().with(("storage-slider",i)),&mut value,0..=if i==2{15}else{17},true);
        if !secondary && response.changed(){
            match i{0=>limits.change_total(value as u8),1=>limits.change_media(value as u8),_=>limits.time=value as u8}
        }
        held|=response.dragged_by(egui::PointerButton::Primary);
    }
    let values=[quota(limits.total_bytes()),quota(limits.media_bytes()),retention(limits.time)];
    for (i,text) in titles.into_iter().enumerate(){
        let y=r.top()+61.+i as f32*64.;
        let right=ui.painter().text(pos2(edge,y),Align2::RIGHT_CENTER,&values[i],FontId::proportional(13.),color("windowActiveTextFg"));
        let label=crate::ui::chats::ellipsize(ui,text,FontId::proportional(13.),right.left()-x-6.);
        ui.painter().text(pos2(x,y),Align2::LEFT_CENTER,label,FontId::proportional(13.),color("windowFg"));
    }
    held
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn device_usage_has_sub_one_percent_and_cache_size_truncation(){
        assert_eq!([percent(0,90),percent(1,2000),percent(4,1000),percent(5,1000)],["0%","<0.1%","<1%","1%"]);
        assert_eq!(size(1023),"1023 B");
        assert_eq!(size(MB-1),"1023.9 KB");
        assert_eq!(size(GB),"1024.0 MB");
        assert_eq!(storage_size(GB),"1.0 GB");
        assert_eq!(retention(3),"1 месяц");
        assert_eq!(retention(14),"12 месяцев");
    }
    #[test]
    fn cannot_uncheck_last_nonempty_category(){
        let mut selected=ALL;
        let sizes=[0,90,0,0,0,1];
        assert!(toggle(&mut selected,sizes,1));
        assert!(!toggle(&mut selected,sizes,5));
        assert_eq!(selected,[true,false,true,true,true,true]);
        assert!(toggle(&mut selected,sizes,1));
        assert!(toggle(&mut selected,sizes,5));
    }
}
