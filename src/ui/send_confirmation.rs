//! Confirmation gates for the composer. Inline bot results follow a separate
//! path in AyuGram's GifsListWidget::selectInlineResult.
use super::{history_menu, theme::color};
use crate::{
    app::{ComposeMode, RAyugramApp},
    media::voice::Recording,
    telegram::stickers::Item,
};
use eframe::egui;

enum Media {
    Voice(Recording),
    #[cfg(windows)]
    Round(crate::media::round::Video),
    Document {
        item: Box<Item>,
        gif: bool,
        options: super::forwarding::Options,
        effect: Option<crate::telegram::effects::Selection>,
        replace: Option<String>,
        destination: crate::telegram::attachments::Target,
    },
}

impl Media {
    fn prompt(&self) -> &'static str {
        match self {
            #[cfg(windows)]
            Self::Round(_) => "Отправить это видеосообщение?",
            Self::Voice(_) => "Отправить это голосовое сообщение?",
            Self::Document { gif: true, .. } => "Отправить эту гифку?",
            Self::Document { gif: false, .. } => "Отправить этот стикер?",
        }
    }

    fn still_valid(&self, app: &RAyugramApp, chat: i64) -> bool {
        if let Self::Document { destination, replace, effect, .. } = self {
            return super::send_files::target(app, chat).as_ref() == Some(destination)
                && effect.is_none_or(|e| e.permitted(app.account.premium))
                && replace.as_deref().is_none_or(|text| text == super::send_files::draft(app, chat));
        }
        true
    }

    fn send(self, app: &mut RAyugramApp, chat: i64) {
        if !self.still_valid(app, chat) { return; }
        let scheduled=matches!(&self,Self::Document{options,..} if options.schedule.is_some());
        if app.scheduled.active(chat) && !scheduled{
            if let Some(target)=Target::current(app,chat){
                let when=super::forwarding::schedule::When::new(app,&[chat]);
                app.pending_media_send=Some(Pending{target,media:self,when:Some(when)});
                app.context.request_repaint();
            }
            return;
        }
        self.deliver(app,chat,None);
    }

    fn deliver(self,app:&mut RAyugramApp,chat:i64,opts:Option<super::forwarding::Options>){
        if !self.still_valid(app,chat){return;}
        let when=if app.scheduled.active(chat){
            let explicit=match &self{Self::Document{options,..}=>Some(*options),_=>None};
            let Some(date)=opts.or(explicit).and_then(|o|super::chats::scheduled::date(app,chat,o))else{return;};
            let Some(t)=super::send_files::target(app,chat)else{return;};
            Some((t,date))
        }else if opts.is_some(){return;}else{None};
        match self {
            #[cfg(windows)]
            Self::Round(video) => {
                app.send_recording(chat, crate::telegram::Recording::Round(video),when)
            }
            Self::Voice(recording) => app.send_recording(chat,crate::telegram::Recording::Audio(recording),when),
            Self::Document { item, gif, options, effect, replace, destination } => {
                use super::send_files;
                if app.worker.is_none() {return;}
                let restrictions=send_files::restrictions(app,chat);
                if if gif{restrictions.gifs}else{restrictions.stickers}{
                    app.global_error=Some(if gif{"Отправка GIF запрещена"}else{"Отправка стикеров запрещена"}.into());
                    return;
                }
                let direct=destination.direct.and_then(|id|app.direct_topics.peer(chat,Some(id)));
                let options=opts.unwrap_or(options);
                let (silent,schedule)=send_files::options(app,chat,options);
                if destination.check_date(schedule,options.repeat).is_err(){return;}
                if direct.is_some()!=destination.direct.is_some() || !app.sending.insert(chat){return;}
                if replace.is_some(){app.set_composer_draft(chat,String::new());}
                app.send(crate::telegram::Command::SendSticker{
                    effect,
                    details:app.reply_details(chat,destination.reply),
                    target:destination,item:*item,direct,silent,schedule,repeat:options.repeat,replace,
                });
                app.emoji_panel.open=false;
                app.after_action();
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Target {
    account: i64,
    generation:u64,
    scheduled:bool,
    chat: i64,
    topic: Option<i32>,
    direct: Option<i64>,
    reply: Option<i32>,
}

impl Target {
    fn current(app: &RAyugramApp, chat: i64) -> Option<Self> {
        if app.selected_chat != Some(chat) && app.discussion(chat).is_none() {
            return None;
        }
        let reply = match app
            .compose_message
            .as_ref()
            .filter(|(id, _, _)| *id == chat)
        {
            Some((_, _, ComposeMode::Edit)) => return None,
            Some((_, msg, ComposeMode::Reply)) => Some(msg.id),
            None => None,
        };
        Some(Self {
            account: app.account.id,
            generation:app.auth_generation,
            scheduled:app.scheduled.active(chat),
            chat,
            topic: app.composer_topic(chat),
            direct: app.composer_direct(chat).ok()?.map(|(id,_)|id),
            reply,
        })
    }
}

pub(crate) struct Pending {
    target: Target,
    media: Media,
    when:Option<super::forwarding::schedule::When>,
}

fn queue(app: &mut RAyugramApp, chat: i64, media: Media) {
    if let Some(target) = Target::current(app, chat) {
        app.pending_media_send = Some(Pending { target, media,when:None });
        app.context.request_repaint();
    }
}

#[cfg(windows)]
pub(super) fn round(app: &mut RAyugramApp, chat: i64, video: crate::media::round::Video) {
    if app.ayu.round_confirmation {
        queue(app, chat, Media::Round(video))
    } else {
        Media::Round(video).send(app, chat)
    }
}

pub(super) fn voice(app: &mut RAyugramApp, chat: i64, recording: Recording) {
    if app.ayu.voice_confirmation {
        queue(app, chat, Media::Voice(recording));
    } else {
        Media::Voice(recording).send(app,chat);
    }
}

pub(super) fn document(app: &mut RAyugramApp, chat: i64, item: Item, gif: bool) {
    send_document(app,chat,item,gif,Default::default(),None);
}

pub(super) fn send_document(app:&mut RAyugramApp,chat:i64,item:Item,gif:bool,
    options:super::forwarding::Options,replace:Option<String>){
    send_document_with_effect(app,chat,item,gif,options,replace,None);
}

pub(super) fn send_document_with_effect(app:&mut RAyugramApp,chat:i64,item:Item,gif:bool,
    options:super::forwarding::Options,replace:Option<String>,effect:Option<crate::telegram::effects::Selection>){
    if effect.is_some_and(|e| gif || !e.permitted(app.account.premium)) {return;}
    if matches!(&app.compose_message,Some((id,_,ComposeMode::Edit)) if *id==chat) {
        app.global_error=Some("Завершите редактирование перед отправкой".into());
        return;
    }
    let Some(destination)=super::send_files::target(app,chat) else{return;};
    let media=Media::Document{item:Box::new(item),gif,effect,options,replace,destination};
    if if gif{app.ayu.gif_confirmation}else{app.ayu.sticker_confirmation}{
        queue(app,chat,media);
    }else{
        media.send(app,chat);
    }
}

fn confirm(ui: &egui::Ui, target: Target, prompt: &str) -> Option<bool> {
    let ctx = ui.ctx();
    let body = super::window::body_rect(ui);
    let id = egui::Id::unique(("confirm-send-media", target, prompt));
    let area = egui::Modal::default_area(id).anchor(
        egui::Align2::CENTER_CENTER,
        body.center() - ctx.content_rect().center(),
    );
    let modal = egui::Modal::new(id)
        .area(area)
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(ctx, |ui| {
            ui.set_width(320_f32.min((body.width() - 20.).max(1.)));
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            history_menu::confirmation_text(ui, prompt);
            history_menu::footer(ui, "Отправить", false, true, false, true)
        });
    let (send, cancel, _) = modal.inner;
    if cancel || modal.should_close() {
        Some(false)
    } else if send
        || (modal.is_top_modal
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter)))
    {
        Some(true)
    } else {
        None
    }
}

pub(super) fn show(ui: &egui::Ui, app: &mut RAyugramApp) {
    let Some(mut pending) = app.pending_media_send.take() else {
        return;
    };
    let chat = pending.target.chat;
    if Target::current(app, chat) != Some(pending.target) || !app.forum_writable(chat)
        || !pending.media.still_valid(app, chat) {
        return;
    }
    if let Some(when)=&mut pending.when{
        use super::forwarding::schedule::Decision;
        match when.show(ui,app){
            Decision::Stay=>app.pending_media_send=Some(pending),
            Decision::Cancel=>{},
            Decision::Send(opts)=>pending.media.deliver(app,chat,Some(opts)),
        }
        return;
    }
    match confirm(ui, pending.target, pending.media.prompt()) {
        Some(true) => pending.media.send(app, chat),
        Some(false) => (),
        None => app.pending_media_send = Some(pending),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sticker_confirmation_rechecks_generation_chat_topic_text_and_rights() {
        use crate::telegram::{TelegramHandle, stickers::test_item, forum::Topic};
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let (worker,mut commands)=TelegramHandle::capture();
        app.worker=Some(worker);
        app.ayu.sticker_confirmation=true;
        for step in 0..7 {
            app.account.id=71;
            app.selected_chat=Some(71);
            app.forum.chat=Some(71);
            app.forum.all=false;
            app.forum.selected=Some(19);
            app.forum.current=Some(Topic{
                id:19,notify:None,counters:None,title:String::new(),icon:None,icon_color:0,closed:false,pinned:false,
                hidden:false,mine:false,unread:0,date:0,preview:String::new(),preview_sender:None,
                read_outbox:None,
            });
            app.set_composer_draft(71,"👍".to_owned());
            send_document(&mut app,71,test_item(12),false,super::super::forwarding::Options{
                silent:Some(true),schedule:Some(2000000000),repeat:Some(7),direct:None,
            },Some("👍".into()));
            let pending=app.pending_media_send.take().expect("confirmation");
            assert!(commands.try_recv().is_err());
            match step {
                0=>app.selected_chat=Some(72),
                1=>app.account.id=4,
                2=>app.auth_generation+=1,
                3=>app.forum.selected=Some(21),
                4=>app.set_composer_draft(71,"👍🏻".into()),
                5=>app.forum.current.as_mut().unwrap().closed=true,
                _=>(),
            }
            pending.media.send(&mut app,71);
            if step<6 {
                assert!(app.sending.is_empty() && commands.try_recv().is_err());
                assert_eq!(super::super::send_files::draft(&app,71),if step==4{"👍🏻"}else{"👍"});
            }
        }
        let crate::telegram::Command::SendSticker{target,silent,schedule,repeat,item,replace,..}
            =commands.try_recv().unwrap() else{panic!("sticker was not queued");};
        assert_eq!((target.account,target.chat,target.topic),(71,71,Some(19)));
        assert_eq!((silent,schedule,repeat),(true,Some(2000000000),Some(7)));
        assert_eq!((item.doc.id(),replace.as_deref()),(12,Some("👍")));
        assert_eq!(super::super::send_files::draft(&app,71),"");
        if let Ok(command)=commands.try_recv(){
            assert!(matches!(command,crate::telegram::Command::AfterAction{..}));
        }
        assert!(commands.try_recv().is_err());
    }

    #[cfg(windows)]
    #[test]
    fn round_confirmation_never_follows_a_chat_change() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.selected_chat = Some(17);
        app.account.id = 7;
        app.ayu.round_confirmation = true;
        round(
            &mut app,
            17,
            crate::media::round::empty_recording_for_confirmation(),
        );
        assert!(matches!(
            app.pending_media_send.as_ref().map(|p| &p.media),
            Some(Media::Round(_))
        ));
        app.selected_chat = Some(18);
        let mut out = ctx.run_ui(Default::default(), |ui| show(ui, &mut app));
        out.textures_delta.clear();
        assert!(app.pending_media_send.is_none() && app.sending.is_empty());
    }

    #[test]
    fn voice_waits_for_confirmation_and_cannot_follow_a_chat_or_account_change() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.selected_chat = Some(17);
        app.account.id = 7;
        app.ayu.voice_confirmation = true;
        let record = || Recording {
            samples: vec![0; 24000],
            rate: 48000,
        };
        let frame = |app: &mut RAyugramApp, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| show(ui, app),
            );
            output.textures_delta.clear();
        };
        voice(&mut app, 17, record());
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        assert!(app.pending_media_send.is_some());
        frame(
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(app.pending_media_send.is_none());
        voice(&mut app, 17, record());
        app.selected_chat = Some(18);
        frame(&mut app, vec![]);
        assert!(app.pending_media_send.is_none());
        voice(&mut app, 18, record());
        app.account.id = 8;
        frame(&mut app, vec![]);
        assert!(app.pending_media_send.is_none());
        assert!(app.sending.is_empty());
    }
}
