//! The compose field keeps its own draft until the send box is confirmed.
//! In particular, returning from a native picker never implies permission to upload.
use crate::{
    app::{RAyugramApp as App, ComposeMode},
    telegram::{Command,attachments::{self,Album,Batch,Item,Kind,Target,Way}},
    text::composer::DraftEmoji,
    ui::{calls::join,forwarding::{Options,schedule},media_view::editor,theme::{color,semibold}},
};
use eframe::egui::{self,Align2,Color32,FontId,Rect,Sense,Vec2,vec2,pos2};
use std::{path::PathBuf,sync::mpsc,time::{Duration,Instant}};

macro_rules! mask {
    ($ui:expr,$name:literal) => {
        crate::ui::appearance::source_texture($ui,include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),
            "/.upstream/AyuGramDesktop/Telegram/Resources/icons/",$name,".png")))
    }
}

macro_rules! svg {
    ($ui:expr,$name:literal) => {{
        let size=(24.0*$ui.ctx().pixels_per_point()).ceil() as u32;
        let id=egui::Id::unique(("files-svg",$name,size));
        let cached=$ui.ctx().data(|d|d.get_temp::<egui::TextureHandle>(id));
        cached.unwrap_or_else(||{
            let value=crate::ui::assets::load_svg_mask($ui.ctx(),$name,
                include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),
                "/.upstream/AyuGramDesktop/Telegram/Resources/icons/",$name,".svg")),size);
            $ui.ctx().data_mut(|d|d.insert_temp(id,value.clone()));
            value
        })
    }}
}

mod view;
pub(in crate::ui) mod welcome;
mod preview;
pub(super) mod gif;

#[derive(Default)]
pub(crate) struct State{
    form:Option<Box<Form>>,
    loading:Option<Load>,
}

impl State {
    pub(crate) fn active(&self)->bool{self.form.is_some()||self.loading.is_some()}
}

struct Load{
    target:Target,
    task:Task,
    receiver:mpsc::Receiver<Result<Loaded,String>>,
}

enum Loaded{Cancel,Files(Vec<Item>),Editor(egui::ColorImage)}

#[derive(Clone,Copy)]
enum Task{Open(Option<bool>),Append,Replace(usize),Edit(usize)}

struct Form{
    welcome:bool,
    target:Target,
    original:String,
    caption:String,
    emoji:DraftEmoji,
    focus:bool,
    items:Vec<Item>,
    initial:Way,
    way:Way,
    remember:bool,
    invert:bool,
    override_photos:Option<bool>,
    dialog:Option<Dialog>,
    preview:preview::Preview,
    saved:Option<Box<gif::Saved>>,
    error:Option<(String,Instant)>,
}

enum Dialog{
    Rename(usize,String,bool),
    Caption(usize,String,bool),
    Editor(usize,Box<editor::Editor>),
    Schedule(schedule::When,bool),
}

#[derive(Default, Clone, Copy)]
enum Action{
    #[default] None,
    Cancel,
    Load(Task),
    Remove(usize),
    Rename(usize),
    Caption(usize),
    Schedule,
    Submit(Options,bool),
}

pub(crate) fn draft(app:&App,chat:i64)->&str{
    app.composer_draft(chat)
}

pub(super) fn target(app:&App,chat:i64)->Option<Target>{
    if super::channel_tools::welcoming(app,chat) { return None; }
    if app.account.id<=0||app.signing_out||app.sending.contains(&chat)||!app.forum_writable(chat){return None}
    let direct=app.composer_direct(chat).ok()?.map(|(id,_)|id);
    if let Some(discussion)=app.discussion(chat){
        if !discussion.target.as_ref().is_some_and(|d|d.writable){return None}
    }else if app.selected_chat!=Some(chat)||chat!=app.account.id&&!app.chats.iter().chain(&app.archived_chats)
        .any(|c|c.id==chat&&if c.direct_messages{direct.is_some()}else{app.can_publish(c)}){return None}
    let reply=match app.compose_message.as_ref().filter(|(id,_,_)|*id==chat){
        Some((_,_,ComposeMode::Edit))=>return None,
        Some((_,message,_))=>Some(message.id),
        _=>None,
    };
    Some(Target{author:super::channel_tools::send_as::author(app,chat),queue:app.scheduled.active(chat),account:app.account.id,generation:app.auth_generation,chat,topic:app.composer_topic(chat),direct,reply})
}

fn start(app:&App,target:Target,task:Task,paths:Option<Vec<PathBuf>>,edit:Option<Item>)->Load{
    let ctx=app.context.clone();
    let premium=app.account.premium;
    let (tx,receiver)=mpsc::sync_channel(1);
    std::thread::spawn(move||{
        let result=if let Some(item)=edit{
            item.image().map(|image|{
                let image=if image.width().max(image.height())>4096{image.thumbnail(4096,4096)}else{image};
                let image=image.into_rgba8();
                Loaded::Editor(egui::ColorImage::from_rgba_unmultiplied(
                    [image.width() as usize,image.height() as usize],image.as_raw()))
            })
        }else{
            let paths=paths.or_else(||attachments::pick(matches!(task,Task::Open(Some(true))),!matches!(task,Task::Replace(_))));
            match paths{
                Some(paths) if !paths.is_empty()=>attachments::prepare(paths,premium).map(Loaded::Files),
                _=>Ok(Loaded::Cancel),
            }
        };
        if tx.send(result).is_ok(){ctx.request_repaint();}
    });
    Load{target,task,receiver}
}

pub(super) fn restrictions(app:&App,chat:i64)->attachments::Restrictions{
    super::channel_tools::menu_rights(app,chat).map(|r|r.attachments)
        .or_else(||app.filter_dialogs.get(&chat).map(|d|d.private_attachments)).unwrap_or_default()
}

pub(super) fn allowed(app:&App,chat:i64)->bool{
    let r=restrictions(app,chat);
    !r.photos||!r.all_files()
}

pub(super) fn from_clipboard(app:&mut App,chat:i64,image:image::RgbaImage){
    if app.attachments.active() || !allowed(app,chat) {return;}
    if let Some(target)=target(app,chat) {
        app.attachments.form=Some(Box::new(Form::new(app,target,vec![Item::from_image(image)],Some(true))));
    }
}

pub(super) fn from_shell(app:&mut App,chat:i64,paths:&mut Vec<PathBuf>)->bool{
    if app.attachments.active()||paths.is_empty()||!allowed(app,chat){return false}
    let Some(target)=target(app,chat) else{return false};
    app.attachments.loading=Some(start(app,target,Task::Open(None),Some(std::mem::take(paths)),None));
    true
}

pub(crate) fn choose(app:&mut App,chat:i64,photos:Option<bool>){
    if app.attachments.form.is_some()||app.attachments.loading.is_some(){return}
    if app.compose_message.as_ref().is_some_and(|(id,_,mode)|*id==chat&&*mode==ComposeMode::Edit){
        app.status_notice=Some(("Завершите редактирование перед отправкой вложения".into(),Instant::now()));
        return
    }
    let restrictions=restrictions(app,chat);
    if restrictions.photos&&restrictions.all_files(){
        app.status_notice=Some(("В этом чате нельзя отправлять файлы.".into(),Instant::now()));
        return
    }
    if let Some(target)=target(app,chat){
        app.attachments.loading=Some(start(app,target,Task::Open(photos),None,None));
    }
}

impl Form{
    fn new(app:&App,target:Target,items:Vec<Item>,override_photos:Option<bool>)->Self{
        let mut way=app.settings.send_files;
        way.photos=override_photos.unwrap_or(way.photos);
        if !way.photos&&items.iter().any(Item::sticker){way.group=false;}
        let original=draft(app,target.chat).to_owned();
        Self{welcome:false,target,caption:original.clone(),original,
            emoji:app.composer_emoji.get(&(target.chat,app.composer_format_topic(target.chat))).cloned().unwrap_or_default(),
            focus:true,items,initial:way,way,remember:false,override_photos,invert:false,
            dialog:None,preview:Default::default(),error:None,saved:None}
    }
    fn changed(&self)->bool{self.way.photos!=self.initial.photos||self.way.group!=self.initial.group}
    fn preferences(&self,old:Way)->Way{
        let mut saved=Way{large:self.way.large,..old};
        if self.remember&&self.changed(){
            if attachments::can_group(&self.items){saved.group=self.way.group;}
            if self.items.iter().any(Item::media)&&self.override_photos!=Some(self.way.photos){saved.photos=self.way.photos;}
        }
        saved
    }
    fn update(&mut self){
        if !self.way.photos&&self.items.iter().any(Item::sticker){self.way.group=false;}
        if !attachments::invert_allowed(&self.items,self.way){self.invert=false;}
        if !self.changed(){self.remember=false;}
        self.preview.reset();
        self.focus=true;
    }
    fn replace(&mut self,i:usize,mut replacement:Item){
        if let Some(item)=self.items.get_mut(i){
            replacement.spoiler=item.spoiler&&replacement.media();
            replacement.caption=std::mem::take(&mut item.caption);
            *item=replacement;
            self.update();
        }
    }
    fn build(&self,app:&App,opts:Options,sticker:bool)->Result<Batch,String>{
        if target(app,self.target.chat)!=Some(self.target)||draft(app,self.target.chat)!=self.original{
            return Err("Получатель или черновик изменился. Выберите файлы заново.".into());
        }
        let mut items=self.items.clone();
        let restrictions=restrictions(app,self.target.chat);
        for file in &items{restrictions.permits(file,self.way,sticker)?;}
        for file in &mut items{
            if sticker||self.way.photos&&file.media()||!file.caption_allowed(self.way){file.caption=Default::default();}
        }
        let mut draft=String::new();
        if !sticker&&let Some(i)=attachments::caption_index(&items,self.way){
            draft=self.caption.trim().to_owned();
            items[i].caption=self.emoji.outgoing(&draft);
        }
        let (silent,schedule)=options(app,self.target.chat,opts);
        let direct_peer=self.target.direct.and_then(|id|app.direct_topics.peer(self.target.chat,Some(id)));
        let batch=Batch{target:self.target,details:app.reply_details(self.target.chat,self.target.reply),direct_peer,items,way:self.way,sticker,
            invert:self.invert&&!draft.is_empty(),silent,schedule,repeat:opts.repeat,premium:app.account.premium,draft};
        batch.validate()?;
        Ok(batch)
    }
}

pub(super) fn options(app:&App,chat:i64,opts:Options)->(bool,Option<i32>){
    let ghost=app.ayu.ghost_profile(app.account.id as u64).reduce();
    let schedule=opts.schedule.or_else(||(!app.scheduled.active(chat)&&ghost.use_scheduled_messages).then(||
        (chrono::Utc::now().timestamp()+12).min(i32::MAX as i64) as i32));
    (opts.silent.unwrap_or_else(||app.silent_posts(chat)||ghost.send_without_sound),schedule)
}

/// Search results keep their bot query identity even if Telegram also supplied a document.
pub(super) fn inline_gif(app:&mut App,chat:i64,key:crate::telegram::gif_picker::Key,draft:String,opts:Options)->bool{
    let Some(target)=target(app,chat) else{return false};
    if target.queue&&opts.schedule.is_none(){
        super::emoji_panel::packs::plan_inline(app,target,key);
        return false;
    }
    if app.worker.is_none()||opts.repeat.is_some()||target.check_date(opts.schedule,opts.repeat).is_err(){return false}
    let rights=restrictions(app,chat);
    if rights.gifs||rights.inline{
        app.global_error=Some(if rights.gifs{"Отправка GIF запрещена"}else{"Отправка через ботов запрещена"}.into());
        return false;
    }
    let direct=target.direct.and_then(|id|app.direct_topics.peer(chat,Some(id)));
    let (silent,schedule)=options(app,chat,opts);
    if direct.is_some()!=target.direct.is_some()||!app.sending.insert(chat){return false;}
    app.send(Command::SendInlineGif{target,direct,key,schedule,silent,draft,details:app.reply_details(target.chat,target.reply)});
    app.emoji_panel.open=false;
    app.after_action();
    true
}

fn submit(app:&mut App,batch:Batch)->bool{
    if app.worker.is_none()||batch.target.queue!=app.scheduled.active(batch.target.chat)
        ||batch.target.check_date(batch.schedule,batch.repeat).is_err()||!app.sending.insert(batch.target.chat){return false}
    app.send(Command::SendAttachments(Box::new(batch)));
    app.after_action();
    true
}

// The media viewer has an independent, already confirmed Send button.
pub(crate) fn edited(app:&mut App,chat:i64,reply:Option<i32>,topic:Option<i32>,image:image::RgbaImage,
    caption:String,as_file:bool)->bool{
    let (silent,schedule)=options(app,chat,Default::default());
    let Ok(recipient)=app.composer_direct(chat) else{return false};
    let direct=recipient.as_ref().map(|p|p.0);
    let direct_peer=recipient.map(|p|p.1);
    let target=Target{author:super::channel_tools::send_as::author(app,chat),queue:app.scheduled.active(chat),account:app.account.id,generation:app.auth_generation,chat,reply,topic,direct};
    let mut item=Item::from_image(image);
    let draft=caption.trim().to_owned();
    item.caption=crate::text::composer::parse_outgoing(&draft);
    let batch=Batch{target,details:app.reply_details(chat,reply),direct_peer,items:vec![item],way:Way{photos:!as_file,..app.settings.send_files},
        sticker:false,invert:false,silent,schedule,repeat:None,premium:app.account.premium,draft};
    if let Err(e)=batch.validate(){app.global_error=Some(e);return false}
    submit(app,batch)
}

pub(crate) fn finished(app:&mut App,t:Target,scheduled:bool,original:String,result:Result<(),String>){
    if (t.account,t.generation)!=(app.account.id,app.auth_generation){return}
    app.sending.remove(&t.chat);
    let active=target(app,t.chat).is_some_and(|now|now.direct==t.direct&&now.queue==t.queue);
    match result{
        Ok(())=>{
            if scheduled{super::chats::scheduled::modified(app,t.chat);}
            if active&&app.composer_topic(t.chat)==t.topic{
                if app.compose_message.as_ref().is_some_and(|(id,m,mode)|*id==t.chat&&Some(m.id)==t.reply&&*mode==ComposeMode::Reply){
                    app.cancel_compose();
                }
                if draft(app,t.chat).is_empty(){app.composer_emoji.remove(&(t.chat,app.composer_format_topic(t.chat)));}
            }
            if !scheduled&&app.selected_chat==Some(t.chat){app.refresh_chat(t.chat);}
        }
        Err(error)=>{
            if active&&app.composer_topic(t.chat)==t.topic&&draft(app,t.chat).is_empty(){
                app.set_composer_draft(t.chat,original);
            }
            app.global_error=Some(error);
        }
    }
}

fn apply_loaded(app:&mut App,t:Target,task:Task,result:Result<Loaded,String>){
    if target(app,t.chat)!=Some(t){return}
    match result{
        Ok(Loaded::Cancel)=>{},
        Err(e)=>if let Some(form)=&mut app.attachments.form{
            form.error=Some((e,Instant::now()));
        }else{app.status_notice=Some((e,Instant::now()));},
        Ok(Loaded::Files(mut files)) if !files.is_empty()=>match task{
            Task::Open(photos)=>app.attachments.form=Some(Box::new(Form::new(app,t,files,photos))),
            Task::Append=>if let Some(f)=app.attachments.form.as_mut().filter(|f|f.target==t){
                f.items.append(&mut files);f.update();
            }
            Task::Replace(i)=>if let Some(f)=app.attachments.form.as_mut().filter(|f|f.target==t){
                f.replace(i,files.remove(0));
            }
            Task::Edit(_)=>{}
        },
        Ok(Loaded::Editor(image))=>if let Task::Edit(i)=task&&let Some(form)=app.attachments.form.as_mut().filter(|f|f.target==t){
            form.dialog=Some(Dialog::Editor(i,Box::new(editor::Editor::attachment(&app.context,&image))));
        },
        _=>{}
    }
}

pub(super) fn show(root:&egui::Ui,app:&mut App){
    if let Some(load)=app.attachments.loading.take(){
        match load.receiver.try_recv(){
            Ok(result)=>apply_loaded(app,load.target,load.task,result),
            Err(mpsc::TryRecvError::Disconnected)=>app.global_error=Some("Не удалось прочитать файл.".into()),
            Err(mpsc::TryRecvError::Empty)=>app.attachments.loading=Some(load),
        }
    }
    let Some(mut form)=app.attachments.form.take() else{return};
    if target(app,form.target.chat)!=Some(form.target){app.attachments.loading=None;return}
    let busy=app.attachments.loading.is_some();
    let action=view::show(root,app,&mut form,busy);
    let mut as_sticker=false;
    let action=match action{
        Action::Submit(opts,sticker) if form.target.queue && opts.schedule.is_none()=>{
            as_sticker=sticker;
            Action::Schedule
        }
        other=>other,
    };
    let mut close=false;
    match action{
        Action::Cancel=>{
            if form.saved.is_some()&&!form.caption.is_empty()&&draft(app,form.target.chat)==form.original{
                app.composer_emoji.insert((form.target.chat,app.composer_format_topic(form.target.chat)),form.emoji.clone());
                app.set_composer_draft(form.target.chat,form.caption.clone());
            }
            app.attachments.loading=None;close=true;
        }
        Action::None=>{}
        _ if busy=>{}
        Action::Load(task)=>{
            let edit=if let Task::Edit(i)=task{form.items.get(i).cloned()}else{None};
            app.attachments.loading=Some(start(app,form.target,task,None,edit));
        }
        Action::Remove(i) if i<form.items.len()=>{
            form.items.remove(i);
            close=form.items.is_empty();
            form.update();
        }
        Action::Remove(_)=>{}
        Action::Rename(i)=>{
            let name=std::path::Path::new(&form.items[i].name).file_stem().unwrap_or_default().to_string_lossy().into_owned();
            form.dialog=Some(Dialog::Rename(i,name,true));
        }
        Action::Caption(i)=>{
            let value=if attachments::caption_index(&form.items,form.way)==Some(i){
                &form.caption
            }else{&form.items[i].caption.text};
            form.dialog=Some(Dialog::Caption(i,value.clone(),true));
        }
        Action::Schedule=>{
            let mut when=schedule::When::new(app,&[form.target.chat]);
            when.set_can_repeat(attachments::parts(&form.items,form.way).iter().all(|p|p.album==Album::Single));
            form.dialog=Some(Dialog::Schedule(when,as_sticker));
        }
        Action::Submit(opts,sticker)=>match form.build(app,opts,sticker){
            Err(e)=>form.error=Some((e,Instant::now())),
            Ok(batch)=>{
                if submit(app,batch){
                    let preferences=if form.saved.is_some(){
                        app.emoji_panel.open=false;
                        app.settings.send_files
                    }else{form.preferences(app.settings.send_files)};
                    if preferences!=app.settings.send_files{
                        app.settings.send_files=preferences;
                        app.settings_save_after=Some(Instant::now()+Duration::from_millis(150));
                    }
                    app.set_composer_draft(form.target.chat,String::new());
                    close=true;
                }else{form.error=Some(("Нет соединения с Telegram.".into(),Instant::now()));}
            }
        }
    }
    if !close{app.attachments.form=Some(form);}
    if !matches!(action,Action::None){root.ctx().request_repaint();}
}

#[cfg(test)]
mod tests;
