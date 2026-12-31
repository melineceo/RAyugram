//! HistoryWidget::refreshAttachBotsMenu, InlineBots::MakeAttachBotsMenu
//! and lib_ui's InnerDropdown event filter.
use super::{AttachCallbacks,Chat,ChatKind, MainAction, RAyugramApp,menu_row,popup_frame,palette_color};
use crate::{telegram::attachments::Restrictions,ui::{assets::MenuIcon,channel_settings::Mode,channel_tools}};
use eframe::egui::{self,FontId,Response,Popup,Rect,vec2};
use crate::telegram::settings_security::labels::tr;
use std::time::Duration;

#[derive(Debug,Clone,Copy,PartialEq,Eq)]
enum Entry {Photo, Document, Poll, Tasks, Article}
impl Entry {
    fn label(self)->&'static str{
        match self{
            Self::Photo=>tr("lng_attach_photo_or_video","Фото или видео"),
            Self::Document=>tr("lng_attach_document","Документ"),
            Self::Poll=>tr("lng_polls_menu_item","Опрос"),
            Self::Tasks=>tr("lng_todo_menu_item","Список задач"),
            Self::Article=>tr("lng_article_menu_item","Статья"),
        }
    }
}
fn entries(chat:&Chat,premium:bool,restrictions:Restrictions,allow:AttachCallbacks)->Vec<Entry>{
    let mut result=vec![];
    if allow.photo.is_some()&&!restrictions.photos{result.push(Entry::Photo);}
    if allow.document.is_some()&&!restrictions.all_files(){result.push(Entry::Document);}
    let private=matches!(chat.kind,ChatKind::Private|ChatKind::Saved);
    let can_poll=if private{chat.kind==ChatKind::Saved||chat.bot&&!restrictions.polls&&!matches!(chat.id,333000|777000|1271266957|489000)}
        else{!chat.direct_messages&&!restrictions.polls};
    if can_poll{result.push(Entry::Poll);}
    if premium&&!chat.direct_messages&&!chat.broadcast&&(private||can_poll){
        result.push(Entry::Tasks);
    }
    result
}

#[derive(Default,Clone,Copy)]
struct Hover{
    over_button:bool,
    entered_menu:bool,
    last_inside:f64,
    remove:Option<(i64,egui::Pos2)>,
}

pub(super) fn forms(chat:&Chat,premium:bool,r:Restrictions)->(bool,bool){
    let list=entries(chat,premium,r,AttachCallbacks::default());
    (list.contains(&Entry::Poll), list.contains(&Entry::Tasks))
}

pub(super) fn show(app:&RAyugramApp,chat:&Chat,response:&Response,callbacks:AttachCallbacks,actions:&mut Vec<MainAction>){
    let response=response.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    let ctx=&response.ctx;
    let id=Popup::default_response_id(&response);
    // ComposeControls::updateAttachBotsMenu only installs the dropdown
    // in normal history. Scheduled forms are reached from the top bar.
    if app.scheduled.active(chat.id) {
        if Popup::is_id_open(ctx,id){Popup::close_id(ctx,id);}
        if response.clicked(){actions.push(MainAction::Attach(chat.id));}
        return;
    }
    let pointer=ctx.pointer_hover_pos();
    let now=ctx.input(|i|i.time);
    let mut hover=ctx.data(|d|d.get_temp::<Hover>(id)).unwrap_or_default();
    let enters=response.hovered()&&!hover.over_button;
    hover.over_button=response.hovered();
    let open=Popup::is_id_open(ctx,id);
    let hover_menu=app.ayu.show_attach_popup;
    let can_show=hover_menu && (enters || response.secondary_clicked()) && !Popup::is_any_open(ctx);
    let click=response.clicked() && (!open||hover.remove.is_none());
    if !open&&!click&&!can_show{
        if response.hovered()||ctx.data(|d|d.get_temp::<Hover>(id).is_some()){
            ctx.data_mut(|d|d.insert_temp(id,hover));
        }
        return;
    }
    let restrictions=channel_tools::menu_rights(app,chat.id).map(|r|r.attachments)
        .or_else(|| app.filter_dialogs.get(&chat.id).map(|d|d.private_attachments)).unwrap_or_default();
    let mut entries=entries(chat,app.account.premium,restrictions,callbacks);
    if !restrictions.other && crate::ui::article::from_attachment_menu(app,chat.id) {
        entries.push(Entry::Article);
    }
    let bots=app.extras.attach.items.iter()
        .filter(|item|!restrictions.inline&&item.matches(chat));
    if click && (open||hover_menu||entries.is_empty()&&bots.clone().next().is_none()){
        Popup::close_id(ctx,id);
        actions.push(MainAction::Attach(chat.id));
        ctx.data_mut(|d|d.insert_temp(id,hover));
        return;
    }
    if entries.is_empty()&&bots.clone().next().is_none(){
        Popup::close_id(ctx,id);
        return;
    }
    if !open{
        hover.entered_menu=false;
        hover.remove=None;
        hover.last_inside=now;
        Popup::open_id(ctx,id);
    }
    let width=ctx.fonts_mut(|fonts|{
        entries.iter().map(|e|e.label()).chain(bots.clone().map(|b|b.bot.title.as_str())).map(|text|
            fonts.layout_no_wrap(text.to_string(),FontId::proportional(13.),palette_color("windowFg")).size().x+71.
        ).fold(169.,f32::max).ceil()
    });
    let anchor=response.rect.left_top()+vec2(8.,-10.);
    if hover.remove.is_some() && ctx.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape)){
        hover.remove=None;
        hover.last_inside=now;
    }
    let locked=hover.remove.is_some();
    let shown=Popup::menu(&response).open_memory(None).at_position(anchor)
        .close_behavior(if locked||response.hovered()&&hover_menu{egui::PopupCloseBehavior::IgnoreClicks}else{egui::PopupCloseBehavior::CloseOnClickOutside})
        .width(width).align(egui::RectAlign::TOP_START).gap(0.)
        .frame(popup_frame().inner_margin(egui::Margin::symmetric(0,6)))
        .show(|ui|{
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y=0.;
            for e in entries{
                let icon=match e{
                    Entry::Photo=>Some(crate::ui::appearance::source_texture(ui,include_bytes!(
                        "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/image.png"))),
                    Entry::Document=>Some(crate::ui::appearance::source_texture(ui,include_bytes!(
                        "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/file.png"))),
                    Entry::Poll=>app.assets.menu.get(&MenuIcon::Poll).cloned(),
                    Entry::Tasks=>app.assets.menu.get(&MenuIcon::Checklist).cloned(),
                    Entry::Article=>{
                        let id=egui::Id::unique("attach-article-icon");
                        Some(ui.ctx().data(|d|d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(||{
                            let icon=crate::ui::assets::load_svg_mask(ui.ctx(),"attach-article",include_bytes!(
                                "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/article_rich.svg"),48);
                            ui.ctx().data_mut(|d|d.insert_temp(id,icon.clone()));
                            icon
                        }))
                    }
                };
                let hit=menu_row(ui,icon.as_ref(),e.label(),palette_color("windowFg"));
                if !locked&&(hit.clicked()||hit.secondary_clicked()){
                    actions.push(match e{
                        Entry::Photo=>MainAction::AttachPhoto(chat.id,callbacks.photo.unwrap()),
                        Entry::Document=>MainAction::AttachDocument(chat.id,callbacks.document.unwrap()),
                        Entry::Poll=>MainAction::AttachForm(Box::new(chat.clone()),Mode::Poll),
                        Entry::Tasks=>MainAction::AttachForm(Box::new(chat.clone()),Mode::Checklist),
                        Entry::Article=>MainAction::AttachArticle(chat.id),
                    });
                    ui.close();
                }
            }
            let mut context=false;
            for item in bots{
                let bot=&item.bot;
                let icon=app.extras.attach.icons.get(&bot.id);
                let hit=menu_row(ui,icon,&bot.title,palette_color("windowFg"));
                if !locked && hit.secondary_clicked() && let Some(p)=hit.interact_pointer_pos(){
                    hover.remove=Some((bot.id,p+vec2(5.,0.)));
                }
                if let Some((target,p))=hover.remove && target==bot.id{
                    let mut active=true;
                    let popup=Popup::menu(&hit).id(id.with(("remove",target))).at_position(p)
                        .align(egui::RectAlign::BOTTOM_START).open_bool(&mut active);
                    crate::ui::extras::attach::show_remove(app,bot,popup);
                    context=active;
                    if !active{ui.close();}
                }
                if !locked&&hit.clicked(){
                    actions.push(MainAction::Bot(super::bot_keyboard::launch_attached(app,chat.id,item)));
                    ui.close();
                }
            }
            if !context{hover.remove=None;}
            context
        });
    if let Some(shown)=shown{
        if shown.inner{hover.last_inside=now;ctx.data_mut(|d|d.insert_temp(id,hover));return}
        let bounds=shown.response.rect;
        // The visible gap belongs to the panel's transparent shadow.
        let bridge=Rect::from_min_max(bounds.left_bottom()-vec2(10.,0.),response.rect.right_top()+vec2(10.,0.));
        if pointer.is_some_and(|p|bounds.contains(p)){hover.entered_menu=true;}
        if hover.over_button||pointer.is_some_and(|p|bounds.contains(p)||bridge.contains(p)){
            hover.last_inside=now;
        }else if hover_menu||hover.entered_menu{
            let delay=if hover.entered_menu{0.3}else{0.};
            let remaining=delay-(now-hover.last_inside);
            if remaining<=0.{Popup::close_id(ctx,id);ctx.request_repaint();}
            else{ctx.request_repaint_after(Duration::from_secs_f64(remaining));}
        }
    }
    ctx.data_mut(|d|d.insert_temp(id,hover));
}

#[cfg(test)]
mod tests{
    use super::*;
    use egui::{Event,Pos2,PointerButton,Sense,pos2};
    use crate::app::test_dialog;
    fn allow()->AttachCallbacks{
        AttachCallbacks{photo:Some(|_,_|panic!("native picker must not run in unit tests")),
            document:Some(|_,_|panic!("no upload"))}
    }

    #[test]
    fn menu_availability_tracks_peer_type_premium_and_send_rights(){
        let mut chat=test_dialog(-18);
        chat.kind=ChatKind::Group;
        chat.forum=true;
        let all=Restrictions::default();
        use Entry::*;
        assert_eq!(&entries(&chat,true,all,allow())[..4],&[Photo,Document,Poll,Tasks]);
        assert!(!entries(&chat,false,all,allow()).contains(&Tasks));
        let ban=Restrictions{photos:true,polls:true,..all};
        assert_eq!(entries(&chat,true,ban,allow()),[Document]);
        chat.kind=ChatKind::Channel;
        chat.broadcast=true;
        assert_eq!(entries(&chat,true,all,allow()),[Photo,Document,Poll]);
        chat.direct_messages=true;
        assert_eq!(entries(&chat,true,all,allow()),[Photo,Document]);
        let mut user=test_dialog(123);
        assert_eq!(entries(&user,true,all,allow()),[Photo,Document,Tasks]);
        user.bot=true;
        assert!(entries(&user,false,all,allow()).contains(&Poll));
        assert!(!entries(&user,true,ban,allow()).contains(&Poll));
        user.kind=ChatKind::Saved;
        assert!(entries(&user,false,all,allow()).contains(&Poll));
    }

    struct Harness{
        ctx:egui::Context,app:RAyugramApp,clock:f64,items:Vec<(String,Pos2)>,actions:Vec<MainAction>
    }
    const CENTER:Pos2=pos2(444.,648.);
    impl Harness{
        fn new(hover:bool)->Self{
            let ctx=egui::Context::default();
            let mut app=RAyugramApp::isolated(&ctx);
            app.ayu.show_attach_popup=hover;
            app.account.premium=true;
            let mut h=Self{ctx,app,clock:0.,items:vec![],actions:vec![]};
            h.settle();
            h
        }
        fn settle(&mut self){for _ in 0..4{self.frame(vec![]);}}
        fn frame(&mut self,events:Vec<Event>){
            self.clock+=0.05;
            let mut chat=test_dialog(-13);
            chat.kind=ChatKind::Group;
            let mut out=self.ctx.run_ui(egui::RawInput{events,time:Some(self.clock),screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(1252.,672.))),..Default::default()},|ui|{
                let response=ui.interact(Rect::from_center_size(CENTER,vec2(44.,46.)),egui::Id::unique("test-clip"),Sense::click());
                show(&self.app,&chat,&response,allow(),&mut self.actions);
            });
            out.textures_delta.clear();
            self.items=out.shapes.into_iter().filter_map(|item|if let egui::Shape::Text(text)=item.shape{
                Some((text.galley.job.text.clone(),text.pos+text.galley.size()*0.5))
            }else{None}).collect();
        }
        fn hover(&mut self,pos:Pos2){self.frame(vec![Event::PointerMoved(pos)]);self.settle();}
        fn click(&mut self,pos:Pos2,button:PointerButton){
            self.hover(pos);
            for pressed in [true,false]{
                self.frame(vec![Event::PointerButton{pos,button,pressed,modifiers:Default::default()}]);
            }
            self.settle();
        }
    }
    #[test]
    fn article_menu_uses_the_same_access_check_as_the_shortcut(){
        let mut h=Harness::new(true);
        let mut chat=test_dialog(-13);
        chat.kind=ChatKind::Group;
        h.app.account.id=42;
        h.app.article_limits.enabled=true;
        h.app.selected_chat=Some(chat.id);
        h.app.chats=vec![chat];
        h.click(CENTER,PointerButton::Secondary);
        let point=h.items.iter().find(|(label,_)|label=="Статья").expect("article visible").1;
        h.click(point,PointerButton::Primary);
        assert!(matches!(h.actions.as_slice(),[MainAction::AttachArticle(-13)]));
        h.app.article_limits.enabled=false;
        h.hover(CENTER);
        assert!(!h.items.iter().any(|(label,_)|label=="Статья"));
    }
    #[test]
    fn hover_presents_choices_and_either_button_on_menu_rows_runs_one_action(){
        use PointerButton::*;
        for (index,button) in [(0,Primary),(1,Secondary),(2,Secondary),(3,Primary)]{
            let mut h=Harness::new(true);
            h.hover(CENTER);
            assert_eq!(h.items.iter().map(|x|x.0.as_str()).collect::<Vec<_>>(),["Фото или видео","Документ","Опрос","Список задач"]);
            assert!(h.items.windows(2).all(|w|(w[1].1.y-w[0].1.y-34.).abs()<1.));
            assert!(h.actions.is_empty());
            h.click(h.items[index].1,button);
            assert_eq!(h.actions.len(),1);
            match h.actions.pop().unwrap(){
                MainAction::AttachPhoto(-13,_)=>assert_eq!(index,0),
                MainAction::AttachDocument(-13,_)=>assert_eq!(index,1),
                MainAction::AttachForm(_,Mode::Poll)=>assert_eq!(index,2),
                MainAction::AttachForm(_,Mode::Checklist)=>assert_eq!(index,3),
                _=>panic!("unexpected action")
            }
            assert!(h.items.is_empty());
        }
    }
    #[test]
    fn bot_hover_never_launches_a_webview_and_right_click_exposes_only_remove(){
        use crate::telegram::extras::{Bot,attach::Attachment};
        use grammers_tl_types::enums as e;
        let mut h=Harness::new(true);
        h.app.extras.attach.items.push(Attachment{bot:Bot{id:51,title:"Example".into(),
            input:e::InputUser::UserSelf,disclaimer:false},peers:vec![e::AttachMenuPeerType::Chat],inactive:false,write:false});
        h.hover(CENTER);
        let item=h.items.iter().find(|(title,_)|title=="Example").unwrap().1;
        h.hover(item);
        assert!(h.actions.is_empty());
        h.click(item,PointerButton::Secondary);
        assert!(h.actions.is_empty()&&h.app.extras.apps.is_empty());
        let remove=h.items.iter().find(|(title,_)|title=="Убрать из меню").expect("nested action").1;
        assert!(h.items.iter().any(|(title,_)|title=="Example"));
        h.hover(remove);
        h.settle();
        assert!(h.items.iter().any(|(title,_)|title=="Убрать из меню"));
        h.hover(item);
        h.frame(vec![Event::Key{key:egui::Key::Escape,pressed:true,repeat:false,modifiers:Default::default(),physical_key:None}]);
        h.settle();
        assert!(h.items.iter().any(|(title,_)|title=="Example"));
        assert!(!h.items.iter().any(|(title,_)|title=="Убрать из меню"));
        assert!(h.actions.is_empty());
        h.click(item,PointerButton::Primary);
        assert!(matches!(&h.actions[..],[MainAction::Bot(_)]));
    }

    #[test]
    fn primary_click_and_escape_preserve_the_selected_send_mode(){
        let mut h=Harness::new(true);
        h.click(CENTER,PointerButton::Primary);
        assert!(matches!(&h.actions[..],[MainAction::Attach(-13)]));
        assert!(h.items.is_empty());
        let mut h=Harness::new(false);
        h.hover(CENTER);
        assert!(h.items.is_empty());
        h.click(CENTER,PointerButton::Primary);
        assert!(!h.items.is_empty());
        h.frame(vec![Event::Key{key:egui::Key::Escape,pressed:true,repeat:false,modifiers:Default::default(),physical_key:None}]);
        h.settle();
        assert!(h.items.is_empty()&&h.actions.is_empty());
    }
}
