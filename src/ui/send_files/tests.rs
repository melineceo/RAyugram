use super::*;
use egui::{Event,PointerButton,Pos2};

struct Harness{
    app:App,ctx:egui::Context,time:f64,labels:Vec<(String,Pos2)>,
}
fn photo()->Item{Item::from_image(image::RgbaImage::from_pixel(240,375,image::Rgba([10,20,90,255])))}
impl Harness{
    fn new()->Self{
        let ctx=egui::Context::default();
        let mut app=App::isolated(&ctx);
        app.account.id=7;
        app.auth_generation=11;
        app.chats.push(crate::app::test_dialog(13));
        app.selected_chat=Some(13);
        app.drafts.insert(13,"черновик".into());
        let t=target(&app,13).unwrap();
        apply_loaded(&mut app,t,Task::Open(Some(true)),Ok(Loaded::Files(vec![photo()])));
        let mut h=Self{app,ctx,time:0.,labels:Vec::new()};
        h.settle();
        h
    }
    fn frame(&mut self,events:Vec<Event>){
        self.time+=0.1;
        let mut result=self.ctx.run_ui(egui::RawInput{
            screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(1252.,672.))),time:Some(self.time),
            events,..Default::default()},|ui|show(ui,&mut self.app));
        result.textures_delta.clear();
        self.labels=result.shapes.into_iter().filter_map(|s|if let egui::Shape::Text(t)=s.shape{
            Some((t.galley.job.text.clone(),t.pos+t.galley.size()*0.5))}else{None}).collect();
    }
    fn settle(&mut self){for _ in 0..4{self.frame(Vec::new());}}
    fn hit(&mut self,pos:Pos2,button:PointerButton){
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true,false]{
            self.frame(vec![Event::PointerMoved(pos),Event::PointerButton{pos,button,pressed,modifiers:Default::default()}]);
        }
        self.settle();
    }
    fn find(&self,what:&str)->Pos2{
        self.labels.iter().rev().find(|(s,_)|s==what).unwrap_or_else(||panic!("{what} missing in {:?}",self.labels)).1
    }
    fn click(&mut self,text:&str){self.hit(self.find(text),PointerButton::Primary);}
    fn escape(&mut self){
        for pressed in [true,false]{
            self.frame(vec![Event::Key{key:egui::Key::Escape,physical_key:None,pressed,repeat:false,modifiers:Default::default()}]);
        }
        self.settle();
    }
    fn form(&self)->&Form{self.app.attachments.form.as_deref().unwrap()}
    fn closed(&self){
        assert!(self.app.attachments.form.is_none()&&self.app.sending.is_empty()&&self.app.worker.is_none());
        assert_eq!(draft(&self.app,13),"черновик");
    }
}

#[test]
fn no_upload_without_confirmation_and_picker_never_follows_chat_or_account(){
    let mut h=Harness::new();
    assert!(!h.app.sending.contains(&13)&&h.app.worker.is_none());
    let t=h.form().target;
    h.app.selected_chat=Some(15);
    h.settle();
    apply_loaded(&mut h.app,t,Task::Open(None),Ok(Loaded::Files(vec![photo()])));
    h.closed();
    h.app.selected_chat=Some(13);
    h.app.account.id=8;
    apply_loaded(&mut h.app,t,Task::Open(None),Ok(Loaded::Files(vec![photo()])));
    h.closed();
    h.app.account.id=7;
    h.app.auth_generation+=1;
    apply_loaded(&mut h.app,t,Task::Open(None),Ok(Loaded::Files(vec![photo()])));
    h.closed();
}
#[test]
fn photo_right_click_and_escape_only_pop_the_innermost_layer(){
    let mut h=Harness::new();
    let title=h.find("Отправить изображение");
    h.hit(pos2(626.,title.y+155.),PointerButton::Secondary);
    h.find("Заменить вложение");
    h.find("Редактировать фото");
    h.click("Скрыть под спойлер");
    assert!(h.form().items[0].spoiler);
    h.hit(h.find("Отправить"),PointerButton::Secondary);
    h.find("Отправить без звука");
    h.find("Отправить позже");
    h.escape();
    assert!(!egui::Popup::is_any_open(&h.ctx));
    assert!(h.form().items[0].spoiler);
    h.escape();h.closed();
}
#[test]
fn document_rename_caption_and_schedule_cancel_restore_the_unsent_draft(){
    let mut h=Harness::new();
    let settings=h.app.settings.send_files;
    h.click("Отправить как файл");
    assert!(!h.form().way.photos);
    h.click("Запомнить выбор");
    let title=h.find("Отправить изображение");
    h.hit(pos2(576.,title.y+65.),PointerButton::Secondary);
    h.find("Изменить подпись");
    h.click("Переименовать файл");
    assert!(matches!(h.form().dialog,Some(Dialog::Rename(..))));
    h.frame(vec![Event::Text("photo2".into())]);
    h.click("Сохранить");
    assert_eq!(h.form().items[0].name,"photo2.png");
    h.hit(h.find("Отправить"),PointerButton::Secondary);
    h.click("Отправить позже");
    assert!(matches!(h.form().dialog,Some(Dialog::Schedule(..))));
    h.escape();
    assert!(h.form().dialog.is_none());
    h.click("Отмена");
    h.closed();
    assert_eq!(h.app.settings.send_files,settings);
}
#[test]
fn grouped_photos_have_a_two_pixel_seam_and_only_the_first_caption(){
    let mut h=Harness::new();
    let t=h.form().target;
    let small=Item::from_image(image::RgbaImage::new(1,1));
    apply_loaded(&mut h.app,t,Task::Append,Ok(Loaded::Files(vec![small])));
    h.settle();
    h.find("Выбрано 2 изображения");
    let grid=crate::ui::chats::album::Grid::attachment(&[0.64,1.]);
    assert_eq!(grid.size,vec2(308.,186.));
    assert_eq!(grid.cells[1].left()-grid.cells[0].right(),2.);
    let b=h.form().build(&h.app,Options{silent:Some(true),..Default::default()},false).unwrap();
    assert_eq!(b.items[0].caption.text,"черновик");
    assert_eq!(b.items[1].caption.text,"");
    assert!(b.silent);
    h.click("Группировать");
    let b=h.form().build(&h.app,Default::default(),false).unwrap();
    assert_eq!(b.items[0].caption.text,"");
    assert_eq!(b.items[1].caption.text,"черновик");
    h.click("Отмена");h.closed();
}
#[test]
fn editor_escape_retains_preview_and_a_failed_upload_never_overwrites_newer_input(){
    let mut h=Harness::new();
    let t=h.form().target;
    let original=(*h.form().items[0].preview.clone().unwrap()).clone();
    apply_loaded(&mut h.app,t,Task::Edit(0),Ok(Loaded::Editor(original)));
    h.settle();
    h.find("Готово");
    h.escape();
    assert!(h.form().dialog.is_none());
    h.click("Отмена");
    h.closed();
    h.app.sending.insert(13);
    h.app.drafts.insert(13,"более новый текст".into());
    finished(&mut h.app,t,false,"подпись".into(),Err("обрыв".into()));
    assert_eq!(draft(&h.app,13),"более новый текст");
    assert!(h.app.sending.is_empty());
    assert_eq!(h.app.global_error.as_deref(),Some("обрыв"));
}

#[test]
fn explorer_read_opens_the_real_confirmation_and_escape_keeps_the_draft(){
    let mut h=Harness::new();
    h.app.attachments=Default::default();
    let mut files=vec![std::env::current_dir().unwrap().join("Cargo.toml")];
    assert!(!from_shell(&mut h.app,14,&mut files));
    assert_eq!(files.len(),1);
    assert!(from_shell(&mut h.app,13,&mut files));
    assert!(files.is_empty()&&h.app.attachments.active());
    let load=h.app.attachments.loading.take().unwrap();
    let result=load.receiver.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    apply_loaded(&mut h.app,load.target,load.task,result);
    h.settle();
    assert_eq!(h.form().items.len(),1);
    assert_eq!(h.form().items[0].name,"Cargo.toml");
    assert_eq!(h.form().caption,"черновик");
    assert!(h.app.sending.is_empty());
    h.frame(vec![Event::Key{key:egui::Key::Escape,pressed:true,physical_key:None,repeat:false,modifiers:Default::default()}]);
    h.settle();
    assert!(!h.app.attachments.active());
    assert!(h.app.sending.is_empty()&&h.app.worker.is_none());
    assert_eq!(h.app.drafts[&13],"черновик");
}

#[test]
fn gif_caption_does_not_upload_on_menu_editor_or_escape(){
    use crate::telegram::{stickers::{self,video},TelegramHandle};
    let mut h=Harness::new();
    let to=h.form().target;
    h.app.attachments.form=None;
    let (worker,mut rx)=TelegramHandle::capture();
    h.app.worker=Some(worker);
    gif::open(&mut h.app,to,stickers::test_item(89));
    let Command::PrepareGif{reply,..}=rx.try_recv().unwrap()else{panic!("not a preview")};
    let original=include_bytes!("../stories/test-h264.mp4");
    let mut media=video::decode(original,160).unwrap();
    media.width=960;media.height=480;
    assert!(reply.send(Some((original.to_vec(),media))).is_ok());
    h.settle();
    let title=h.find("Отправить GIF с подписью");
    let frame=pos2(626.,title.y+80.);
    h.hit(frame,PointerButton::Secondary);
    h.find("Изменить GIF");
    h.click("Скрыть под спойлер");
    assert!(h.form().items[0].spoiler);
    h.hit(frame,PointerButton::Primary);
    h.find("360p");h.find("Исходное");h.find("Готово");
    h.escape();
    assert!(h.form().items[0].spoiler);
    let send=h.find("Отправить");
    h.hit(send,PointerButton::Secondary);
    h.find("Отправить без звука");h.click("Отправить позже");
    assert!(matches!(h.form().dialog,Some(Dialog::Schedule(..))));
    h.escape();
    h.click("Отмена");
    assert!(rx.try_recv().is_err());
    h.app.worker=None;
    h.closed();
}

#[test]
fn gif_send_keeps_caption_and_spoiler_and_cancel_never_overwrites_a_newer_draft(){
    use crate::telegram::{stickers,TelegramHandle};
    let mut h=Harness::new();
    let to=h.form().target;
    h.app.attachments.form=None;
    let (worker,mut rx)=TelegramHandle::capture();
    h.app.worker=Some(worker);
    for next in [None,Some("новая запись")]{
        gif::open(&mut h.app,to,stickers::test_item(89));
        assert!(matches!(rx.try_recv(),Ok(Command::PrepareGif{..})));
        h.settle();
        h.app.attachments.form.as_mut().unwrap().caption="новая подпись".into();
        if let Some(next)=next{h.app.set_composer_draft(13,next.into());}
        h.click("Отмена");
        assert_eq!(draft(&h.app,13),next.unwrap_or("новая подпись"));
        assert!(rx.try_recv().is_err());
    }
    gif::open(&mut h.app,to,stickers::test_item(89));
    assert!(matches!(rx.try_recv(),Ok(Command::PrepareGif{..})));
    h.settle();
    h.app.attachments.form.as_mut().unwrap().items[0].spoiler=true;
    h.click("Отправить");
    let Command::SendAttachments(batch)=rx.try_recv().unwrap()else{panic!("caption was not submitted")};
    assert_eq!(batch.target,to);
    assert_eq!(batch.items[0].caption.text,"новая запись");
    assert!(batch.items[0].spoiler);
    assert_eq!(draft(&h.app,13),"");
}
