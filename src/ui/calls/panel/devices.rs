//! calls/ui/calls_device_menu.cpp, callDeviceSelectionMenu and callCornerButton.
use super::*;
use crate::ui::settings_media::Preferences;
use crate::telegram::calls::Devices;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind { Camera, Output, Input }

fn section(
    ui:&mut egui::Ui,
    kind:Kind,
    title:&str,
    names:impl ExactSizeIterator<Item=impl AsRef<str>>,
    selected:Option<usize>,
)->Option<Option<usize>>{
    let mut chosen=None;
    let (heading,_)=ui.allocate_exact_size(vec2(ui.available_width(),33.),Sense::hover());
    label(ui,heading.left_center()+vec2(17.,0.),Align2::LEFT_CENTER,title,semibold(13.),color("groupCallActiveFg"),heading.width()-34.);
    let height=if names.len()>2 {3.5*22.}else{37.*(names.len()+1) as f32};
    let scroll=egui::ScrollArea::vertical().id_salt(("call-audio",kind)).auto_shrink([false,true]).max_height(height)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui,|ui|{
            let mut row=|id:Option<usize>,title:&str|{
                let (r,res)=ui.allocate_exact_size(vec2(ui.available_width(),37.),Sense::click());
                if !ui.is_rect_visible(r){return;}
                let active=selected==id;
                res.widget_info(||egui::WidgetInfo::selected(egui::Role::RadioButton,true,active,title));
                let res=res.on_hover_cursor(egui::CursorIcon::PointingHand);
                let center=r.left_center()+vec2(28.,0.);
                if res.hovered(){
                    ui.painter().circle_filled(center,18.,color("groupCallMembersBgRipple"));
                }
                let tint=color(if active{"groupCallActiveFg"}else{"groupCallMemberNotJoinedStatus"});
                ui.painter().circle_stroke(center,10.,(2.,tint));
                if active{ui.painter().circle_filled(center,6.,tint);}
                label(ui,r.left_center()+vec2(51.,0.),Align2::LEFT_CENTER,title,
                    FontId::proportional(13.),color("groupCallMembersFg"),r.width()-68.);
                if !active && res.clicked(){chosen=Some(id);}
            };
            row(None,tr("lng_settings_call_device_default","По умолчанию"));
            for (index,name) in names.enumerate(){row(Some(index),name.as_ref());}
        });
    crate::ui::scroll::overlay(ui,&scroll,crate::ui::scroll::Kind::Dialogs);
    chosen
}

fn menu(ui:&mut egui::Ui,devices:&Devices,prefs:&mut Preferences,camera:bool)->bool{
    ui.set_width(240.);
    ui.spacing_mut().item_spacing=Vec2::ZERO;
    ui.add_space(3.);
    let mut changed=false;
    if camera {
        let current=prefs.camera.as_ref().and_then(|v|devices.cameras.iter().position(|(id,_)|id.eq_ignore_ascii_case(v)));
        if let Some(choice)=section(ui,Kind::Camera,tr("lng_settings_call_camera","Камера"),
            devices.cameras.iter().map(|(_,name)|name),current){
            prefs.camera=choice.map(|i|devices.cameras[i].0.clone());
            changed=true;
        }
    }else{
        let current=prefs.call_devices();
        for (kind,title,items,value) in [
            (Kind::Output,tr("lng_settings_call_section_output","Колонки и наушники"),&devices.outputs,&current.output),
            (Kind::Input,tr("lng_settings_call_section_input","Микрофон"),&devices.inputs,&current.input),
        ]{
            if kind==Kind::Input{
                let (divider,_)=ui.allocate_exact_size(vec2(ui.available_width(),9.),Sense::hover());
                ui.painter().hline(divider.x_range(),divider.center().y,(1.,color("groupCallMenuBgOver")));
            }
            let selected=value.as_ref().and_then(|d|items.iter().position(|entry|entry==d));
            if let Some(choice)=section(ui,kind,title,items.iter().map(|d|&d.name),selected){
                prefs.set_call_device(kind==Kind::Input,choice.map(|n|items[n].clone()),true);
                changed=true;
            }
        }
    }
    ui.add_space(8.);
    changed
}

pub(super) fn corner(ui:&egui::Ui,app:&mut RAyugramApp,view:&View,at:Pos2,camera:bool,active:bool) {
    let center=at+vec2(16.,-20.);
    let rect=Rect::from_center_size(center,Vec2::splat(20.));
    let response=ui.interact(rect,ui.scope_id().with(("devices",camera)),Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let title=if camera{tr("lng_settings_call_camera","Камера")}else{tr("lng_settings_call_section_output","Колонки и наушники")};
    response.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,true,title));
    ui.painter().circle_filled(center,12.,color("callBgOpaque"));
    ui.painter().circle_filled(center,10.,color(if active{"callIconBgActive"}else{"callIconBg"}));
    if response.hovered(){ui.painter().circle_filled(center,10.,Color32::from_white_alpha(22));}
    icon!(ui,center,Vec2::splat(16.),"calls/mini_calls_arrow",color(if active{"callIconFgActive"}else{"callIconFg"}));
    let popup=egui::Popup::menu(&response)
        .align(egui::RectAlign::TOP_START).at_position(rect.min-vec2(120.,0.))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .frame(egui::Frame::new().fill(color("groupCallMenuBg")).corner_radius(6.));
    popup.show(|ui|{
        let now=Instant::now();
        let refresh=response.id.with("refresh");
        if response.clicked() || ui.data(|d| d.get_temp::<Instant>(refresh).is_none_or(|t|now.duration_since(t)>=Duration::from_secs(2))){
            ui.data_mut(|d|d.insert_temp(refresh,now));
            send(app,view,Control::RefreshDevices);
        }
        if menu(ui,&view.devices,&mut app.settings.audio,camera){
            app.send(Command::Call(Action::Devices(app.settings.audio.clone())));
            app.settings_save_after=Some(now+Duration::from_millis(400));
        }
    });
}
