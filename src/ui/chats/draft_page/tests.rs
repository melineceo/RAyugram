use super::*;
use crate::{model::WebPageContent,telegram::{Command,TelegramHandle},text::{entities::Entity,offsets::Utf16Range}};

const LINK:&str="https://test.example/preview";
fn ready()->RAyugramApp{
    let mut app=RAyugramApp::isolated(&egui::Context::default());
    app.account.id=94;
    app.selected_chat=Some(42);
    app.chats=vec![crate::app::test_dialog(42),crate::app::test_dialog(77)];
    app.ayu.improve_link_previews=false;
    app.set_composer_draft(42,LINK.to_owned());
    app
}
fn page(id:i64)->Box<WebPagePreview>{
    Box::new(WebPagePreview{id,above:false,force_small:None,safe:true,pending_until:None,
        data:Some(WebPageContent{url:LINK.into(),site:"Example".into(),title:"Title".into(),
            description:String::new(),image:None,video_poster:false,default_small:false,has_large_media:false})})
}
fn start(app:&mut RAyugramApp)->Target{
    let target=Target::new(app,42);
    synchronize(app,target,LINK);
    let entry=app.draft_pages.entries.get_mut(&target).unwrap();
    entry.request=Some((89,LINK.to_owned()));
    received(app,89,Ok(Some(page(101))));
    assert_eq!(app.draft_pages.entries[&target].active().unwrap().id,101);
    target
}
#[test]
fn draft_page_links_use_entities_utf16_protocols_and_actual_domains(){
    let mut msg=TextWithEntities::plain("😀 скрытый test.com (https://example.org/a(b)). test@actual.ru файл.txt v1.2 тест.рф t.me/one t.me/one");
    msg.entities.push(Entity::new(EntityKind::TextUrl{url:LINK.to_string()},Utf16Range::new(3,7)));
    msg.entities.push(Entity::new(EntityKind::Code,Utf16Range::new(11,8)));
    assert_eq!(links(&msg),[LINK,"https://example.org/a(b)","тест.рф","t.me/one"]);
    assert!(links(&TextWithEntities::plain("u@example.org http://localhost:3000/ 192.168.1.1 file.zipx abc.invalid my.exe")).is_empty());
    assert!(links(&TextWithEntities::plain("ftp://example.com https://name:pw@server.ru")).is_empty());
}
#[test]
fn draft_page_removed_sends_no_webpage_and_is_scoped_to_target(){
    let mut app=ready();
    let target=start(&mut app);
    let formatted=TextWithEntities::plain(LINK);
    assert!(toggle(&mut app));
    assert_eq!(outgoing(&app,42,&formatted),Some(Selection::Disabled));
    assert_eq!(outgoing(&app,77,&formatted),None);
    assert!(toggle(&mut app));
    assert!(app.draft_pages.entries[&target].active().is_some());
    assert!(toggle(&mut app));
    let (handle,mut rx)=TelegramHandle::capture();
    app.worker=Some(handle);
    app.send_message(42,LINK.into());
    assert!(matches!(rx.try_recv().unwrap(),Command::SendMessage{chat_id:42,preview:Some(Selection::Disabled),..}));
    app.auth_generation+=1;
    assert_eq!(outgoing(&app,42,&formatted),None);
}
#[test]
fn draft_page_edit_respects_initial_suppression_on_existing_messages(){
    let mut app=ready();
    let mut message=crate::ui::chats::tests::text_message(14);
    message.text=LINK.into();
    message.formatted=TextWithEntities::plain(LINK);
    message.web_page=None;
    app.compose_message=Some((42,message,crate::app::ComposeMode::Edit));
    let target=Target::new(&app,42);
    synchronize(&mut app,target,LINK);
    assert!(app.draft_pages.entries[&target].removed);
    let (handle,mut rx)=TelegramHandle::capture();
    app.worker=Some(handle);
    app.send_message(42,format!("{LINK} test"));
    assert!(matches!(rx.try_recv().unwrap(),Command::EditMessage{chat_id:42,message_id:14,preview:Some(Selection::Disabled),..}));
}
#[test]
fn draft_page_late_result_cannot_replace_new_link_or_keep_a_deleted_page(){
    let mut app=ready();
    let target=start(&mut app);
    app.draft_pages.updated(101,None);
    assert!(app.draft_pages.entries[&target].active().is_none());
    app.draft_pages.entries.get_mut(&target).unwrap().request=Some((2,LINK.into()));
    synchronize(&mut app,target,"https://new.example/test");
    received(&mut app,2,Ok(Some(page(101))));
    assert!(app.draft_pages.entries[&target].loaded.is_empty());
    let s=app.draft_pages.entries.get_mut(&target).unwrap();
    let mut pending=page(99);
    pending.data=None;
    pending.pending_until=Some(20);
    s.loaded.insert(s.links[0].clone(),Some(pending));
    app.draft_pages.updated(99,page(99).data.as_ref());
    assert!(app.draft_pages.entries[&target].active().unwrap().data.is_some());
    synchronize(&mut app,target,"");
    assert!(!app.draft_pages.entries.contains_key(&target));
}
#[test]
fn draft_page_manual_options_are_carried_by_the_scheduled_send_command(){
    let mut app=ready();
    let target=start(&mut app);
    let d=app.draft_pages.entries.get_mut(&target).unwrap();
    d.chosen=Some(LINK.to_string());
    let msg=d.loaded.get_mut(LINK).unwrap().as_mut().unwrap();
    msg.above=true;msg.force_small=Some(false);
    let (handle,mut rx)=TelegramHandle::capture();
    app.worker=Some(handle);
    app.send_draft_text(42,LINK.into(),Some(true),Some(2_000_000_000),Some(86400));
    let Command::SendMessage{preview:Some(Selection::Show{url,above,small}),schedule_date:Some(date),silent,repeat:Some(repeat),..}=rx.try_recv().unwrap() else{panic!()};
    assert_eq!(url,LINK);
    assert!(above&&silent);
    assert_eq!(small,Some(false));
    assert_eq!(repeat,86400);
    assert_eq!(date.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(),2_000_000_000);
}

#[test]
fn draft_page_options_use_actual_pointer_and_preserve_original_on_escape(){
    use egui::{Key,PointerButton,Event,Modifiers};
    let mut app=ready();
    let ctx=app.context.clone();
    app.histories.entry(42).or_default().initialized=true;
    let target=start(&mut app);
    let frame=|app:&mut RAyugramApp,events| {
        let mut output=ctx.run_ui(egui::RawInput{
            screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(900.,650.))),events,..Default::default()
        },|ui|show_main_with_attach_callbacks(app,ui,AttachCallbacks::default()));
        output.textures_delta.clear();
        output.shapes.into_iter().filter_map(|s|match s.shape {
            egui::Shape::Text(t)=>Some((t.galley.text().to_owned(),t.pos+t.galley.size()*0.5)),_=>None
        }).collect::<HashMap<_,_>>()
    };
    let click=|app:&mut RAyugramApp,name:&str,button|{
        frame(app,vec![]);
        let labels=frame(app,vec![]);
        let pos=*labels.get(name).unwrap_or_else(||panic!("missing {name} {labels:?}"));
        frame(app,vec![Event::PointerMoved(pos)]);
        for pressed in [true,false]{
            frame(app,vec![Event::PointerButton{pos,button,pressed,modifiers:Modifiers::NONE}]);
        }
        frame(app,vec![]);
    };
    let up=tr("lng_link_move_up","Переместить вверх");
    click(&mut app,"Example",PointerButton::Secondary);
    assert!(app.draft_pages.edit.is_none());
    click(&mut app,"Example",PointerButton::Primary);
    click(&mut app,up,PointerButton::Primary);
    assert!(app.draft_pages.edit.as_ref().unwrap().page.above);
    for pressed in [true,false]{
        frame(&mut app,vec![Event::Key{key:Key::Escape,physical_key:None,pressed,modifiers:Modifiers::NONE,repeat:false}]);
    }
    assert!(app.draft_pages.edit.is_none());
    assert!(!app.draft_pages.entries[&target].active().unwrap().above);
    assert_eq!(app.selected_chat,Some(42));
    click(&mut app,"Example",PointerButton::Primary);
    click(&mut app,up,PointerButton::Primary);
    click(&mut app,"Сохранить",PointerButton::Primary);
    assert!(app.draft_pages.entries[&target].active().unwrap().above);
    click(&mut app,"Example",PointerButton::Primary);
    click(&mut app,tr("lng_link_remove","Убрать предпросмотр"),PointerButton::Primary);
    assert!(app.draft_pages.entries[&target].removed);
    assert_eq!(app.composer_draft(42),LINK);
}
