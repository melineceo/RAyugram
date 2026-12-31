//! settings_experimental.cpp: a flag either changes a live option or takes the
//! user to its owner in AyuGram. Referrers must never acquire a second value.
use super::{SettingsPage,appearance,assets,chats,history_menu,settings_search,theme::color};
use crate::{app::RAyugramApp as App,config::Settings};
use eframe::egui::{self,Ui,Id,Sense,Vec2,Rect,FontId,vec2};
use std::time::{Duration,Instant};

mod transfer;
pub(super) mod favorite;
#[derive(Clone,Copy)]
enum Action {
    Flag(fn(&mut Settings)->&mut bool),
    Visit(&'static str),
    Link,
}
struct Entry {
    group:&'static str, id:&'static str, name:&'static str, about:&'static str, action:Action,
}
// Options which would switch a Qt backend have no counterpart here.
const OPTIONS:&[Entry]=&[
    Entry { group: "Chats", id: "forum-hide-chats-list", name: "Hide chat list in forums", about: "Don't keep a narrow column of chat list.", action: Action::Flag(|s| &mut s.forum_hide_chats_list) },
    Entry { group: "Chats", id: "dialogs-unread-on-top", name: "Keep unmuted unread chats on top", about: "Sort chats with new unmuted messages right below the pinned ones and keep them there until you read them.", action: Action::Flag(|s| &mut s.experimental.unread_on_top) },
    Entry { group: "Chats", id: "dialogs-mute-icon", name: "Mute icon in dialogs", about: "Show a small mute icon next to the chat name for muted chats.", action: Action::Flag(|s| &mut s.experimental.mute_icon) },
    Entry { group: "Messages", id: "use-small-msg-bubble-radius", name: "Use small message bubble radius", about: "Makes most message bubbles square-ish.", action: Action::Visit("messageBubbleRadius") },
    Entry { group: "Messages", id: "unlimited-message-width", name: "Unlimited message width", about: "Allow text-only message bubbles to expand beyond the default maximum width.", action: Action::Visit("wideMultiplier") },
    Entry { group: "Messages", id: "hide-ai-button", name: "Hide AI button", about: "Hide the AI Tools button in message compose fields.", action: Action::Visit("showAiEditorButtonInMessageField") },
    Entry { group: "Profile", id: "view-profile-in-chats-list-context-menu", name: "Add \"View Profile\"", about: "Add \"View Profile\" to context menu in chat list", action: Action::Flag(|s| &mut s.experimental.profile_in_menu) },
    Entry { group: "Profile", id: "show-peer-id-below-about", name: "Show Peer IDs in Profile", about: "Show peer IDs from API below their Bio / Description. Add contact IDs to exported data.", action: Action::Visit("showPeerId") },
    Entry { group: "Stickers and emoji", id: "tabbed-panel-show-on-click", name: "Show tabbed panel by click", about: "Show Emoji / Stickers / GIFs panel only after a click.", action: Action::Visit("showEmojiPopup") },
    Entry { group: "Stickers and emoji", id: "unlimited-recent-stickers", name: "Unlimited recent stickers", about: "Display as much recent stickers as the server provides", action: Action::Visit("unlimitedRecentStickers") },
    Entry { group: "Notifications", id: "hide-reply-button", name: "Hide reply button", about: "Hide reply button in notifications.", action: Action::Flag(|s| &mut s.experimental.hide_reply) },
    Entry { group: "Interface", id: "new-windows-size-as-first", name: "Adjust size of new chat windows", about: "Open new windows with a size of the main window.", action: Action::Flag(|s| &mut s.experimental.new_windows_size_as_first) },
    Entry { group: "Other", id: "folder-favorite-link", name: "Favorite folder button", about: "Favorite button at the bottom of the folders strip that opens a tg:// or t.me/ link.", action: Action::Link },
];
pub(super) fn resolve(id:&str)->Option<&'static str>{
    OPTIONS.iter().find(|e|e.id==id).map(|e|e.id)
}
fn return_id()->Id{Id::unique("back-to-experimental")}
pub(super) fn clear_return(ctx:&egui::Context){
    ctx.data_mut(|d|d.remove::<SettingsPage>(return_id()));
}
pub(super) fn back(ctx:&egui::Context,page:SettingsPage)->Option<SettingsPage>{
    ctx.data_mut(|d|{
        if d.get_temp::<SettingsPage>(return_id())==Some(page) {
            d.remove::<SettingsPage>(return_id());
            Some(SettingsPage::Experimental)
        } else {None}
    })
}
fn save(app:&mut App){
    app.settings_save_after=Some(Instant::now()+Duration::from_millis(500));
    app.filter_dirty=true;
    app.context.request_repaint();
}
fn toast(app:&mut App,message:&str){app.suggestion.result=Some((message.into(),Instant::now()));}
fn key()->Id{Id::unique("experimental-filter")}
#[derive(Clone,Default)]
struct Search { text:String, reset:bool }

pub(super) fn pinned_search(ui:&mut Ui,fresh:bool,app:&mut App)->f32 {
    let input=key().with("input");
    let mut state=if fresh {
        clear_return(ui.ctx());
        ui.memory_mut(|m|m.request_focus(input));
        Search{text:String::new(),reset:!transfer::values(&mut app.settings).is_empty()}
    } else {
        ui.data(|d|d.get_temp::<Search>(key())).unwrap_or_default()
    };
    let result=settings_search::search_field(ui,&mut state.text,input);
    ui.data_mut(|d|d.insert_temp(key(),state));
    result
}

fn matches(entry:&Entry,query:&[&str])->bool{
    if query.is_empty(){return true;}
    let searchable=format!("{} {}",entry.name,entry.about).to_lowercase();
    query.iter().all(|word|settings_search::words(&searchable).any(|term|term.starts_with(word)))
}

pub(super) fn show(ui:&mut Ui,app:&mut App){
    let state=ui.data(|d|d.get_temp::<Search>(key())).unwrap_or_default();
    let query=state.text.to_lowercase();
    let words=settings_search::words(&query).collect::<Vec<_>>();
    if query.trim().is_empty() {
        let description=super::language::text("Внимание! Это экспериментальные настройки. Некоторые из них могут не работать или мешать работе приложения. Любые из этих настроек могут перестать быть доступными в следующей версии. Не используйте их, если не уверены в том, что делаете.");
        let width=ui.available_width();
        let layout=lines(ui,&description,14.,22.,width-44.,color("windowFg"));
        let (rect,_)=ui.allocate_exact_size(vec2(width,36.+layout.size().y),Sense::hover());
        ui.painter().galley(rect.min+vec2(22.,18.),layout,color("windowFg"));
        if state.reset{
            appearance::divider_bar(ui);
            ui.add_space(12.);
            if appearance::no_icon_settings_row(ui,"Восстановить настройки по умолчанию",None,true).clicked(){
                transfer::apply(&mut app.settings,&Default::default());
                ui.data_mut(|d|d.insert_temp(key(),Search::default()));
                save(app);
            }
            ui.add_space(12.);
        }
        appearance::divider_bar(ui);
    }
    for entries in OPTIONS.chunk_by(|a,b|a.group==b.group){
        let mut visible=entries.iter().filter(|e|matches(e,&words)).peekable();
        if visible.peek().is_none(){continue;}
        ui.add_space(6.);
        appearance::subsection_title(ui,entries[0].group);
        for entry in visible{
            ui.push_id(entry.id,|ui| option_row(ui,app,entry));
        }
        ui.add_space(6.);
        appearance::divider_bar(ui);
    }
}

fn lines(ui:&Ui,s:&str,px:f32,height:f32,width:f32,ink:egui::Color32)->std::sync::Arc<egui::Galley>{
    let mut job=egui::text::LayoutJob::default();
    job.append(s,0.,egui::TextFormat{font_id:FontId::proportional(px),color:ink,line_height:Some(height),valign:egui::Align::Center,..Default::default()});
    job.wrap.max_width=width.max(1.);
    ui.fonts_mut(|f|f.layout_job(job))
}

fn option_row(ui:&mut Ui,app:&mut App,entry:&Entry){
    let width=ui.available_width();
    if matches!(entry.action,Action::Link){
        let link=&app.settings.experimental.favorite_link;
        let b=appearance::no_icon_settings_row(ui,entry.name,Some(link),true);
        settings_search::highlight(ui,entry.id,b.rect);
        copy_link(&b,app,entry.id);
        if b.clicked(){favorite::begin(app);}
        return;
    }
    let title=lines(ui,entry.name,13.,18.,width-88.,color("windowFg"));
    let about=lines(ui,entry.about,12.,17.,width-88.,color("windowSubTextFg"));
    let height=19.+title.size().y+about.size().y;
    let (r,b)=ui.allocate_exact_size(vec2(width,height),Sense::click());
    if b.hovered(){ui.painter().rect_filled(r,0.,color("windowBgOver"));}
    settings_search::highlight(ui,entry.id,r);
    let y=10.+title.size().y;
    ui.painter().galley(r.min+vec2(22.,9.),title,color("windowFg"));
    ui.painter().galley(r.min+vec2(22.,y),about,color("windowSubTextFg"));
    copy_link(&b,app,entry.id);
    let b=b.on_hover_cursor(egui::CursorIcon::PointingHand);
    match entry.action{
        Action::Link=>unreachable!(),
        Action::Visit(target) => if b.clicked(){
            settings_search::open_link(app,Some(target));
            if app.settings_page!=SettingsPage::Experimental{
                ui.data_mut(|d|d.insert_temp(return_id(),app.settings_page));
            }
        },
        Action::Flag(get)=>{
            let toggle=Rect::from_center_size(r.right_center()-vec2(36.,0.),vec2(32.,18.));
            if appearance::settings_toggle(ui,b,toggle,entry.name,get(&mut app.settings),true){save(app);}
        }
    }
}

fn item(ui:&mut Ui,title:&str,key:&'static str,masks:[&[u8];3])->bool{
    menu_item(ui,title,key,masks,false)
}
fn menu_item(ui:&mut Ui,title:&str,key:&'static str,masks:[&[u8];3],attention:bool)->bool{
    let icon=assets::load_adaptive_mask(ui.ctx(),key,masks);
    let b=chats::menu_row_with_padding(ui,Some(&icon),title,color(if attention{"attentionButtonFg"}else{"windowFg"}),13.);
    if b.clicked()||b.secondary_clicked(){ui.close();true}else{false}
}
fn copy_link(response:&egui::Response,app:&mut App,option:&'static str){
    let id=response.id.with("flag-deep-link");
    let Some(at)=history_menu::context_anchor(response,id)else{return;};
    let bounds=response.ctx.content_rect();
    let width=159_f32.min(bounds.width());
    let x=if at.x+width+5.<=bounds.right(){at.x+5.}else{at.x-width-5.};
    let pos=egui::pos2(x.max(bounds.left()),at.y.min(bounds.bottom()-44.).max(bounds.top()));
    egui::Popup::context_menu(response).id(id).at_position(pos)
        .align_alternatives(&[]).frame(history_menu::history_popup_frame()).style(history_menu::menu_style)
        .show(|ui|{
            ui.set_width(width);
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            if item(ui,"Copy deep link","flag-copy",super::channel_tools::resource!("menu/copy")){
                ui.ctx().copy_text(format!("tg://settings/experimental/{option}"));
                toast(app,"Deep link copied to clipboard.");
            }
        });
}

pub(super) fn menu(ui:&mut Ui,app:&mut App){
    ui.set_width(156.);
    let id=ui.scope_id().with("has-flags");
    // Inspect clipboard only while opening the explicit import/export menu.
    let can_import=ui.data(|d|d.get_temp::<(u64,bool)>(id))
        .filter(|(frame,_)|frame.saturating_add(1)>=ui.ctx().cumulative_frame_nr())
        .map(|(_,ok)|ok).unwrap_or_else(||transfer::read_clipboard().is_some());
    let frame=ui.ctx().cumulative_frame_nr();
    ui.data_mut(|d|d.insert_temp(id,(frame,can_import)));
    if item(ui,"Export","flag-copy",super::channel_tools::resource!("menu/copy")){
        if let Some(code)=transfer::encode(&transfer::values(&mut app.settings)){
            ui.ctx().copy_text(code);
            toast(app,"Experimental settings code copied to clipboard.");
        }
    }
    if can_import && item(ui,"Import","flag-import",super::channel_tools::resource!("menu/import_theme")){
        if let Some(values)=transfer::read_clipboard(){
            if transfer::apply(&mut app.settings,&values) {
                save(app);
                toast(app,"Experimental settings imported from code in clipboard.");
            }else{toast(app,"Experimental settings code is valid, but data format is not supported.");}
        }else{toast(app,"Clipboard does not contain a valid experimental settings code.");}
    }
}
