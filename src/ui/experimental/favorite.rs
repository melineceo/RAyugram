//! window_filters_favorite.cpp. The shortcut belongs to this installation,
//! not to the account's synchronised Telegram filter list.
use super::*;
use crate::ui::{calls::join,channel_tools::resource,paint_icon,protocol,rich_text,sidebar};
use crate::config::FolderTabMode;
use crate::ui::settings_privacy::security::form::{profile_field,take_focus};

#[derive(Clone,Default)]
struct Edit{ owner:(i64,u64), value:String,focus:bool,invalid:bool }
fn edit_id()->Id{Id::unique("edit-favorite-link-data")}
pub(super) fn begin(app:&App){
    let edit=Edit{owner:(app.account.id,app.auth_generation),
        value:app.settings.experimental.favorite_link.clone(),focus:true,invalid:false};
    app.context.data_mut(|d|d.insert_temp(edit_id(),edit));
    app.context.request_repaint();
}

fn canonical(link:&str)->Option<String>{
    if link.is_empty()||link.len()>8192||link.chars().any(|c|c.is_whitespace()||c.is_control()||matches!(c,'"'|'\\')){return None;}
    let absolute=if link.contains("://"){link.to_string()}else{format!("https://{link}")};
    let url=reqwest::Url::parse(&absolute).ok()?;
    if url.username()!=""||url.password().is_some()||url.port().is_some(){return None;}
    let host=url.host_str()?;
    if url.scheme()=="tg"{
        if !host.chars().all(|c|c.is_ascii_alphanumeric()||c=='_'){return None;}
        return Some(format!("tg://{}{}",host.to_ascii_lowercase(),absolute.get(5+host.len()..)?));
    }
    if matches!(url.scheme(),"https"|"http") && matches!(host.trim_start_matches("www."),"t.me"|"telegram.me"|"telegram.dog") &&
        !url.path().trim_matches('/').is_empty() {
        Some(url.into())
    }else{None}
}
pub(super) fn valid(link:&str)->bool{canonical(link).is_some()}

pub(in crate::ui) fn overlay(root:&Ui,app:&mut App){
    let Some(mut edit)=root.data_mut(|d|d.remove_temp::<Edit>(edit_id()))else{return;};
    if edit.owner!=(app.account.id,app.auth_generation)||app.passcode.locked(){return;}
    let mut close=false;
    let modal=join::dialog(root,"edit-favorite-link").show(root.ctx(),|ui|{
        let (r,_)=ui.allocate_exact_size(vec2(320.,157.),Sense::hover());
        join::heading(ui,r,"Изменить ссылку");
        let focus=take_focus(ui,&mut edit.focus);
        let field=profile_field(ui,Rect::from_min_size(r.min+vec2(24.,55.),vec2(272.,55.)),
            "Ссылка",&mut edit.value,focus,edit.invalid,8192);
        if field.response.changed(){edit.invalid=false;}
        let (done,cancel)=join::footer(ui,r,"Сохранить",true);
        if done||field.enter{
            let link=edit.value.trim();
            if link.is_empty()||valid(link){
                app.settings.experimental.favorite_link=link.into();
                save(app);
                close=true;
            }else{
                edit.invalid=true;
                field.response.request_focus();
            }
        }
        close|=cancel;
    });
    if !close && !modal.should_close(){root.data_mut(|d|d.insert_temp(edit_id(),edit));}
}

fn section(path:&str)->(&'static str,&'static [u8]){
    macro_rules! icon{($name:literal)=>{include_bytes!(concat!(
        "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/folders/svg/section_",$name,".svg")).as_slice()}}
    match path.split(['?','#']).next().unwrap_or("").trim_matches('/').to_ascii_lowercase().as_str(){
        path if path.starts_with("folders")=>("Папки с чатами",icon!("folders")),
        path if path.starts_with("notifications")=>("Уведомления и звуки",icon!("notifications")),
        path if path.starts_with("privacy")||path.starts_with("phone_privacy")=>("Конфиденциальность",icon!("privacy")),
        path if path.starts_with("appearance/stickers")||path.starts_with("stickers")=>("Стикеры и эмодзи",icon!("stickers")),
        path if path.starts_with("appearance")||path.starts_with("chat")||path.starts_with("themes")=>("Настройки чатов",icon!("chat")),
        path if path.starts_with("devices")=>("Активные сеансы",icon!("settings")),
        path if path.starts_with("language")=>("Язык",icon!("language")),
        path if path.starts_with("advanced")=>("Продвинутые настройки",icon!("settings")),
        path if path.starts_with("experiment")=>("Экспериментальные настройки",icon!("settings")),
        path if path.starts_with("edit")||path.starts_with("information")||path.starts_with("my-profile")=>("Информация",icon!("info")),
        _=>("Настройки",icon!("settings")),
    }
}

pub(in crate::ui) fn rail(ui:&mut Ui,app:&mut App,button:impl FnOnce(&mut Ui, FolderTabMode,&str)->egui::Response){
    let Some(link)=canonical(&app.settings.experimental.favorite_link)else{return;};
    let mode=app.settings.folder_tab_mode;
    let settings=link.strip_prefix("tg://settings").map(section);
    let peer=crate::ayu::links::parse_public_peer_url(&link).and_then(|(name,..)|
        app.chats.iter().chain(&app.archived_chats).find(|c|c.username.as_ref().is_some_and(|s|s.trim_start_matches('@').eq_ignore_ascii_case(&name))));
    let title=settings.map(|s|s.0).or_else(||peer.map(|c|app.chat_display_title(c))).unwrap_or("Ссылка");
    let response=button(ui,mode,title);
    if mode.icons(false)&&ui.is_rect_visible(response.rect){
        let r=if mode.labels(){sidebar::folder_icon_rect(response.rect)}
            else{Rect::from_center_size(response.rect.center(),Vec2::splat(sidebar::FOLDER_ICON_SIZE))};
        if let Some(texture)=peer.and_then(|c|app.avatar_for(c.id)) && !app.ayu.streamer_mode {
            egui::Image::new((texture.id(),r.size())).corner_radius(18.).paint_at(ui,r);
        }else{
            let mask=if let Some((label,bytes))=settings {
                assets::load_svg_mask(ui.ctx(),label,bytes,36)
            }else{
                assets::load_adaptive_mask(ui.ctx(),"folders-favorite",resource!("folders/folders_favorite"))
            };
            paint_icon(ui.painter(),&mask,r,color("sideBarIconFg"));
        }
    }
    if response.clicked(){
        if let Some(target)=rich_text::internal(&link){target.open(app);}
        else if protocol::handles(&link){protocol::open_protocol(app,&link);}
        else{crate::ui::chats::bot_keyboard::open_link(app,link,true);}
    }
    let id=response.id.with("favorite-link-actions");
    let Some(at)=history_menu::context_anchor(&response,id)else{return;};
    let bounds=ui.ctx().content_rect();
    let width=180_f32.min(bounds.width());
    let pos=egui::pos2((at.x+5.).min(bounds.right()-width),(at.y).min(bounds.bottom()-78.).max(bounds.top()));
    egui::Popup::context_menu(&response).id(id).at_position(pos)
        .align_alternatives(&[]).frame(history_menu::history_popup_frame()).style(history_menu::menu_style)
        .show(|ui|{
            ui.set_width(width);ui.spacing_mut().item_spacing=Vec2::ZERO;
            if item(ui,"Изменить ссылку","folder-link-edit",resource!("menu/edit")){begin(app);}
            if menu_item(ui,"Удалить","folder-link-remove",resource!("menu/delete"),true){
                app.settings.experimental.favorite_link.clear();
                save(app);
            }
        });
}
#[test]
fn experimental_link_is_only_for_telegram(){
    for s in ["tg://settings/experimental","t.me/sample_bot","telegram.me/addstickers/sample","https://t.me/+abc","TG://settings"]{assert!(valid(s),"{s}");}
    for s in ["","tg://","t.me","https://example.invalid","https://t.me.fake/a","https://t.me@fake/a","file:///x","tg://settings/\nx","ftp://t.me/stuff"]{assert!(!valid(s),"{s}");}
    assert_eq!(section("/experimental").0,"Экспериментальные настройки");
    assert!(matches!(rich_text::internal("tg://settings/experimental/dialogs-mute-icon"),Some(rich_text::TextLink::AyuSettings(_))));
}
