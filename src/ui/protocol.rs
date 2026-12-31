//! One dispatcher for message entities and shell launches. A URL received
//! from the Windows handler must never be returned to that same handler.
use super::{SettingsPage,rich_text,profile_badges};
use crate::{app::RAyugramApp as App,ayu::links::{parse_ayu_link,AyuLink},
    telegram::directory::{PeerTarget,Destination}};
use grammers_session::types::PeerId;

fn action(raw:&str)->Option<&str>{
    let (scheme,right)=raw.split_once("://")?;
    let host=right.split(['?','/','#']).next()?;
    if scheme.eq_ignore_ascii_case("tonsite"){return Some("tonsite")}
    if scheme.eq_ignore_ascii_case("tg"){return Some(host)}
    if (scheme.eq_ignore_ascii_case("https")||scheme.eq_ignore_ascii_case("http"))
        && matches!(host.to_ascii_lowercase().trim_start_matches("www."),"t.me"|"telegram.me"|"telegram.dog"){
        let path=right.split_once('/')?.1.split(['?','#']).next()?.trim_end_matches('/');
        if matches!(path.to_ascii_lowercase().as_str(),"proxy"|"webproxy"|"socks"){return Some(path)}
    }
    None
}
pub(super) fn handles(raw:&str)->bool{action(raw).is_some()}

fn chat_peer(app:&App,id:i64)->Option<i64>{
    if !(1..=3_000_000_000_000).contains(&id){return None}
    let channel=PeerId::channel(id).and_then(PeerId::bot_api_dialog_id);
    let group=PeerId::chat(id).and_then(PeerId::bot_api_dialog_id);
    let known=|pid:&i64|app.chats.iter().chain(&app.archived_chats).any(|c|c.id==*pid);
    channel.filter(known).or_else(||group.filter(known)).or(channel)
}

pub(crate) fn open_protocol(app:&mut App,raw:&str){
    if raw.len()>8192||raw.chars().any(|c|c.is_control()||c.is_whitespace())||raw.contains(['"','\\']){
        return;
    }
    let Some(command)=action(raw) else{return};
    if let Some(link)=rich_text::internal(raw){
        link.open(app);
        return;
    }
    match parse_ayu_link(raw){
        Some(AyuLink::Chat{id})=>{
            if let Some(peer)=chat_peer(app,id){
                app.open_peer_link(PeerTarget::Id(peer),Destination::Chat);
                return;
            }
        }
        Some(AyuLink::Support)=>{profile_badges::show_support(app);return;}
        _=>{}
    }
    if raw.eq_ignore_ascii_case("tg://settings")||raw.eq_ignore_ascii_case("tg://settings/"){
        app.open_settings(SettingsPage::Main);
        return;
    }
    match command.to_ascii_lowercase().as_str(){
        "socks"|"proxy"|"webproxy"=>{
            super::settings_connection::offer(app,raw);
            return;
        }
        #[cfg(windows)]
        "tonsite" if app.tonsite.open(raw)=>return,
        _=>()
    }
    app.status_notice=Some((crate::telegram::settings_security::labels::tr("lng_iv_not_supported",
        "Некорректная ссылка.").to_owned(),std::time::Instant::now()));
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::app::test_dialog;
    use eframe::egui;
    #[test]
    fn chat_links_never_resolve_as_users_even_on_id_collision(){
        let mut app=App::isolated(&egui::Context::default());
        app.chats.extend([test_dialog(42),test_dialog(-42)]);
        let channel=PeerId::channel(42).unwrap().bot_api_dialog_id().unwrap();
        assert_eq!(chat_peer(&app,42),Some(-42));
        open_protocol(&mut app,"tg://chat?id=42");
        assert_eq!(app.selected_chat,Some(-42));
        app.archived_chats.push(test_dialog(channel));
        assert_eq!(chat_peer(&app,42),Some(channel));
        assert_eq!(chat_peer(&app,i64::MAX),None);
    }
    #[test]
    fn settings_deep_links_navigate_but_never_invoke_a_setting(){
        let mut app=App::isolated(&egui::Context::default());
        let before=serde_json::to_string(&app.ayu).unwrap();
        for (url,page) in [("tg://settings",SettingsPage::Main),
            ("tg://settings/calls",SettingsPage::AudioVideo),
            ("tg://settings/advanced?highlight=advanced/sendto",SettingsPage::Advanced),
            ("tg://ayu/preferences",SettingsPage::Ayu),
            ("tg://ayusettings?s=registerUrlScheme",SettingsPage::AyuOther),
            ("tg://ayusettings?s=resetSettings",SettingsPage::AyuOther),
            ("tg://ayusettings?s=crashlytics",SettingsPage::AyuOther)]{
            open_protocol(&mut app,url);
            assert!(app.show_settings);
            assert_eq!(app.settings_page,page,"{url}");
        }
        assert_eq!(before,serde_json::to_string(&app.ayu).unwrap());
        assert!(app.suggestion.result.is_none());
        assert!(app.sending.is_empty());
    }
    #[test]
    fn invalid_activations_do_not_escape_to_shell_or_reuse_previous_tokens(){
        let mut app=App::isolated(&egui::Context::default());
        for url in ["file://local/thing","tg://settings\\","tg://unknown?val=tg://settings","tg://user?id=-1",
            "https://t.me.evil/proxy","TG://chat?id=0","tg://login?token=not-for-this-client"]{
            open_protocol(&mut app,url);
            assert!(!app.show_settings&&app.selected_chat.is_none()&&app.connection_ui.is_none());
            assert!(app.extras.confirm_url.is_none());
        }
    }
}
