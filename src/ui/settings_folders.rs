pub(crate) mod menu;
mod editor;
mod options;
pub(crate) mod arrangement;
pub(crate) mod manage;
pub(crate) use options::{Options, finish, sync};
mod links;
mod picker;
pub(in crate::ui) use picker::{BusinessPeers, ChatList, Item as ChatItem};
use crate::telegram::settings_folders::{Request as FolderRequest, Outcome, Invite};
use crate::ui::{sidebar, scroll, channel_settings::modal_footer_button};
use eframe::egui::{vec2, Pos2, Stroke, CursorIcon};

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use crate::{
    app::RAyugramApp,
    telegram::{
        Command,
        filters::FilterKind,
        settings_folders::{FolderEdit, Membership},
    },
    ui::{
        appearance::{paint_left_elided, subsection_title},
        assets::MenuIcon, widgets,
    },
};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Vec2};

use super::{
    paint_icon,
    theme::{color, semibold},
};

#[derive(Default)]
pub struct Editor {
    draft: Option<FolderEdit>,
    picker: Option<picker::Selection>,
    link: Option<links::Details>,
    icons: Option<editor::Chooser>,
    links: Vec<Invite>,
    loaded_links: bool,
    token: u64,
    view: Option<egui::Id>,
    name_error: bool,
    custom_title: bool,
    error_since:Option<Instant>,
    refocus: bool,
    title_selection: Option<egui::text::CCursorRange>,
    premium_preview: bool,
    to_top: bool,
    pub pending: bool,
    pub error: Option<String>,
    intro_since: Option<Instant>,
}

impl Editor {
    pub(super) fn visible_title_emoji(&self) -> impl Iterator<Item = i64> + '_ {
        self.draft.iter().flat_map(|d| d.title_data.spans()).filter_map(|s| match s.kind {
            crate::text::entities::EntityKind::CustomEmoji { document_id } => Some(document_id),
            _ => None,
        })
    }
    pub fn back(&mut self)->bool {
        if self.draft.is_none(){return false}
        if self.pending {return true}
        if self.icons.take()==Some(editor::Chooser::Icon){ self.refocus=true; }
        else if let Some(view)=&mut self.link {
            if !view.back(){self.link=None;}
        } else if self.picker.take().is_some() { self.refocus=true; }
        else { *self=Self::default(); }
        self.error=None;
        true
    }

    pub fn owns(&self, token:u64)->bool {self.token==token && token!=0}
    fn submit(&mut self,app:&mut RAyugramApp,request:FolderRequest) {
        if self.pending || app.ayu.streamer_mode{return}
        self.token=app.next_request_id();
        self.pending=!matches!(request,FolderRequest::List(_));
        self.error=None;
        app.send(Command::SaveFolder {account:app.account.id,generation:app.auth_generation,token:self.token,request});
    }

    pub fn receive(&mut self,token:u64,result:Result<Outcome,String>){
        if !self.owns(token){return}
        self.pending=false;
        self.token=0;
        match result {
            Err(error)=>self.error=Some(error),
            Ok(Outcome::Tags(_) | Outcome::Recommended(_) | Outcome::Deleted { .. } | Outcome::Suggestions(_))=>{}, // Owned by the settings section.
            Ok(Outcome::Saved)=>*self=Self::default(),
            Ok(Outcome::Links(links))=>self.links=links,
            Ok(Outcome::Exported(folder,export))=>{
                self.draft=Some(FolderEdit::new(Some(&folder)));
                self.loaded_links=true;
                self.custom_title=true;
                match export {
                    Ok(link)=>{
                        self.links.insert(0,link.clone());
                        self.link=Some(links::Details::new(link));
                    }
                    Err(error)=>self.error=Some(error),
                }
            }
            Ok(Outcome::Updated(link))=>{
                if let Some(row)=self.links.iter_mut().find(|i|i.url==link.url){*row=link;}
                self.link=None;
            }
            Ok(Outcome::Removed(url))=>{
                self.links.retain(|i|i.url!=url);
                self.link=None;
            }
        }
    }
}

pub fn show(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let mut editor = std::mem::take(&mut app.folder_editor);
    ui.add_space(2.);
    let action = show_list(ui, app, &mut editor);
    arrangement::suggestions(ui, app);
    options::show(ui, app);
    app.folder_editor = editor;
    if let Some(action) = action {
        manage::apply(app, action, true);
    }
}

fn show_list(ui: &mut egui::Ui, app: &RAyugramApp, editor: &mut Editor) -> Option<manage::Action> {
    let mut action = None;
    let (intro, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 168.0), Sense::hover());
    ui.painter().rect_filled(intro, 0.0, color("boxDividerBg"));
    let opened = *editor.intro_since.get_or_insert_with(Instant::now);
    if ui.is_rect_visible(intro) {
        super::dialog_quick::animation::paint_asset(
            ui.painter(),
            include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/animations/filters.tgs"),
            Rect::from_center_size(intro.center_top() + vec2(0., 53.), Vec2::splat(74.)),
            opened.elapsed().as_secs_f64(),
            None,
        );
    }
    ui.painter().text(
        intro.center_bottom() - egui::vec2(0.0, 22.0),
        Align2::CENTER_BOTTOM,
        "Вы можете создать папки с нужными\nчатами и переключаться между ними.",
        FontId::proportional(13.0),
        color("windowSubTextFg"),
    );
    ui.add_space(6.);
    subsection_title(ui, "Мои папки");

    for filter in app.filters.iter().filter(|filter| filter.id != 0) {
        let grammers_tl_types::enums::TextWithEntities::Entities(title) = &filter.title;
        let name = app.display_text(&title.text);
        let count = app.folder_chat_count(filter.id);
        let mut description = if count > 0 {
            format!(
                "{count} {}",
                super::chats::plural_ru(count, "чат", "чата", "чатов")
            )
        } else {
            "Нет чатов".into()
        };
        if matches!(filter.kind, FilterKind::Chatlist { .. }) {
            description.push_str(" · общая папка");
        }
        let removed = app.folder_actions.removed(filter.id);
        let enabled = !app.ayu.streamer_mode && !removed;
        let (rect, row) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), 58.0),
            if !enabled {
                Sense::hover()
            } else {
                Sense::click()
            },
        );
        let over = enabled && (row.hovered() || row.is_pointer_button_down_on());
        if over && !app.ayu.streamer_mode {
            row.clone().on_hover_cursor(CursorIcon::PointingHand);
            ui.painter().rect_filled(rect, 0.0, color("windowBgOver"));
        }
        if let Some(icon) = sidebar::filter_mask(ui.ctx(), filter) {
            paint_icon(ui.painter(), &icon, Rect::from_center_size(
                rect.left_center() + vec2(30., -3.), Vec2::splat(80. / 3.)),
                color(if over { "activeButtonBgOver" } else { "activeButtonBg" }).gamma_multiply(if removed {0.4} else {1.}));
        }
        if !removed && app.filter_tags_enabled && let Some(index) = filter.color {
            ui.painter().circle_filled(rect.right_center() - vec2(76., 0.), 9.5,
                super::theme::folder_tag_color(index));
        }
        let right = rect.right() - if removed {130.} else if app.filter_tags_enabled && filter.color.is_some() { 92. } else { 65. };
        let opacity = if removed {0.4} else {1.};
        super::rich_text::folder::row(ui,app,filter,rect.left_center()+vec2(60.,-11.),right,
            color("contactsNameFg").gamma_multiply(opacity));
        paint_left_elided(ui,rect.translate(vec2(0.,10.)),&description,FontId::proportional(13.),
            color("contactsStatusFg").gamma_multiply(opacity),rect.left()+60.,right);
        row.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, enabled, name)
        });
        if row.clicked() && enabled {
            action=Some(manage::Action::Edit(filter.id));
        }
        if removed && !app.ayu.streamer_mode && app.folder_actions.can_restore(filter.id) {
            if super::history_menu::footer_button(ui,rect,rect.right()-18.,"Восстановить",false,true,true).0 {
                action=Some(manage::Action::Restore(filter.id));
            }
        } else if enabled {
            let button = Rect::from_center_size(
                rect.right_center() - egui::vec2(40.0, 0.0),
                Vec2::splat(40.0),
            );
            let remove = ui.interact(button, row.id.with("remove"), Sense::click());
            let trash = crate::ui::assets::load_adaptive_mask(ui.ctx(), "filters-remove",
                crate::ui::channel_tools::resource!("info/info_media_delete"));
            paint_icon(ui.painter(), &trash, Rect::from_center_size(button.center(), Vec2::splat(24.)),
                color(if remove.hovered() { "menuIconFgOver" } else { "menuIconFg" }));
            remove.clone().on_hover_cursor(CursorIcon::PointingHand);
            remove.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, "Удалить папку")
            });
            if remove.clicked() {
                action=Some(manage::Action::Remove(filter.id));
            }
        }
    }
    if ui.add_enabled_ui(!app.ayu.streamer_mode, |ui| {
        let (rect, hit) = row(ui, 40., Sense::click());
        shade(ui, rect, &hit);
        let icon = crate::ui::assets::load_adaptive_mask(ui.ctx(), "filters-add",
            crate::ui::channel_tools::resource!("settings/add"));
        let at=rect.left_center()+vec2(30.,0.);
        ui.painter().circle_filled(at,10.,color(if hit.hovered(){"activeButtonBgOver"}else{"activeButtonBg"}));
        paint_icon(ui.painter(), &icon, Rect::from_center_size(at,Vec2::splat(20.)),color("windowFgActive"));
        let label = "Создать новую папку";
        super::settings_search::highlight(ui, label, rect);
        ui.painter().text(rect.left_center() + vec2(60., 0.), Align2::LEFT_CENTER, label,
            FontId::proportional(14.), color("windowActiveTextFg"));
        hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
        hit.on_hover_cursor(CursorIcon::PointingHand).clicked()
    }).inner {
        *editor=Editor {draft:Some(FolderEdit::new(None)), ..Default::default()};
    }
    action
}

fn row(ui:&mut egui::Ui,h:f32,sense:Sense)->(Rect,egui::Response) {
    ui.allocate_exact_size(vec2(ui.available_width(),h),sense)
}

fn shade(ui:&mut egui::Ui, r:Rect, response:&egui::Response) {
    if response.hovered(){
        ui.painter().rect_filled(r,0.,color("windowBgOver"));
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
}

fn chat(app:&RAyugramApp,id:i64)->Option<&crate::model::Chat>{
    app.chats.iter().chain(&app.archived_chats).find(|c|c.id==id).or_else(|| app.folder_peers.get(&id))
}

fn title(app:&RAyugramApp,id:i64)->String{
    // Users without access can still have an InputPeer in the filter. Like
    // EditFilterBox, leave their name empty until Telegram supplies it.
    chat(app,id).map(|c|app.display_text(app.chat_display_title(c)).to_owned()).unwrap_or_default()
}

fn avatar(ui:&mut egui::Ui,app:&RAyugramApp,id:i64,name:&str,center:Pos2,side:f32){
    let texture=if id==app.account.id {
        Some(&app.assets.saved)
    }else{
        app.request_avatar(id);
        app.avatar_for(id)
    };
    let rect=Rect::from_center_size(center,Vec2::splat(side));
    if !app.ayu.streamer_mode && chat(app,id).is_some_and(|c| c.marks.inaccessible) {
        widgets::avatar(ui,rect,None,"",id);
        super::avatar::paint_inaccessible(ui.painter(),rect);
    } else {
        widgets::avatar(ui,rect,texture,name,id);
    }
}

fn section(ui:&mut egui::Ui,label:&str)->Rect{
    let r=row(ui,41.,Sense::hover()).0;
    ui.painter().text(r.min+vec2(22.,23.),Align2::LEFT_CENTER,label,semibold(14.),color("windowActiveTextFg"));
    r
}

fn about(ui:&mut egui::Ui,text:&str) {
    let galley=ui.painter().layout(text.into(),FontId::proportional(13.),color("windowSubTextFg"),(ui.available_width()-44.).max(1.));
    let r=row(ui,(galley.size().y+24.).max(60.),Sense::hover()).0;
    ui.painter().rect_filled(r,0.,color("boxDividerBg"));
    ui.painter().galley(r.min+vec2(22.,10.),galley,color("windowSubTextFg"));
}

fn divide(ui:&mut egui::Ui) {
    let r=row(ui,8.,Sense::hover()).0;
    ui.painter().rect_filled(r,0.,color("boxDividerBg"));
}

fn activate(ui:&mut egui::Ui,text:&str,sign:i8)->bool {
    let (r,b)=row(ui,40.,Sense::click());
    shade(ui,r,&b);
    let ink=color("windowActiveTextFg");
    let c=r.left_center()+vec2(30.,0.);
    if sign==0 {
        let icon=crate::ui::assets::load_adaptive_mask(ui.ctx(),"folder-link",crate::ui::channel_tools::resource!("settings/folder_links"));
        paint_icon(ui.painter(),&icon,Rect::from_center_size(c,Vec2::splat(24.)),ink);
    } else {
        ui.painter().circle_filled(c,10.,ink);
        let white=Stroke::new(2.,color("windowFgActive"));
        for v in [vec2(5.,0.),vec2(0.,5.)].into_iter().take(if sign>0{2}else{1}) {
            ui.painter().line_segment([c-v,c+v],white);
        }
    }
    ui.painter().text(c+vec2(30.,0.),Align2::LEFT_CENTER,text,FontId::proportional(14.),ink);
    b.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,ui.is_enabled(),text));
    b.clicked()
}

pub(super) fn overlay(root:&mut egui::Ui,app:&mut RAyugramApp){
    if manage::overlay(root,app) || app.folder_editor.draft.is_none() || app.ayu.streamer_mode {return}
    if app.folder_editor.premium_preview {
        if app.show_settings && app.settings_page == crate::ui::SettingsPage::Premium { return; }
        app.folder_editor.premium_preview = false;
    }
    let mut ed=std::mem::take(&mut app.folder_editor);
    let mut draft=ed.draft.take().unwrap();
    if ed.view.is_none(){
        ed.view=Some(egui::Id::unique(("dialog-filter",root.ctx().viewport_id(),app.next_request_id())));
        ed.custom_title=draft.original.is_some();
        ed.refocus=true;
    }
    if !ed.loaded_links && let Some(folder)=draft.original.as_ref()
        && matches!(folder.kind,FilterKind::Chatlist{..}) {
        ed.loaded_links=true;
        ed.submit(app,FolderRequest::List(folder.id));
    }
    let layer=ed.view.unwrap();
    let picking=ed.picker.is_some();
    let links=ed.link.is_some();
    let (label,save)=if let Some(p)=ed.picker.as_ref(){
        (if p.mode==Membership::Include{"Чаты в папке"}else{"Чаты не в папке"},"Сохранить")
    } else if let Some(l)=ed.link.as_ref(){l.caption()}
    else if draft.original.is_some(){("Настроить папку","Сохранить")}
    else {("Новая папка","Создать")};
    let label=label.to_owned();
    let id=layer.with(&label);
    let body=crate::ui::window::body_rect(root);
    let w=(body.width()-16.).clamp(220.,364.);
    let max=(body.height()-20.).max(200.);
    let h=if let Some(l)=&ed.link{l.height().min(max)}
        else if let Some(p)=&ed.picker {p.height(app).min((body.height()-22.).max(200.))}
        else {editor::height(&draft,&ed,app.filter_tags_enabled).min(max)};
    let size=vec2(w,h);
    // The title emoji picker is attached to the field. Escape goes to the
    // editor in AyuGram, even when that picker is visible.
    let dismiss_title = ed.icons == Some(editor::Chooser::Emoji)
        && root.input_mut(|i|i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let popup=egui::Popup::is_any_open(root.ctx()) || ed.icons.is_some();
    let (mut cancel,mut apply)=(false,false);
    let modal=egui::Modal::new(id)
        .area(egui::Modal::default_area(id).constrain_to(body).default_size(size)
            .anchor(Align2::CENTER_CENTER,Vec2::ZERO))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6))
        .backdrop_color(color("layerBg")).show(root.ctx(),|ui|{
            ui.set_max_size(size);
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            let head=row(ui,48.,Sense::hover()).0;
            let caption = ui.painter().text(head.min + vec2(24.,24.), Align2::LEFT_CENTER, label, FontId::proportional(17.), color("boxTitleFg"));
            let (area,_)=row(ui,h-102.,Sense::hover());
            let mut content=ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt(id.with("body")));
            content.set_clip_rect(area);
            if ed.pending {content.disable();}
            if let Some(picker)=ed.picker.as_mut(){
                picker.show(&mut content, app, &mut ed.error);
                picker.paint_count(ui, app, head, caption);
            } else if let Some(link)=ed.link.as_mut(){
                link.show(&mut content,app,&draft);
            } else {
                apply=editor::show(&mut content,app,&mut ed,&mut draft);
            }
            let footer=row(ui,54.,Sense::hover()).0;
            let right=footer.right()-10.;
            let attention=ed.link.as_ref().is_some_and(links::Details::revoking);
            let can_apply=!ed.pending && ed.link.as_ref().is_none_or(links::Details::valid);
            let (ok,left)=crate::ui::channel_settings::footer_button_style(ui,footer,right,save,can_apply,attention);
            apply|=ok;
            if save!="Готово" {
                cancel=modal_footer_button(ui,footer,left-2.,"Отмена",!ed.pending).0;
            }
            if ed.pending {ui.put(Rect::from_center_size(footer.left_center()+vec2(28.,0.),Vec2::splat(20.)),egui::Spinner::new());}
            if let Some(error)=&ed.error {
                let g=ui.painter().layout(error.clone(),FontId::proportional(13.),Color32::WHITE,w-60.);
                let rect=Rect::from_center_size(area.center(),g.size()+vec2(24.,18.));
                ui.painter().rect_filled(rect,8.,Color32::from_black_alpha(220));
                ui.painter().galley(rect.min+vec2(12.,9.),g,Color32::WHITE);
                let start=*ed.error_since.get_or_insert_with(Instant::now);
                if start.elapsed()>=Duration::from_secs(3) || (start.elapsed()>Duration::from_millis(150) && ui.input(|i|i.pointer.any_pressed())) {
                    ed.error=None;
                    ed.error_since=None;
                } else {ui.ctx().request_repaint_after(Duration::from_secs(3).saturating_sub(start.elapsed()));}
            }else{ed.error_since=None;}
        });
    if !popup && modal.is_top_modal && !modal.any_popup_open {
        let escape=root.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape));
        if let Some(l)=ed.link.as_ref(){
            cancel|=l.dismissible() && (escape || modal.backdrop_response.clicked());
        } else {cancel|=escape;}
    }
    if apply && !cancel && !ed.pending && !popup {
        if picking {
            draft=ed.picker.take().unwrap().draft;
            editor::auto_title(&mut draft,&ed);
            ed.refocus=true;
        } else if links {
            if let Some(request)=ed.link.as_ref().and_then(|l|l.save(&draft)){
                ed.submit(app,request);
            } else { ed.link=None; }
        } else if editor::valid(&draft,&mut ed) {
            ed.submit(app,FolderRequest::Save(draft.clone()));
        }
    }
    ed.draft=Some(draft);
    if cancel || dismiss_title { ed.back(); }
    app.folder_editor=ed;
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context,Event,PointerButton,Modifiers};
    use crate::telegram::{filters::{test_filter_dialog,ChatFilter},TelegramHandle};

    fn frame(ctx:&Context,app:&mut RAyugramApp,events:Vec<Event>)->Vec<(String,Rect)>{
        let raw=egui::RawInput{
            screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(802.,632.))),events,..Default::default()
        };
        let mut out=ctx.run_ui(raw,|ui|overlay(ui,app));
        out.textures_delta.clear();
        out.shapes.into_iter().filter_map(|s|if let egui::Shape::Text(t)=s.shape{
            let label = Rect::from_min_size(t.pos, t.galley.size());
            s.clip_rect.contains(label.center()).then(|| (t.galley.text().to_string(), label))
        }else{None}).collect()
    }

    fn text(ctx:&Context,app:&mut RAyugramApp,name:&str)->Rect{
        for _ in 0..3 {frame(ctx,app,vec![]);}
        let all=frame(ctx,app,vec![]);
        all.iter().rev().find(|(t,_)|t==name).unwrap_or_else(||panic!("{name} missing, labels: {all:?}")).1
    }

    fn click(ctx:&Context,app:&mut RAyugramApp,name:&str,button:PointerButton){
        let pos=text(ctx,app,name).center();
        for pressed in [true,false]{
            frame(ctx,app,vec![Event::PointerMoved(pos),Event::PointerButton{pos,button,pressed,modifiers:Modifiers::NONE}]);
        }
    }

    #[test]
    fn escaping_emoji_in_title_dismisses_unsaved_editor() {
        let ctx = Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let (worker, mut events) = TelegramHandle::capture();
        app.worker = Some(worker);
        app.filter_dialogs.insert(-52, test_filter_dialog(-52));
        menu::apply(&mut app, -52, menu::Choice::Create);
        text(&ctx, &mut app, "Новая папка");
        app.folder_editor.icons = Some(editor::Chooser::Emoji);
        frame(&ctx, &mut app, vec![Event::Key {
            key: egui::Key::Escape, physical_key: None,
            pressed: true, repeat: false, modifiers: Modifiers::NONE,
        }]);
        assert!(app.folder_editor.draft.is_none());
        assert!(!matches!(events.try_recv(), Ok(Command::SaveFolder {..})));
    }

    #[test]
    fn dialog_context_create_modal_nested_cancel_and_real_save_request(){
        let ctx=Context::default();
        let mut app=RAyugramApp::isolated(&ctx);
        let (worker,mut events)=TelegramHandle::capture();
        app.worker=Some(worker);
        let id=-52;
        app.filter_dialogs.insert(id,test_filter_dialog(id));
        menu::apply(&mut app,id,menu::Choice::Create);
        let head=text(&ctx,&mut app,"Новая папка");
        assert!((head.left()-243.).abs()<=2. && (head.center().y-35.).abs()<=2.,"{head:?}");
        assert!(!app.show_settings);
        click(&ctx,&mut app,"Добавить чаты",PointerButton::Secondary);
        assert!(app.folder_editor.picker.is_none());
        click(&ctx,&mut app,"Добавить чаты",PointerButton::Primary);
        let title = text(&ctx,&mut app,"Чаты в папке");
        let count = text(&ctx,&mut app,"1 / 100");
        assert!((count.left() - title.right() - 9.).abs() <= 1. && (count.center().y - title.center().y).abs() <= 2.);
        app.account.premium = true;
        assert!(text(&ctx,&mut app,"1 / 200").right() <= 562.);
        click(&ctx,&mut app,"Группы",PointerButton::Primary);
        text(&ctx,&mut app,"1 / 200");
        let p=app.folder_editor.picker.as_ref().unwrap();
        assert!(p.draft.rules.groups);
        assert_eq!(p.draft.ids(Membership::Include),[id]);
        click(&ctx,&mut app,"Отмена",PointerButton::Primary);
        assert!(!app.folder_editor.draft.as_ref().unwrap().rules.groups);
        click(&ctx,&mut app,"Добавить чаты",PointerButton::Primary);
        click(&ctx,&mut app,"Группы",PointerButton::Primary);
        click(&ctx,&mut app,"Сохранить",PointerButton::Primary);
        assert!(app.folder_editor.draft.as_ref().unwrap().rules.groups);
        click(&ctx,&mut app,"Создать",PointerButton::Primary);
        assert!(app.folder_editor.name_error && !app.folder_editor.pending);
        frame(&ctx,&mut app,vec![]);
        frame(&ctx,&mut app,vec![Event::Text("Тест".into())]);
        click(&ctx,&mut app,"Создать",PointerButton::Primary);
        let mut sent=0;
        while let Ok(cmd)=events.try_recv(){
            if let Command::SaveFolder{request:FolderRequest::Save(draft),token,..}=cmd{
                assert!(app.folder_editor.owns(token));
                assert_eq!(draft.title,"Тест");
                assert!(draft.rules.groups);
                assert_eq!(draft.ids(Membership::Include),[id]);
                sent+=1;
            }
        }
        assert_eq!(sent,1);
    }

    #[test]
    fn failure_after_save_keeps_assigned_filter_and_rejects_stale_events(){
        let mut ed=Editor{token:49,pending:true,draft:Some(FolderEdit::new(None)),..Default::default()};
        ed.receive(48,Ok(Outcome::Saved));
        assert!(ed.pending && ed.draft.is_some());
        let mut filter=ChatFilter::default_filter();
        filter.id=36;
        ed.receive(49,Ok(Outcome::Exported(filter,Err("busy".into()))));
        assert!(!ed.pending);
        assert_eq!(ed.draft.as_ref().unwrap().original.as_ref().unwrap().id,36);
        assert_eq!(ed.error.as_deref(),Some("busy"));
        ed.receive(49,Ok(Outcome::Saved));
        assert!(ed.draft.is_some());
    }
}

#[test]
fn folder_peer_name_uses_the_editor_cache_and_never_exposes_a_raw_peer_key() {
    let ctx=egui::Context::default();
    let mut app=RAyugramApp::isolated(&ctx);
    let mut peer=crate::app::test_dialog(-1000000000042);
    assert_eq!(title(&app,peer.id),"");
    peer.title.clear();
    app.folder_peers.insert(peer.id,peer.clone());
    assert_eq!(title(&app,peer.id),"");
    peer.marks.inaccessible=true;
    app.folder_peers.insert(peer.id,peer.clone());
    assert_eq!(title(&app,peer.id),"Удалённый аккаунт");
    peer.marks.inaccessible=false;
    peer.title="Available".into();
    app.folder_peers.insert(peer.id,peer.clone());
    assert_eq!(title(&app,peer.id),"Available");
    peer.title="Updated".into();
    app.archived_chats.push(peer.clone());
    assert_eq!(title(&app,peer.id),"Updated");
    app.ayu.streamer_mode=true;
    assert_ne!(title(&app,peer.id),"Updated");
}
