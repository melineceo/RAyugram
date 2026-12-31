use super::*;
use crate::ui::{channel_settings::{footer_button_style,modal_footer_button},controls};

fn wrapped(ui:&egui::Ui,text:&str,width:f32)->std::sync::Arc<egui::Galley>{
    let mut job=egui::text::LayoutJob::simple(text.to_owned(),FontId::proportional(14.),color("windowFg"),width);
    job.sections[0].format.line_height=Some(22.);
    ui.painter().layout_job(job)
}
fn remove(ui:&mut egui::Ui,count:usize,all:bool,cloud:bool)->(bool,bool){
    ui.set_width(320.);
    ui.spacing_mut().item_spacing=Vec2::ZERO;
    let mut text=if all{tr("lng_downloads_delete_sure_all","Удалить все файлы?").to_owned()}
        else if count==1{tr("lng_downloads_delete_sure_one","Удалить этот файл?").to_owned()}
        else{format!("Удалить {}?",files(count))};
    if cloud{
        text.push_str("\n\n");
        text.push_str(if !all&&count==1{
            tr("lng_downloads_delete_in_cloud_one","Файл будет удалён с диска, но останется доступен в облаке.")
        }else{
            tr("lng_downloads_delete_in_cloud","Файлы будут удалены с диска, но останутся доступны в облаке.")
        });
    }
    let galley=wrapped(ui,&text,272.);
    let (r,_)=ui.allocate_exact_size(vec2(320.,galley.size().y+92.),Sense::hover());
    ui.painter().galley(r.min+vec2(24.,20.),galley,color("windowFg"));
    let bar=Rect::from_min_max(r.left_bottom()-vec2(0.,54.),r.max);
    let (confirm,right)=footer_button_style(ui,bar,r.right()-10.,"Удалить",count>0,true);
    (confirm,modal_footer_button(ui,bar,right-6.,"Отмена",true).0)
}
fn warning(ui:&mut egui::Ui,intent:&Intent,remember:&mut bool)->(bool,bool){
    ui.set_width(320.);
    ui.spacing_mut().item_spacing=Vec2::ZERO;
    let (message,check,confirm)=match intent.warning {
        Some(Warning::Address)=>(
            tr("lng_launch_svg_warning","При открытии этого файла Ваш IP-адрес может стать известен его создателю. Продолжить?"),
            tr("lng_launch_exe_dont_ask","Больше не спрашивать"),
            tr("lng_launch_other_sure","Открыть")),
        Some(Warning::Executable)=>(
            tr("lng_launch_exe_warning","Этот файл имеет расширение {extension}\nОн может нанести вред Вашему компьютеру.\nВы уверены, что хотите запустить его?"),
            tr("lng_launch_dont_ask","Запомнить для этого типа файлов"),tr("lng_launch_exe_sure","Запустить")),
        Some(Warning::Unknown)=>(
            tr("lng_launch_other_warning","Этот файл имеет расширение {extension}.\nВы уверены, что хотите открыть его?"),
            tr("lng_launch_dont_ask","Запомнить для этого типа файлов"),tr("lng_launch_other_sure","Открыть")),
        None=>return(false,true),
    };
    let text=message.replace("{extension}",&format!(".{}",intent.extension));
    let galley=wrapped(ui,&text,272.);
    let (r,_)=ui.allocate_exact_size(vec2(320.,galley.size().y+36.),Sense::hover());
    ui.painter().galley(r.min+vec2(24.,20.),galley,color("windowFg"));
    let (r,_)=ui.allocate_exact_size(vec2(320.,42.),Sense::hover());
    let check_area=r.shrink2(vec2(24.,10.));
    let hit=ui.interact(check_area,ui.scope_id().with("remember-type"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.clicked(){*remember=!*remember;}
    hit.widget_info(||egui::WidgetInfo::selected(egui::Role::CheckBox,true,*remember,check));
    controls::check_with_id(ui,hit.id,Rect::from_min_size(check_area.min,Vec2::splat(22.)),*remember,hit.hovered());
    ui.painter().text(check_area.left_center()+vec2(34.,0.),Align2::LEFT_CENTER,check,FontId::proportional(13.),color("windowFg"));
    if *remember{
        appearance::divider_text(ui,tr("lng_launch_dont_ask_settings","Настроить доверенные типы файлов можно в разделе «Настройки» > «Конфиденциальность» > «Подтверждение открытия файлов»."));
    }
    let (footer,_)=ui.allocate_exact_size(vec2(320.,54.),Sense::hover());
    join::footer(ui,footer,confirm,true)
}

pub(super) fn show(root:&egui::Ui,app:&mut App,panel:&mut Panel){
    let Some(mut dialog)=panel.dialog.take()else{return;};
    match &mut dialog {
        Dialog::Remove{ids,all}=>{
            let cloud=ids.iter().all(|k|panel.by_key(*k).is_some_and(|r|r.origin.message>0 &&
                (r.account!=app.account.id||app.message(r.origin.chat,r.origin.message).is_some_and(|m|!m.local_deleted))));
            let modal=join::dialog(root,"downloads-remove-files").show(root.ctx(),|ui|remove(ui,ids.len(),*all,cloud));
            if modal.should_close()||modal.inner.1{return;}
            if modal.inner.0{
                panel.remove(root.ctx(),app,std::mem::take(ids));
                return;
            }
        }
        Dialog::Open{key,intent,remember}=>{
            if panel.by_key(*key).is_none_or(Row::active){return;}
            let modal=join::dialog(root,"downloads-open-file").show(root.ctx(),|ui|warning(ui,intent,remember));
            if modal.should_close()||modal.inner.1{return;}
            if modal.inner.0{
                if *remember{
                    intent.remember(&mut app.settings.downloads);
                    app.settings_save_after=Some(Instant::now()+Duration::from_millis(500));
                }
                panel.open(root.ctx(),app,*key,intent.action);
                return;
            }
        }
        Dialog::Forward(keys)=>{
            let rows=keys.iter().filter_map(|k|panel.by_key(*k)).collect::<Vec<_>>();
            if !rows.is_empty()&&rows.len()==keys.len()&&rows.iter().all(|row|can_forward(app,row)){
                crate::ui::forwarding::from_downloads(app,&rows);
            }
            return;
        }
    }
    panel.dialog=Some(dialog);
}
