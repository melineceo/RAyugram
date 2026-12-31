use super::*;
use crate::{media::voice::AudioDevice,telegram::calls::Devices};
use egui::PointerButton::{Primary, Secondary};
fn device(name:&str)->AudioDevice { AudioDevice{name:name.into(),occurrence:0} }

struct Scene {
    ctx:egui::Context,
    app:RAyugramApp,
    panel:Panel,
    view:View,
}

impl Scene {
    fn new()->Self{
        let ctx=egui::Context::default();
        let mut app=RAyugramApp::isolated(&ctx);
        app.account.id=1;
        let mut view=View::preview(2,"Kevin".into());
        view.devices=std::sync::Arc::new(Devices {
            inputs:vec![device("USB mic")],
            outputs:vec![device("USB speaker")],
            cameras:vec![("camera-a".into(),"Webcam A".into()),("camera-b".into(),"Webcam B".into())],
        });
        Self{ctx,app,panel:Panel::default(),view}
    }
    fn frame(&mut self,events:Vec<egui::Event>)->Vec<(String,Pos2)>{
        let rect=Rect::from_min_size(Pos2::ZERO,if self.view.direct(){vec2(720.,540.)}else{vec2(380.,520.)});
        let mut out=self.ctx.run_ui(egui::RawInput{screen_rect:Some(rect),events,..Default::default()},|ui|{
            if self.view.direct(){
                self.panel.direct(ui,&mut self.app,rect,&mut self.view);
            }else{
                self.panel.group(ui,&mut self.app,rect,&self.view);
                self.panel.dialogs(ui,&mut self.app,&self.view);
            }
        });
        out.textures_delta.clear();
        out.shapes.iter().filter_map(|s|match &s.shape{
            egui::Shape::Text(text) if s.clip_rect.contains(text.pos)=>Some((text.galley.job.text.clone(),text.pos+text.galley.size()*0.5)),
            _=>None
        }).collect()
    }
    fn read(&mut self)->Vec<(String,Pos2)>{
        self.frame(vec![]);
        self.frame(vec![])
    }
    fn label(&mut self,needle:&str)->Pos2{
        let all=self.read();
        // A modal can repeat the label of the button it covers.
        all.iter().rev().find(|(s,_)|s==needle).unwrap_or_else(||panic!("missing {needle}: {all:?}")).1
    }
    fn press(&mut self,pos:Option<Pos2>,button:egui::PointerButton){
        for pressed in [true,false]{
            let events=if let Some(pos)=pos{
                vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{button,pos,pressed,modifiers:egui::Modifiers::NONE}]
            }else{
                vec![egui::Event::Key{key:egui::Key::Escape,physical_key:None,pressed,repeat:false,modifiers:egui::Modifiers::NONE}]
            };
            self.frame(events);
        }
    }
    fn bottom(&mut self)->Vec<String>{
        let mut items:Vec<_>=self.read().into_iter().filter(|(_,p)|p.y>515.).collect();
        items.sort_by(|a,b|a.1.x.total_cmp(&b.1.x));
        items.into_iter().map(|(s,_)|s).collect()
    }
}

#[test]
fn direct_buttons_match_requesting_incoming_and_redial(){
    let mut s=Scene::new();
    assert_eq!(s.bottom(),["Вкл. видео","Отменить","Позвонить"]);
    s.view.stage=Stage::Incoming;
    assert_eq!(s.bottom(),["Вкл. видео","Отклонить","Принять","Выкл. звук"]);
    s.view.stage=Stage::Busy;
    assert_eq!(s.bottom(),["Вкл. видео","Отменить","Перезвонить","Выкл. звук"]);
    let mic=s.label("Выкл. звук");
    s.press(Some(mic),Secondary);
    assert!(s.panel.dialog.is_none()&&!s.view.muted);
    s.press(Some(mic),Primary);
    assert!(s.view.muted);
    s.view.request(false);
    assert_eq!(s.bottom(),["Экран","Вкл. видео","Завершить","Вкл. звук"]);
    let hangup=s.label("Завершить");
    s.press(Some(hangup),Secondary);
    assert!(!s.view.attempt.cancelled());
    s.press(Some(hangup),Primary);
    assert!(s.view.attempt.cancelled());
    assert!(s.bottom().is_empty());
    assert_eq!(status(&s.view),"Завершение...");
}

#[test]
fn corner_device_menu_keeps_call_controls_and_global_preferences_separate(){
    let mut s=Scene::new();
    s.view.request(false);
    s.view.stage=Stage::Connected;
    s.view.other_muted=true;
    s.app.settings.audio.output=Some(device("normal"));
    assert!(s.label("У Kevin выключен микрофон").y<440.);
    let audio=pos2(478.,466.);
    s.press(Some(audio),Secondary);
    assert!(!s.read().iter().any(|(label,_)|label=="Микрофон"));
    s.press(Some(audio),Primary);
    assert!(s.label("Колонки и наушники").y<s.label("Микрофон").y);
    let speaker=s.label("USB speaker");
    s.press(Some(speaker),Secondary);
    assert!(s.app.settings.audio.calls.is_none());
    s.press(Some(speaker),Primary);
    assert_eq!(s.app.settings.audio.call_devices().output,Some(device("USB speaker")));
    assert_eq!(s.app.settings.audio.output,Some(device("normal")));
    let input=s.label("USB mic");
    s.press(Some(input),Primary);
    assert_eq!(s.app.settings.audio.call_devices().input,Some(device("USB mic")));
    s.press(None,Primary);
    assert!(!s.read().iter().any(|(label,_)|label=="USB mic"));
    s.press(Some(pos2(342.,466.)),Primary);
    let second=s.label("Webcam B");
    s.press(Some(second),Primary);
    assert_eq!(s.app.settings.audio.camera.as_deref(),Some("camera-b"));
    assert!(!s.view.camera && !s.view.muted);
    let default=s.label("По умолчанию");
    s.press(Some(default),Primary);
    assert!(s.app.settings.audio.camera.is_none());
    s.press(None,Primary);
    assert!(!s.view.attempt.cancelled());
}

impl Scene {
    fn room()->(Self,tokio::sync::mpsc::UnboundedReceiver<Command>){
        let mut s=Self::new();
        s.view.kind=Kind::Group{broadcast:false};
        s.view.title="Testa".into();
        s.view.muted=true;
        s.view.stage=Stage::Connected;
        s.view.room.manager=true;
        s.view.room.messages=true;
        s.view.room.can_video=true;
        let (handle,rx)=crate::telegram::TelegramHandle::capture();
        s.app.worker=Some(handle);
        s.read();
        (s,rx)
    }
    fn hit(&mut self,caption:&str){
        let point=self.label(caption);
        self.press(Some(point),Primary);
        self.read();
    }
    fn menu(&mut self){
        self.press(Some(pos2(31.,26.)),Primary);
        self.read();
        assert!(self.panel.menu);
    }
}

#[test]
fn group_recording_requires_both_steps_and_sends_one_scoped_command(){
    for portrait in [None,Some(false),Some(true)] {
        let (mut s,mut rx)=Scene::room();
        s.menu();
        s.hit("Начать запись");
        let toggle=s.label("Также записать видео");
        s.press(Some(toggle),Secondary);
        assert!(matches!(s.panel.dialog,Some(Dialog::RecordSetup{video:false,..})));
        if let Some(vertical)=portrait{
            s.press(Some(toggle),Primary);
            for _ in 0..16{s.frame(vec![]);}
            assert!(s.label("Выберите формат видео").y<310.);
            if vertical{s.press(Some(pos2(270.,366.)),Primary);}
        }
        s.hit("Продолжить");
        assert!(matches!(&s.panel.dialog,Some(Dialog::RecordTitle(t,p)) if t.is_empty() && *p==portrait));
        assert!(rx.try_recv().is_err());
        s.frame(vec![egui::Event::Text("  Демонстрация  ".into())]);
        s.hit("Начать");
        assert!(s.panel.dialog.is_none());
        assert!(matches!(rx.try_recv(),Ok(Command::Call(Action::Change(token,Control::Record{start:true,title:Some(title),portrait:p}))) if token==s.view.token() && title=="Демонстрация" && p==portrait));
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn stale_recording_menu_cannot_start_stop_or_rename_during_rights_change(){
    let (mut s,mut rx)=Scene::room();
    s.menu();
    s.hit("Изменить название чата");
    assert!(matches!(&s.panel.dialog, Some(Dialog::Rename(title)) if title.is_empty()));
    s.hit("Сохранить");
    s.menu();
    s.hit("Начать запись");
    s.hit("Продолжить");
    s.press(None,Primary);
    assert!(s.panel.dialog.is_none());
    s.menu();
    s.hit("Начать запись");
    s.hit("Продолжить");
    s.view.room.recording=true;
    s.read();
    assert!(s.panel.dialog.is_none());
    s.menu();
    s.hit("Остановить запись");
    s.view.room.manager=false;
    s.read();
    assert!(s.panel.dialog.is_none());
    s.menu();
    let texts=s.read();
    assert!(!texts.iter().any(|(v,_)|v.contains("запис")||v.contains("название")||v.contains("Завершить")));
    assert!(rx.try_recv().is_err());
}

#[test]
fn ordinary_exit_leaves_the_room_running_even_for_an_owner(){
    let (mut s,mut rx)=Scene::room();
    s.hit("Выйти");
    assert!(matches!(s.panel.dialog,Some(Dialog::Exit(false))));
    assert!(s.label("Завершить видеочат").y<310.);
    let cancel=s.label("Отмена");
    assert!((cancel.y-329.).abs()<2.);
    s.hit("Отмена");
    assert!(rx.try_recv().is_err());
    s.hit("Выйти");
    s.press(Some(pos2(305.,329.)),Primary);
    assert!(matches!(rx.try_recv(),Ok(Command::Call(Action::Change(_,Control::Leave{end_for_all:false})))));
}

fn fake_contact(client:&grammers_client::Client,id:i64,text:&str)->Peer{
    use grammers_tl_types::{types::User,Serializable,Deserializable};
    let mut bytes=Vec::new();
    let mut write=|data:&[u8]|bytes.extend_from_slice(data);
    3u32.serialize(&mut write); // access_hash, first_name
    0u32.serialize(&mut write);
    id.serialize(&mut write);
    8i64.serialize(&mut write);
    text.to_owned().serialize(&mut write);
    let raw=User::from_bytes(&bytes).unwrap();
    Peer::User(grammers_client::peer::User::from_raw(client,raw.into()))
}

#[tokio::test]
async fn group_invite_rows_filter_duplicates_and_never_add_contacts_without_confirmation(){
    use crate::telegram::calls::InvitePage;
    let pool=grammers_mtsender::SenderPool::new(std::sync::Arc::new(grammers_session::storages::MemorySession::default()),1);
    let client=grammers_client::Client::new(pool.handle);
    let (mut s,mut rx)=Scene::room();
    s.view.room.can_send=true;
    s.view.room.join_as=1;
    s.hit("Пригласить");
    let request=match rx.try_recv().unwrap(){
        Command::Call(Action::Change(_,Control::FindInvitees{request,..}))=>request,
        _=>panic!("expected only a read-only picker request"),
    };
    let page=InvitePage{members:vec![fake_contact(&client,22,"Member")],
        contacts:vec![fake_contact(&client,22,"Member"),fake_contact(&client,33,"Contact")],next:None};
    s.panel.invite_page(uuid::Uuid::new_v4(),Ok(page.clone()));
    assert!(s.read().iter().all(|(l,_)|l!="Member"));
    s.panel.invite_page(request,Ok(page));
    assert_eq!(s.read().iter().filter(|(label,_)|label=="Member").count(),1);
    assert!(s.label("Участники группы").y<s.label("Контакты").y);
    s.frame(vec![egui::Event::Text("cont".to_owned())]);
    assert_eq!(s.read().iter().filter(|(v,_)|v=="Результаты поиска").count(),1);
    s.press(None,Primary);
    assert!(s.label("Контакты").y<320.);
    let member=s.label("Member");
    s.press(Some(member),Secondary);
    assert_eq!(s.read().iter().filter(|(v,_)|v=="Member").count(),1);
    s.hit("Contact");
    s.hit("Пригласить");
    assert!(matches!(s.panel.dialog,Some(Dialog::ConfirmInvite(..))));
    s.press(None,Primary);
    assert!(matches!(s.panel.dialog,Some(Dialog::Invite(..))));
    s.hit("Пригласить");
    assert!(matches!(s.panel.dialog,Some(Dialog::ConfirmInvite(..))));
    assert!(!std::iter::from_fn(||rx.try_recv().ok()).any(|c|matches!(c,Command::Call(Action::Change(_,Control::Invite{..})))));
    s.hit("Пригласить");
    let invites:Vec<_>=std::iter::from_fn(||rx.try_recv().ok()).filter_map(|cmd|match cmd{
        Command::Call(Action::Change(_,Control::Invite{users,add}))=>Some((users.len(),add)),
        _=>None
    }).collect();
    assert_eq!(invites,vec![(1,vec![33])]);
}

#[tokio::test]
async fn conference_switches_media_without_toggling_selection_or_adding_to_group(){
    use crate::telegram::calls::InvitePage;
    let pool=grammers_mtsender::SenderPool::new(std::sync::Arc::new(grammers_session::storages::MemorySession::default()),1);
    let client=grammers_client::Client::new(pool.handle);
    let (mut s,mut rx)=Scene::room();
    s.view.kind=Kind::Conference;
    s.hit("Добавить участников");
    let request=match rx.try_recv().unwrap(){
        Command::Call(Action::Change(_,Control::FindInvitees{request,..}))=>request,
        _=>panic!("expected only a read-only picker request"),
    };
    s.panel.invite_page(request,Ok(InvitePage{contacts:vec![fake_contact(&client,33,"Contact")],..Default::default()}));
    assert!(!s.read().iter().any(|(v,_)|v=="Позвонить"));
    let link=s.label("Пригласить по ссылке");
    let contact=s.label("Contact");
    assert!(contact.y>link.y);
    let video=pos2(344.,contact.y+10.);
    let audio=pos2(304.,contact.y+10.);
    s.press(Some(video),Secondary);
    assert!(!s.read().iter().any(|(v,_)|v=="Позвонить"));
    s.press(Some(video),Primary);
    s.read();
    s.press(Some(video),Primary);
    assert!(s.label("Позвонить").y>400.);
    let pos=s.label("Contact");
    s.press(Some(pos2(audio.x,pos.y+10.)),Primary);
    s.hit("Позвонить");
    assert!(s.panel.dialog.is_none());
    let mut commands=std::iter::from_fn(||rx.try_recv().ok()).filter(|c|!matches!(c,Command::LoadAvatar{..}));
    let Some(Command::Call(Action::Change(_,Control::Invite{users,add})))=commands.next() else {panic!("expected a conference invite")};
    assert_eq!(users.len(),1);
    assert!(!users[0].video,"expected an audio invite at {audio:?}, contact {pos:?}");
    assert!(add.is_empty());
    assert!(commands.next().is_none());
}

#[test]
fn direct_preview_cancel_does_not_issue_a_call(){
    let mut s=Scene::new();
    let (handle,mut rx)=crate::telegram::TelegramHandle::capture();
    s.app.worker=Some(handle);
    let mut frame=|events|{
        let rect=Rect::from_min_size(Pos2::ZERO,vec2(720.,540.));
        let mut keep=true;
        let mut out=s.ctx.run_ui(egui::RawInput{screen_rect:Some(rect),events,..Default::default()},|ui|{
            keep=s.panel.direct(ui,&mut s.app,rect,&mut s.view);
        });
        out.textures_delta.clear();
        keep
    };
    assert!(frame(vec![]));
    let pos=pos2(360.,486.);
    for button in [Secondary,Primary]{
        for pressed in [true,false] {
            assert_eq!(frame(vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{
                pos,button,pressed,modifiers:egui::Modifiers::NONE
            }]),button==Secondary||pressed);
        }
    }
    assert_eq!(s.view.stage,Stage::Preview);
    while let Ok(cmd)=rx.try_recv(){assert!(!matches!(cmd,Command::Call(_)));}
}

#[test]
fn top_bar_call_popup_requires_right_click_and_a_menu_choice(){
    use super::super::phone_menu;
    for (label,video) in [("Звонок",false),("Вкл. видео",true)]{
        let ctx=egui::Context::default();
        let pos=pos2(310.,35.);
        let mut choice=None;
        let mut frame=|button:Option<(Pos2,egui::PointerButton,bool)>|{
            let events=button.map_or_else(Vec::new,|(pos,button,pressed)|vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button,pressed,modifiers:egui::Modifiers::NONE}]);
            let rect=Rect::from_min_size(Pos2::ZERO,vec2(540.,540.));
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(rect),events,..Default::default()},|ui|{
                let resp=ui.interact(Rect::from_center_size(pos,Vec2::splat(40.)),ui.scope_id().with("phone"),Sense::click());
                if let Some(v)=phone_menu(&resp){assert!(choice.replace(v).is_none());}
            });
            out.textures_delta.clear();
            out.shapes.iter().filter_map(|s|match &s.shape{
                egui::Shape::Text(text)=>Some((text.galley.job.text.clone(),text.pos+text.galley.size()*0.5)),
                _=>None
            }).collect::<Vec<_>>()
        };
        frame(None);
        for pressed in [true,false]{frame(Some((pos,Primary,pressed)));}
        assert!(frame(None).is_empty());
        for pressed in [true,false]{frame(Some((pos,Secondary,pressed)));}
        frame(None);
        let rows=frame(None);
        assert_eq!(rows.iter().map(|(s,_)|s.as_str()).collect::<Vec<_>>(),["Звонок","Вкл. видео"]);
        let point=rows.iter().find(|(s,_)|s==label).unwrap().1;
        for pressed in [true,false]{frame(Some((point,Primary,pressed)));}
        assert_eq!(choice,Some(video));
    }
}

#[test]
fn group_panel_fits_title_between_buttons_and_uses_compact_member_rows() {
    use crate::telegram::calls::Participant;
    let (mut s,mut rx)=Scene::room();
    s.view.room.join_as=s.app.account.id;
    s.view.room.can_send=true;
    s.view.title="A very long title of a voice chat which would cover the caption buttons".to_owned();
    s.view.room.members=[1_i64,2].into_iter().map(|id| Participant {
        id,peer:None,name:format!("Person {id}"),about:format!("Profile {id}"),
        me:id==1,muted:true,locked:false,raised:false,volume:10_000,muted_by_me:false,source:id as i32,
    }).collect();
    s.view.room.total=2;
    let all=s.read();
    let (title,center)=all.iter().find(|(t,_)|t.starts_with("A very")).unwrap();
    assert!(title.ends_with('…') && title.len() > 17, "{title}");
    assert!((125.0..=144.0).contains(&center.x),"{center:?}");
    assert!((s.label("2 участника").x-190.).abs()<=1.);
    let first=s.label("Person 1");
    let second=s.label("Person 2");
    assert!((first.y-73.).abs()<=1.5,"{first:?}");
    assert!((second.y-first.y-52.).abs()<0.1);
    assert!((s.label("Profile 1").y-first.y-19.).abs()<=1.);
    let invite=s.label("Пригласить");
    assert!((invite.y-189.).abs()<=1.5);
    s.press(Some(second), Secondary);
    assert!(matches!(s.panel.dialog,Some(Dialog::Member(2,_))));
    while let Ok(command)=rx.try_recv() {
        assert!(matches!(command,Command::LoadAvatar {..}));
    }
    s.panel.dialog=None;
    s.view.title="Testa".into();
    assert!((s.label("Testa").x-190.).abs()<=1.);
}

#[test]
fn connecting_mic_cannot_queue_an_unmute_and_connected_mic_uses_the_call_token() {
    let (mut s,mut rx)=Scene::room();
    s.view.room.total=2;
    s.view.stage=Stage::Connecting;
    let mic = s.label(tr("lng_group_call_connecting","Соединение..."))-vec2(0.,38.);
    s.press(Some(mic),Primary);
    assert!(rx.try_recv().is_err());
    s.view.stage=Stage::Connected;
    s.read();
    s.press(Some(mic),Secondary);
    assert!(rx.try_recv().is_err());
    s.press(Some(mic),Primary);
    assert!(matches!(rx.try_recv(),Ok(Command::Call(Action::Change(token,Control::Muted(false)))) if token==s.view.token()));
    assert!(rx.try_recv().is_err());
}
