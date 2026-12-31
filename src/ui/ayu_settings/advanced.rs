//! Desktop-only controls from Settings::Advanced. Unlike box checkboxes
//! the section entries use settingsCheckbox (42 high and 14pt label).
use super::*;
use crate::config::WindowTitlePreferences;

use crate::ui::appearance::check;

fn title(ui:&mut egui::Ui,p:&mut WindowTitlePreferences,multiple:bool){
    subsection_title(ui,"Название окна");
    if check(ui,"Показывать название чата",!p.hide_chat_name){p.hide_chat_name^=true;}
    if multiple && check(ui,"Показывать активный аккаунт",!p.hide_account_name){p.hide_account_name^=true;}
    if check(ui,"Счётчик непрочитанных сообщений",!p.hide_total_unread){p.hide_total_unread^=true;}
    #[cfg(windows)]
    if check(ui,"Системная рамка окна",p.native_frame){p.native_frame^=true;}
    section_divider(ui);
}

#[cfg(windows)]
fn integration(ui:&mut egui::Ui,app:&mut RAyugramApp, intro:bool){
    use crate::{desktop::links::Kind,telegram::settings_security::labels::tr};
    if !intro {subsection_title(ui,"Интеграция в систему");}
    let p=&mut app.settings.desktop;
    app.shell_links.refresh(p);
    if check(ui,"Показывать иконку в трее",p.mode.tray()) {
        p.mode=p.mode.with_tray(!p.mode.tray());
    }
    // SetupIntroIntegration and the full Advanced section order these differently.
    let monochrome = |ui: &mut egui::Ui, p: &mut crate::config::DesktopPreferences| {
        if p.mode.tray() && check(ui, "Использовать монохромную иконку", p.monochrome) {
            p.monochrome ^= true;
        }
    };
    if intro { monochrome(ui, p); }
    if check(ui,"Показывать иконку на панели задач",p.mode.taskbar()){
        p.mode=p.mode.with_taskbar(!p.mode.taskbar());
    }
    if !intro { monochrome(ui, p); }
    if !p.mode.tray() && check(ui,"При закрытии сворачивать на панель задач",p.close_to_taskbar) {
        p.close_to_taskbar^=true;
    }
    if !intro && check(ui,tr("lng_settings_auto_start","Запускать Telegram при запуске системы"),p.autostart){
        match app.shell_links.change(Kind::Startup,!p.autostart){
            Ok(())=>{
                p.autostart^=true;
                if !p.autostart{p.start_minimized=false;}
            }
            Err(_)=>{
                let error=if p.autostart{"Не удалось отключить автозапуск."}else{"Could not register for autostart."};
                app.status_notice=Some((error.to_owned(),std::time::Instant::now()));
            }
        }
    }
    if !intro && p.autostart {
        let locked=app.passcode.enabled();
        if check(ui,tr("lng_settings_start_min","Запускать в свёрнутом виде"),p.start_minimized&&!locked){
            if locked{app.shell_links.passcode_error=true;}
            else{p.start_minimized^=true;}
        }
    }
    if !intro && check(ui,tr("lng_settings_restore_windows","Восстанавливать последние окна"),p.restore_windows){
        p.restore_windows^=true;
    }
    if check(ui,tr("lng_settings_add_sendto","Добавить в меню \"Отправить...\""),p.send_to){
        match app.shell_links.change(Kind::SendTo,!p.send_to){
            Ok(())=>p.send_to^=true,
            Err(_)=>app.status_notice=Some(("Не удалось изменить меню «Отправить…».".into(),std::time::Instant::now())),
        }
    }
    if !intro {section_divider(ui);}
}

#[cfg(windows)]
pub(super) fn intro_window(ui:&mut egui::Ui,app:&mut RAyugramApp){
    let before=app.settings.desktop.clone();
    let previous=app.settings.window_title.native_frame;
    integration(ui,app,true);
    if check(ui,"Системная рамка окна",app.settings.window_title.native_frame){
        app.settings.window_title.native_frame^=true;
    }
    if before!=app.settings.desktop || previous!=app.settings.window_title.native_frame {
        app.settings_save_after=Some(std::time::Instant::now()+std::time::Duration::from_millis(500));
    }
}

#[cfg(windows)]
pub(super) fn overlay(root:&egui::Ui,app:&mut RAyugramApp){
    use crate::telegram::settings_security::labels::tr;
    if app.shell_links.passcode_error && crate::ui::settings_connection::view::inform(root,
        tr("lng_error_start_minimized_passcoded","Вы установили код-пароль, поэтому Telegram Desktop не может запускаться свёрнутым. Для запуска необходимо ввести код-пароль.")){
        app.shell_links.passcode_error=false;
    }
}

pub(super) fn section(ui:&mut egui::Ui,app:&mut RAyugramApp){
    let before=app.settings.desktop.clone();
    let title_before=app.settings.window_title.clone();
    title(ui,&mut app.settings.window_title,app.accounts.rows.len()>1);
    #[cfg(windows)]
    integration(ui,app,false);
    if before!=app.settings.desktop||title_before!=app.settings.window_title {
        app.settings_save_after=Some(std::time::Instant::now()+std::time::Duration::from_millis(500));
    }
    subsection_title(ui,"Производительность");
    if no_icon_settings_row(ui,crate::ui::power::MENU_TITLE,None,true).clicked(){
        app.open_settings(SettingsPage::Power);
    }
}
