//! chat_helpers/field_autocomplete.cpp. This panel is separate from the text
//! completion strip. The popular-sticker switch controls the network source,
//! not matching against recent and installed sets.
mod order;
mod grid;
pub(in crate::ui::emoji_panel) use grid::mark;

use super::{emoji,Item,Shelf};
use crate::{
    app::RAyugramApp as App,
    telegram::{Command,attachments::Target,stickers::suggestions::{Load,Ratios,ResultPage}},
    ui::{forwarding::{Options,schedule},send_confirmation,send_files,emoji_panel::sticker_selector::Library},
};
use eframe::egui::{self,Key,Rect,Ui};
use indexmap::IndexMap;
use tokio::sync::oneshot;

const REFRESH:f64=6.;
const CACHE:usize=24;

#[derive(PartialEq,Eq)]
struct Query{
    target:Target,
    emoji:u32,
    typed:String,
}
impl Query{
    fn current(&self,app:&App)->bool{
        let chat=self.target.chat;
        send_files::draft(app,chat)==self.typed && send_files::target(app,chat)==Some(self.target)
            && !send_files::restrictions(app,chat).stickers
    }
}

struct Cached{
    page:std::sync::Arc<ResultPage>,
    updated:f64,
}
type Answer=Result<Option<ResultPage>,String>;

// The same six-second hash cache serves the composer and selector. One
// canonical key can represent multiple base emojis in the sticker selector.
#[derive(Default)]
pub(in crate::ui::emoji_panel) struct Matches {
    cache: IndexMap<Vec<u32>,Cached>,
    ratios: Option<Ratios>,
    key: Vec<u32>,
    // The sticker selector snapshots getListByEmoji synchronously when
    // searchForSets starts. A later GetStickers reply warms the next query,
    // whereas composer autocomplete above the draft refreshes immediately.
    selector_page: Option<std::sync::Arc<ResultPage>>,
    answer: Option<oneshot::Receiver<Answer>>,
}

impl Matches {
    pub(in crate::ui::emoji_panel) fn cancel(&mut self){
        self.answer=None;
        self.key.clear();
        self.selector_page=None;
    }
    pub(in crate::ui::emoji_panel) fn ranked(&self, media:&Library, keys:&[u32])->Vec<Item>{
        let cloud=self.selector_page.as_ref().filter(|_|self.key==keys).map_or(&[][..],|p|&p.items);
        order::ranked(media,keys,cloud,0,media.premium,self.ratios.unwrap_or_default())
    }

    pub(in crate::ui::emoji_panel) fn update(&mut self, keys:&[u32], owner:Option<(i64,u64)>, now:f64,
        dispatch:impl FnOnce(Command))->bool{
        if owner.is_none(){self.cancel();return false;}
        if self.key!=keys {
            self.cancel();
            if let Some((account,generation))=owner && !keys.is_empty(){
                self.key.extend_from_slice(keys);
                let last=self.cache.get(keys);
                self.selector_page=last.map(|v|v.page.clone());
                if last.is_none_or(|entry|now-entry.updated>=REFRESH){
                    let emoji:String=keys.iter().filter_map(|&id|emoji::text(id)).collect();
                    if !emoji.is_empty(){
                        let (reply,answer)=oneshot::channel();
                        dispatch(Command::StickersByEmoji(Load{
                            account,generation,emoji,hash:last.map_or(0,|v|v.page.hash),
                            config:self.ratios.is_none(),reply,
                        }));
                        self.answer=Some(answer);
                    }
                }
            }
            return true;
        }
        let Some(answer)=self.answer.as_mut() else{return false;};
        let result=answer.try_recv();
        if matches!(result,Err(oneshot::error::TryRecvError::Empty)){return false;}
        self.answer=None;
        match result{
            Ok(Ok(Some(result)))=>{
                self.ratios=result.ratios.or(self.ratios);
                self.cache.shift_remove(keys);
                if self.cache.len()>=CACHE{self.cache.shift_remove_index(0);}
                self.cache.insert(keys.to_owned(),Cached{page:std::sync::Arc::new(result),updated:now});
                true
            }
            Ok(Ok(None))=>{
                if let Some(entry)=self.cache.get_mut(keys){entry.updated=now;}
                false
            }
            _=>false,
        }
    }
}

#[derive(Default)]
pub(super) struct Hints{
    matches: Matches,
    field:Option<(Query,Rect)>,
    current:Option<Panel>,
}
struct Panel{
    query:Query,
    seed:u64,
    grid:grid::Grid,
    items:Vec<Item>,
    version:Option<(u64,bool,bool,bool)>,
    dismissed:bool,
    when:Option<(Item,schedule::When)>,
}
impl Panel{
    fn new(query:Query)->Self{
        Self{query,seed:uuid::Uuid::new_v4().as_u128() as u64,grid:Default::default(),items:vec![],
            version:None,dismissed:false,when:None}
    }
}

pub(crate) fn register(app:&mut App,chat:i64,rect:Rect){
    let text=send_files::draft(app,chat);
    let Some(emoji)=order::single(text)else{return;};
    let Some(target)=send_files::target(app,chat)else{return;};
    if send_files::restrictions(app,chat).stickers{return;}
    let typed=text.to_owned();
    app.emoji_panel.input.stickers.field=Some((Query{target,emoji,typed},rect));
}

fn blocked(app:&App)->bool{
    app.field_editor.active() || app.pending_media_send.is_some() || app.signing_out || app.show_settings || app.show_menu
        || app.emoji_panel.manager.active() || app.emoji_panel.open || app.attachments.active()
        || app.forwarding.selecting() || app.peer_info.chat.is_some()
        || app.emoji_panel.reaction_picker.is_some()
}

pub(super) fn begin(root:&Ui,app:&mut App,can_consume:bool){
    let enabled=can_consume && !blocked(app) && root.memory(|m|m.top_modal_layer().is_none());
    let hints=&mut app.emoji_panel.input.stickers;
    hints.field=None;
    let Some(panel)=hints.current.as_mut()else{return;};
    if enabled && panel.when.is_none() && !panel.dismissed && !panel.items.is_empty(){
        if panel.grid.keys(root,&panel.items){
            // egui processes Escape at the start of a frame, before we consume it.
            // The suggestion list belongs to this field, just as in HistoryWidget.
            root.memory_mut(|m|m.request_focus(crate::ui::chats::compose_field_id(panel.query.target.chat)));
            panel.dismissed=true;
            hints.matches.cancel();
        }
    }
}

pub(super) fn finish(root:&Ui,app:&mut App){
    let mut hints=std::mem::take(&mut app.emoji_panel.input.stickers);
    if let Some((query,rect))=hints.field.take(){
        let mut panel=hints.current.take().filter(|p|p.query==query)
            .unwrap_or_else(||Panel::new(query));
        if !panel.dismissed && root.is_enabled() && !blocked(app) &&
            (panel.when.is_some() || root.memory(|m|m.top_modal_layer().is_none())){
            hints.paint(root,app,&mut panel,rect);
        }else{
            hints.matches.cancel();
            panel.grid.clear_press();
        }
        hints.current=Some(panel);
    }else{hints.current=None;hints.matches.cancel();}
    app.emoji_panel.input.stickers=hints;
}

impl Hints{
    fn poll(&mut self,panel:&mut Panel,app:&App,now:f64){
        let target=panel.query.target;
        let enabled=app.appearance.emoji_input.by_emoji && app.worker.is_some();
        if self.matches.update(&[panel.query.emoji],enabled.then_some((target.account,target.generation)),now,
            |cmd|{app.send(cmd);}){panel.version=None;}
    }
    fn paint(&mut self,root:&Ui,app:&mut App,panel:&mut Panel,rect:Rect){
        let chat=panel.query.target.chat;
        if let Some((item,mut when))=panel.when.take(){
            match when.show(root,app){
                schedule::Decision::Stay=>panel.when=Some((item,when)),
                schedule::Decision::Cancel=>root.memory_mut(|m|m.request_focus(crate::ui::chats::compose_field_id(chat))),
                schedule::Decision::Send(options)=>send(app,&panel.query,item,options),
            }
            return;
        }
        self.poll(panel,app,root.input(|i|i.time));
        let premium=app.account.premium;
        let popular=app.appearance.emoji_input.by_emoji;
        let media=&mut app.emoji_panel.media;
        let version=(media.page_revision,media.only_added,premium,popular);
        if panel.version!=Some(version)&&!panel.grid.busy(root.ctx()){
            if app.worker.is_some(){
                media.request(Shelf::Recent);
                media.request(Shelf::Installed);
                let sets=media.editor_sets().iter().map(|s|s.key).collect::<Vec<_>>();
                media.request_search_sets(sets.into_iter());
            }
            let cloud=self.matches.cache.get([panel.query.emoji].as_slice()).filter(|_|popular).map_or(&[][..],|c|&c.page.items);
            let next=order::collect(media,panel.query.emoji,cloud,panel.seed,premium,self.matches.ratios.unwrap_or_default());
            panel.grid.reconcile(&panel.items,&next);
            panel.items=next;
            panel.version=Some(version);
        }
        if panel.items.is_empty(){return;}
        if let Some((id,action))=panel.grid.show(root,app,&panel.query,&panel.items,rect)
            && let Some(item)=panel.items.iter().find(|item|item.doc.id()==id).cloned(){
            if item.premium_sticker()&&!premium{
                app.open_settings(crate::ui::SettingsPage::Premium);
                return;
            }
            match action{
                schedule::Entry::Send(options)=>send(app,&panel.query,item,options),
                schedule::Entry::When=>panel.when=Some((item,schedule::When::new(app,&[chat]))),
                schedule::Entry::None=>(),
            }
        }
    }
}

fn send(app:&mut App,query:&Query,item:Item,options:Options){
    if !query.current(app) || item.premium_sticker()&&!app.account.premium{return;}
    send_confirmation::send_document(app,query.target.chat,item,false,options,Some(query.typed.clone()));
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::telegram::{TelegramHandle,stickers::{Page,test_item}};
    use egui::{Event,Modifiers,PointerButton as Button,pos2,vec2};

    struct Harness{ctx:egui::Context,app:App,time:f64}
    fn key(key:Key)->Event{
        Event::Key{key,pressed:true,physical_key:None,repeat:false,modifiers:Modifiers::NONE}
    }
    fn pointer(button:Button,pressed:bool)->Event{
        Event::PointerButton{pos:pos2(164.,325.),button,pressed,modifiers:Modifiers::NONE}
    }
    impl Harness{
        fn new()->Self{
            let ctx=egui::Context::default();
            let mut app=App::isolated(&ctx);
            app.account.id=44;
            app.selected_chat=Some(44);
            app.ayu.sticker_confirmation=true;
            app.appearance.emoji_input.by_emoji=false;
            let mut item=test_item(32);
            item.emoji="👍".into();
            app.emoji_panel.media.page(Shelf::Recent,Ok(Page::Items(vec![item])));
            app.set_composer_draft(44,"👍🏻".into());
            let mut h=Self{ctx,app,time:1.};
            for _ in 0..3{h.frame(vec![]);}
            h
        }
        fn frame(&mut self,events:Vec<Event>)->bool{
            self.time+=0.025;
            let mut enter=false;
            let mut out=self.ctx.run_ui(egui::RawInput{events,time:Some(self.time),
                screen_rect:Some(Rect::from_min_size(pos2(0.,0.),vec2(700.,400.))),..Default::default()},|ui|{
                super::super::begin(ui,&mut self.app);
                let id=crate::ui::chats::compose_field_id(44);
                ui.interact(Rect::from_min_size(pos2(120.,355.),vec2(580.,45.)),id,egui::Sense::focusable_noninteractive());
                enter|=ui.input(|i|i.key_pressed(Key::Enter));
                register(&mut self.app,44,Rect::from_min_size(pos2(120.,355.),vec2(580.,45.)));
                super::super::finish(ui,&mut self.app);
            });
            out.textures_delta.clear();
            enter
        }
        fn count(&self)->usize{
            self.app.emoji_panel.input.stickers.current.as_ref().map_or(0,|p|p.items.len())
        }
    }
    #[test]
    fn selector_keeps_the_first_grid_stable_when_get_stickers_finishes(){
        let mut matches=Matches::default();
        let library=Library::default();
        let keys=[emoji::index_of("🐈").unwrap()];
        let owner=Some((44,3));
        assert!(matches.update(&keys,owner,1.,|cmd|{
            let Command::StickersByEmoji(load)=cmd else{panic!()};
            load.reply.send(Ok(Some(ResultPage{hash:5,items:vec![test_item(22)],ratios:None}))).unwrap();
        }));
        assert!(matches.update(&keys,owner,1.2,|_|panic!()));
        assert!(matches.ranked(&library,&keys).is_empty());
        matches.cancel();
        assert!(matches.update(&keys,owner,2.,|_|panic!()));
        assert_eq!(matches.ranked(&library,&keys)[0].doc.id(),22);
    }
    #[test]
    fn popular_is_opt_in_per_setting_and_pending_replies_are_scoped(){
        let mut h=Harness::new();
        let (worker,mut rx)=TelegramHandle::capture();
        h.app.worker=Some(worker);
        h.frame(vec![]);
        assert_eq!(h.count(),1);
        assert!(rx.try_recv().is_err());
        h.app.appearance.emoji_input.by_emoji=true;
        h.frame(vec![]);
        let Command::StickersByEmoji(load)=rx.try_recv().unwrap()else{panic!()};
        assert_eq!((load.account,load.emoji.as_str(),load.hash),(44,"👍",0));
        load.reply.send(Ok(Some(ResultPage{hash:71,items:vec![test_item(22)],ratios:Some(Default::default())}))).unwrap();
        h.frame(vec![]);
        assert_eq!(h.count(),2);
        h.app.appearance.emoji_input.by_emoji=false;
        h.frame(vec![]);
        assert_eq!(h.count(),1);
        h.app.set_composer_draft(44,"👍 and text".into());
        h.frame(vec![]);
        assert_eq!(h.count(),0);
        h.app.appearance.emoji_input.by_emoji=true;
        h.app.set_composer_draft(44,"👍🏻".into());
        h.time+=7.;
        h.frame(vec![]);
        let mut next=None;
        while let Ok(command)=rx.try_recv(){
            if let Command::StickersByEmoji(load)=command{next=Some(load);}
        }
        let next=next.unwrap();
        assert_eq!(next.hash,71);
        h.app.auth_generation+=1;
        h.frame(vec![]);
        assert!(next.reply.is_closed());
        assert!(h.app.emoji_panel.input.stickers.matches.cache.is_empty());
    }
    #[test]
    fn no_auto_selection_unless_arrow_then_enter_or_tab(){
        for k in [Key::Enter,Key::Tab]{
            let mut h=Harness::new();
            assert!(h.frame(vec![key(Key::Enter)]));
            assert!(h.app.pending_media_send.is_none());
            h.frame(vec![key(Key::ArrowRight)]);
            assert!(!h.frame(vec![key(k)]));
            assert!(h.app.pending_media_send.is_some());
            assert_eq!(send_files::draft(&h.app,44),"👍🏻");
        }
    }
    #[test]
    fn context_then_grid_escape_keeps_focus_for_undo(){
        let mut h=Harness::new();
        let id=crate::ui::chats::compose_field_id(44);
        h.ctx.memory_mut(|m|m.request_focus(id));
        h.frame(vec![Event::PointerMoved(pos2(164.,325.)),pointer(Button::Secondary,true)]);
        h.frame(vec![pointer(Button::Secondary,false)]);
        assert!(egui::Popup::is_any_open(&h.ctx));
        h.frame(vec![key(Key::Escape)]);
        assert!(!egui::Popup::is_any_open(&h.ctx));
        assert!(h.ctx.memory(|m|m.has_focus(id)));
        assert!(!h.app.emoji_panel.input.stickers.current.as_ref().unwrap().dismissed);
        h.frame(vec![key(Key::Escape)]);
        assert!(h.ctx.memory(|m|m.has_focus(id)));
        assert!(h.app.emoji_panel.input.stickers.current.as_ref().unwrap().dismissed);
        assert!(h.app.pending_media_send.is_none());
    }
    #[test]
    fn escape_dismisses_grid_until_input_changes(){
        let mut h=Harness::new();
        h.frame(vec![key(Key::Escape)]);
        h.frame(vec![key(Key::ArrowRight)]);
        assert!(h.frame(vec![key(Key::Enter)]));
        assert!(h.app.pending_media_send.is_none());
    }
    #[test]
    fn primary_click_chooses_context_click_opens_menu_and_long_press_only_previews(){
        for (button,hold) in [(Button::Primary,false),(Button::Secondary,false),(Button::Primary,true)]{
            let mut h=Harness::new();
            h.frame(vec![Event::PointerMoved(pos2(164.,325.))]);
            h.frame(vec![pointer(button,true)]);
            if hold{
                h.time+=0.55;
                h.frame(vec![]);
                assert_eq!(h.app.emoji_panel.input.stickers.current.as_ref().unwrap().grid.preview,Some(32));
            }
            h.frame(vec![pointer(button,false)]);
            assert_eq!(egui::Popup::is_any_open(&h.ctx),button==Button::Secondary);
            assert_eq!(h.app.pending_media_send.is_some(),button==Button::Primary&&!hold);
        }
    }
    #[test]
    fn chat_preferences_read_old_files_and_round_trip_all_switches(){
        use crate::config::Settings;
        let mut values=serde_json::to_value(Settings::default()).unwrap();
        let key="emoji_input";
        values.as_object_mut().unwrap().remove(key);
        let mut cfg:Settings=serde_json::from_value(values).unwrap();
        assert_eq!(cfg.emoji_input,super::super::Options::default());
        for mask in 0..16{
            cfg.emoji_input=super::super::Options{replace:mask&1!=0,suggest:mask&2!=0,animated:mask&4!=0,by_emoji:mask&8!=0};
            let restored:Settings=toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
            assert_eq!(restored.emoji_input,cfg.emoji_input);
        }
    }
}
