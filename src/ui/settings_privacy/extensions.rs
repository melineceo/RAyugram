//! The exceptions section exists only after a warning has been remembered.
//! Both fields are a draft until Save, including the inverse IP preference.
use crate::{
    config::DownloadPreferences,
    telegram::settings_security::labels::tr,
    ui::{calls::join,theme::color,appearance},
};
use eframe::egui::{self,Align2,FontId,Sense,Vec2,vec2};
use std::time::{Instant,Duration};

pub(in crate::ui) fn title()->&'static str{tr("lng_settings_file_confirmations","Подтверждение открытия файлов")}
pub(in crate::ui) fn label()->&'static str{tr("lng_settings_edit_extensions","Список исключений")}
fn about()->&'static str{tr("lng_settings_edit_extensions_about","Файлы с указанными расширениями будут открываться без дополнительного подтверждения.")}
pub(in crate::ui) fn available(settings:&DownloadPreferences)->bool{
    !settings.no_warning_extensions.is_empty()||settings.skip_ip_warning
}

pub(super) struct Draft{
    text:String,
    warn:bool,
    focus:bool,
}
impl Draft{
    fn from_settings(settings:&DownloadPreferences)->Self{
        Self{text:settings.no_warning_extensions.iter().map(String::as_str).collect::<Vec<_>>().join(" "),
            warn:!settings.skip_ip_warning,focus:true}
    }
    fn save(&self,settings:&mut DownloadPreferences)->bool{
        let input=String::from_utf16_lossy(&self.text.encode_utf16().take(10240).collect::<Vec<_>>());
        let extensions=input.split(' ').filter(|ext|!ext.is_empty()).take(1024).map(String::from).collect();
        if settings.skip_ip_warning!=self.warn&&settings.no_warning_extensions==extensions{return false;}
        settings.no_warning_extensions=extensions;
        settings.skip_ip_warning=!self.warn;
        true
    }
}
pub(super) fn section(ui:&mut egui::Ui,settings:&DownloadPreferences,draft:&mut Option<Draft>){
    if !available(settings){return;}
    appearance::subsection_title(ui,title());
    if appearance::no_icon_settings_row(ui,label(),None,true).clicked(){
        *draft=Some(Draft::from_settings(settings));
    }
    ui.add_space(6.);
    appearance::divider_text(ui,about());
    ui.add_space(6.);
}

fn body(ui:&mut egui::Ui,draft:&mut Draft)->(bool,bool){
    ui.set_width(364.);
    ui.spacing_mut().item_spacing=Vec2::ZERO;
    let (r,_)=ui.allocate_exact_size(vec2(364.,48.),Sense::hover());
    join::heading(ui,r,title());
    let id=ui.scope_id().with("extensions");
    if std::mem::take(&mut draft.focus){ui.memory_mut(|m|m.request_focus(id));}
    let active=ui.memory(|m|m.has_focus(id));
    let (label_rect,_)=ui.allocate_exact_size(vec2(364.,18.),Sense::hover());
    let label_color=if active{"windowActiveTextFg"}else{"placeholderFg"};
    if active||!draft.text.is_empty(){
        ui.painter().text(label_rect.left_center()+vec2(24.,0.),Align2::LEFT_CENTER,label(),FontId::proportional(13.),color(label_color));
    }
    ui.horizontal(|ui|{
        ui.add_space(24.);
        egui::ScrollArea::vertical().id_salt("extensions-scroll").max_height(106.).auto_shrink([false,true]).show(ui,|ui|{
            ui.set_width(316.);
            ui.add(egui::TextEdit::multiline(&mut draft.text).id(id)
                .char_limit(10240).desired_rows(1).desired_width(316.)
                .hint_text(if active{""}else{label()}).text_color(color("windowFg"))
                .margin(egui::Margin::ZERO).frame(egui::Frame::NONE).font(FontId::proportional(14.)));
        });
    });
    let (r,_)=ui.allocate_exact_size(vec2(364.,22.),Sense::hover());
    ui.painter().hline((r.left()+24.)..=(r.right()-24.),r.top()+5.,
        (if active{2.}else{1.},color(if active{"activeLineFg"}else{"inputBorderFg"})));
    appearance::divider_text(ui,about());
    ui.add_space(6.);
    appearance::toggle_row(ui,tr("lng_settings_edit_ip_confirm","Предупреждать о раскрытии IP-адреса"),&mut draft.warn,true);
    ui.add_space(6.);
    appearance::divider_text(ui,tr("lng_settings_edit_ip_confirm_about","Запрашивать подтверждение при открытии файлов, которые могут раскрыть Ваш IP-адрес."));
    let (footer,_)=ui.allocate_exact_size(vec2(364.,54.),Sense::hover());
    join::footer(ui,footer,tr("lng_settings_save","Сохранить"),true)
}

pub(super) fn dialog(root:&egui::Ui,app:&mut super::RAyugramApp){
    let Some(mut draft)=app.privacy_overview.files.take()else{return;};
    let modal=join::dialog(root,"privacy-file-confirmations").show(root.ctx(),|ui|body(ui,&mut draft));
    let (save,cancel)=modal.inner;
    if cancel||modal.should_close(){return;}
    if !save{
        app.privacy_overview.files=Some(draft);
    }else if draft.save(&mut app.settings.downloads){
        app.settings_save_after=Some(Instant::now()+Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn cancel_is_inert_and_reset_hides_the_section(){
        let mut settings=DownloadPreferences::default();
        assert!(!available(&settings));
        settings.no_warning_extensions.insert("plugin".into());
        assert!(available(&settings));
        let mut draft=Draft::from_settings(&settings);
        draft.text.clear();
        draft.warn=false;
        drop(draft);
        assert!(!settings.skip_ip_warning);
        assert_eq!(settings.no_warning_extensions.len(),1);
        let mut draft=Draft::from_settings(&settings);
        assert!(!draft.save(&mut settings));
        draft.text.clear();
        draft.warn=false;
        assert!(draft.save(&mut settings));
        assert!(settings.skip_ip_warning&&available(&settings));
        draft.warn=true;
        assert!(draft.save(&mut settings));
        assert!(!available(&settings));
    }
    #[test]
    fn whitelist_is_sorted_deduplicated_and_bounded_like_desktop(){
        let mut settings=DownloadPreferences::default();
        let mut d=Draft::from_settings(&settings);
        d.text="z  apk z".into();
        d.save(&mut settings);
        assert_eq!(Draft::from_settings(&settings).text,"apk z");
        d.text=(0..1400).map(|i|format!("e{i} ")).collect();
        d.save(&mut settings);
        assert_eq!(settings.no_warning_extensions.len(),1024);
        d.text="x".repeat(20_000);
        d.save(&mut settings);
        assert_eq!(Draft::from_settings(&settings).text.len(),10240);
    }
}
