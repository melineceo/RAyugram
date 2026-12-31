//! boxes/ringtones_box.cpp. Picking a radio button previews the sound.
//! Upload and remove edit the cloud library, Save commits the chosen tone.
use super::{State,RAyugramApp as App,Command,Change,Tone,ExtraAction,controls,dialogs::Target,notifications,tones::Request,tr};
use crate::ui::{
    appearance::{self,source_texture},assets::{MenuIcon,paint_icon},calls::join,
    chats::menu_row,history_menu,scroll,theme::color,
};
use eframe::egui::{self,vec2,Rect,Vec2,FontId,Sense};

pub(super) struct Editor{
    target:Target,
    selected:Tone,
    slider:bool,
    initial:bool,
    volume:u8,
    staged_volume:bool,
    uploading:bool,
    pub(super) error:Option<String>,
}
impl Editor{
    pub fn updated(&mut self,uploaded:Option<i64>,rows:&[(i64,String)]){
        if std::mem::take(&mut self.uploading) && let Some(id)=uploaded{self.selected=Tone::Ringtone(id);}
        if let Tone::Ringtone(id)=self.selected && !rows.iter().any(|(k,_)|*k==id){
            self.selected=Tone::Default;
        }
    }
}

pub(super) fn open(app:&App,state:&mut State,target:Target,selected:Tone,slider:bool){
    state.tone=Some(Editor{
        target,selected,slider,initial:true,
        volume:notifications::level(&app.settings.notifications,app.account.id,target.category,target.peer),
        staged_volume:false,uploading:false,error:None,
    });
    if !state.tones.pending && !state.tone_writing{state.request(app,ExtraAction::Tones);}
}
fn row(ui:&mut egui::Ui,label:&str,selected:bool,upload:bool)->egui::Response{
    let (r,response)=ui.allocate_exact_size(vec2(ui.available_width(),38.),Sense::click());
    let response=response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let center=r.left_center()+vec2(35.,0.);
    let active=color("windowBgActive");
    if upload{
        if response.hovered(){ui.painter().rect_filled(r,0.,color("windowBgOver"));}
        ui.painter().circle_filled(center,10.,active);
        let plus=source_texture(ui,include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/settings/add@2x.png"));
        paint_icon(ui.painter(),&plus,Rect::from_center_size(center,Vec2::splat(14.)),color("windowFgActive"));
    }else{
        if response.hovered(){ui.painter().circle_filled(center,17.,color("windowBgOver"));}
        crate::ui::settings_connection::view::draw_radio(ui, &response, center, selected,ui.is_enabled());
        response.widget_info(||egui::WidgetInfo::selected(egui::Role::RadioButton,true,selected,label));
    }
    appearance::paint_left_elided(ui,r,label,FontId::proportional(13.),color(if upload{"windowActiveTextFg"}else{"windowFg"}),r.left()+56.,r.right()-17.);
    response
}
pub(super) fn show(root:&egui::Ui,app:&mut App,state:&mut State){
    let Some(mut panel)=state.tone.take()else{return};
    let mut saved=false;
    let mut cancel=false;
    let mut play=false;
    let mut request=None;
    let mut retry=false;
    let busy=state.tone_writing;
    if state.tones.needs_load()&&!busy{state.request(app,ExtraAction::Tones);}
    if let Some(rows)=&state.tones.values && !busy && !state.tones.pending{
        panel.updated(None,rows);
    }
    let modal=join::dialog(root,"ringtones-box").show(root.ctx(),|ui|{
        ui.set_width(364.);
        ui.spacing_mut().item_spacing=Vec2::ZERO;
        let (heading,_)=ui.allocate_exact_size(vec2(364.,48.),Sense::hover());
        join::heading(ui,heading,tr("lng_ringtones_box_title","Звук уведомлений"));
        let scroll=scroll::vertical(ui,"saved-tones",false).max_height((root.max_rect().height()-124.).max(76.)).auto_shrink([false,true])
            .show(ui,|ui|{
                ui.set_width(364.);
                appearance::subsection_title(ui,tr("lng_ringtones_box_cloud_subtitle","Выберите звук"));
                ui.add_enabled_ui(!busy,|ui|{
                    let preferred=[
                        (Tone::Default,tr("lng_ringtones_box_default","По умолчанию")),
                        (Tone::None,tr("lng_ringtones_box_no_sound","Без звука")),
                    ];
                    for (choice,label) in preferred.into_iter().chain(state.tones.values.iter().flatten().map(|(id,s)|(Tone::Ringtone(*id),s.as_str()))) {
                        let response=row(ui,label,panel.selected==choice,false);
                        if response.clicked(){panel.selected=choice;play=true;}
                        if let Tone::Ringtone(id)=choice{
                            egui::Popup::context_menu(&response).at_position(super::dialogs::menu_anchor(&response,response.secondary_clicked())).frame(history_menu::history_popup_frame()).show(|ui|{
                                ui.set_width(156.);
                                ui.spacing_mut().item_spacing=Vec2::ZERO;
                                if menu_row(ui,app.assets.menu.get(&MenuIcon::Delete),"Удалить",color("windowFg")).clicked(){
                                    request=Some(Request::Remove(id));
                                    ui.close();
                                }
                            });
                        }
                    }
                    retry=state.tones.retry(ui);
                    if row(ui,tr("lng_ringtones_box_upload_button","Загрузить звук"),false,true).clicked() && !cfg!(test)
                        && let Some(file)=rfd::FileDialog::new().set_title(tr("lng_ringtones_box_upload_choose","Выбрать звук")).add_filter("Audio files",&["mp3"]).pick_file(){
                        request=Some(Request::Upload(file));
                        panel.uploading=true;
                    }
                    if panel.slider {
                        // A fresh dialog starts at its saved value, even after
                        // cancelling the previous one with sound switched off.
                        if controls::volume_slider(ui,tr("lng_ringtones_box_volume","Громкость"),&mut panel.volume,app.settings.notifications.sound && panel.selected!=Tone::None,std::mem::take(&mut panel.initial)){
                            panel.staged_volume=true;
                            play=true;
                        }
                    }
                    ui.add_space(7.);
                });
                appearance::divider_text(ui,tr("lng_ringtones_box_about","Вы можете добавить сюда звук из любого короткого MP3-файла или голосового сообщения в чате: нажмите на него правой кнопкой мыши и выберите «Сохранить звук»."));
                ui.add_space(7.);
                if busy{ui.spinner();}
                if let Some(error)=&panel.error{
                    ui.horizontal_wrapped(|ui|{
                        ui.add_space(22.);
                        ui.colored_label(color("attentionButtonFg"),error);
                    });
                }
            });
        scroll::overlay(ui,&scroll,scroll::Kind::Dialogs);
        let (r,_)=ui.allocate_exact_size(vec2(364.,54.),Sense::hover());
        (saved,cancel)=join::footer(ui,r,"Сохранить",!busy && request.is_none() && !state.tones.pending);
    });
    if let Some(request)=request{
        panel.error=None;
        state.tone_writing=true;
        app.send(Command::Tone{account:app.account.id,generation:app.auth_generation,request});
    }else if retry{
        state.request(app,ExtraAction::Tones);
    }
    if saved{
        if panel.staged_volume{panel.target.set_volume(app,panel.volume);}
        panel.target.set(app,state,Change::Tone(panel.selected));
    }
    if saved||cancel||modal.should_close(){
        app.alerts.cancel_preview();
    }else{
        if play{panel.error=None;notifications::play(app,panel.selected,panel.volume,true);}
        state.tone=Some(panel);
    }
}
