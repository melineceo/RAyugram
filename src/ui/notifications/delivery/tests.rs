use super::*;
use crate::app::{history_test_message,test_dialog};
use crate::telegram::{filters::{FilterDialog,PeerClass},settings_notifications::Values};

fn setup()->App{
    let ctx=egui::Context::default();
    let mut app=App::isolated(&ctx);
    app.account.id=20;
    app.account.name="Второй".into();
    app.screen=Screen::Main;
    let mut c=test_dialog(88);
    c.title="Личный чат".into();
    app.chats.push(c);
    app.filter_dialogs.insert(88,FilterDialog{
        chat_id:88,class:PeerClass::Contact,folder_id:Some(0),muted:false,silent_posts:None,
        mute_until:None,tone:None,timer_access:Default::default(),history_ttl:0,admin_access:Default::default(),
        channel_menu:None,private_attachments:Default::default(),can_post_messages:false,notification_exception:true,notification_reply:Access::Allowed,
        no_forwards:false,channel_pts:Default::default(),read_inbox_max_id:0,unread_count:1,forum_badge:None,unread_mark:false,unread_mentions_count:0,fake_unread_while_opened:false,
    });
    app.notifications[Category::Private as usize].values=Some(Values{until:0,tone:Tone::Ringtone(48)});
    app
}
fn notice()->MessageNotification{MessageNotification{pinned:false,silent:false,mentioned:false}}
fn message(id:i32)->Message{
    let mut msg=history_test_message(id);
    msg.timestamp=crate::telegram::clock::server_time();
    msg
}
fn incoming(app:&mut App,id:i32){
    enqueue(app,88,None,&message(id),Some(notice()),true);
}
fn alert(app:&mut App)->Alert{
    incoming(app,1);
    app.alerts.traffic.pending.pop_front().unwrap().alert
}
fn stack(p:&Prefs)->Stack<'_>{
    Stack{prefs:p,focused:false,accounts:false,policy:Policy::default(),screen:None,
        visible:0,offset:0.,total:0,now:Instant::now()+Duration::from_secs(2),hovered:false,open:None,ringing:false}
}
#[test]
fn notification_tray_restores_exact_switches_even_after_restart(){
    for sound in [true,false]{
        for flash_taskbar in [true,false]{
            let mut p=Prefs{sound,flash_taskbar,..Default::default()};
            p.tray_toggle();
            assert!(!p.desktop&&!p.sound&&!p.flash_taskbar);
            let mut p:Prefs=serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
            p.tray_toggle();
            assert!(p.desktop);
            assert_eq!((p.sound,p.flash_taskbar),(sound,flash_taskbar));
        }
    }
}
#[test]
fn notifications_group_albums_defer_visual_only_and_drop_duplicates(){
    let mut app=setup();
    for id in [1,2,3,2]{
        let mut msg=message(id);
        msg.grouped_id=Some(31);
        enqueue(&mut app,88,None,&msg,Some(notice()),true);
    }
    let q=&app.alerts.traffic.pending;
    assert_eq!(q.len(),1);
    let ring=q[0].ring.unwrap();
    assert!(q[0].after>=ring+GROUP_DELAY);
    let p=Prefs::default();
    let mut s=stack(&p);
    s.now=ring;
    flush(&mut app,&mut s,false);
    assert!(s.ringing&&app.alerts.traffic.custom.is_empty());
    s.ringing=false;
    s.now+=Duration::from_millis(1100);
    flush(&mut app,&mut s,false);
    assert!(!s.ringing);
    assert_eq!(app.alerts.traffic.custom.len(),1);
    app.alerts.read(88);
    assert!(!app.alerts.traffic.active());
}

#[test]
fn startup_and_reconnect_do_not_replay_history_or_hide_first_live_message(){
    let window=LiveWindow(100);
    assert!(!window.accepts(99,100));
    assert!(window.accepts(100,100));
    assert!(window.accepts(101,103));
    assert!(!window.accepts(101,180));
    assert!(!window.accepts(180,101));
    assert!(!window.accepts(0,180));
    let mut app=setup();
    for id in 1..=100 {
        let mut old=message(id);
        old.timestamp-=3600;
        enqueue(&mut app,88,None,&old,Some(notice()),true);
    }
    assert!(app.alerts.traffic.recent.is_empty());
    incoming(&mut app,101);
    assert_eq!(app.alerts.traffic.pending.len(),1);
    app.alerts.connected();
    incoming(&mut app,101);
    assert!(!app.alerts.traffic.active());
    incoming(&mut app,102);
    let prefs=Prefs::default();
    let mut s=stack(&prefs);
    flush(&mut app,&mut s,false);
    assert!(s.ringing);
    assert_eq!(app.alerts.traffic.custom.len(),1);
    assert_eq!(app.alerts.traffic.custom[0].alert.target.message,102);
}

#[test]
fn mute_cannot_be_bypassed_by_a_mention_and_partial_read_preserves_newer_messages(){
    let mut app=setup();
    app.filter_dialogs.get_mut(&88).unwrap().mute_until=Some(i32::MAX);
    let mut msg=message(1);
    msg.sender_id=Some(17);
    enqueue(&mut app,88,None,&msg,Some(MessageNotification{mentioned:true,..notice()}),true);
    assert!(!app.alerts.traffic.active());
    app.filter_dialogs.get_mut(&88).unwrap().mute_until=Some(0);
    incoming(&mut app,2);
    incoming(&mut app,3);
    app.alerts.read_through(88,2);
    assert_eq!(app.alerts.traffic.pending.len(),1);
    assert_eq!(app.alerts.traffic.pending[0].alert.target.message,3);
    let prefs=Prefs::default();
    let mut s=stack(&prefs);
    flush(&mut app,&mut s,false);
    let popup=&mut app.alerts.traffic.custom[0];
    assert!(popup.expired_in_queue(s.now+DELIVERY_GRACE,DELIVERY_GRACE));
    popup.retry("draft".into());
    assert!(!popup.expired_in_queue(s.now+DELIVERY_GRACE,DELIVERY_GRACE));
}

#[test]
fn topic_alerts_wait_for_real_settings_and_obey_both_kinds_of_override() {
    use crate::telegram::settings_notifications::PeerValues;
    let mut app = setup();
    app.chats[0].forum = true;
    app.chats[0].kind = crate::model::ChatKind::Group;
    app.notifications[Category::Groups as usize].values = Some(Values { until: 0, tone: Tone::Default });
    let p = Prefs::default();
    let mut s = stack(&p);
    let mut post = message(1);
    post.forum_topic_id = Some(9);
    enqueue(&mut app, 88, None, &post, Some(notice()), false);
    flush(&mut app, &mut s, false);
    assert_eq!(app.alerts.traffic.pending.len(), 1);
    assert!(!s.ringing && app.alerts.traffic.custom.is_empty());
    app.alerts.set_topic(88, 9, None, PeerValues { until: Some(i32::MAX), tone: None });
    app.alerts.set_topic(88, 9, Some(1), PeerValues::default());
    flush(&mut app, &mut s, false);
    assert!(!s.ringing && !app.alerts.traffic.active(), "a late RPC must not undo the newer mute");
    app.filter_dialogs.get_mut(&88).unwrap().mute_until = Some(i32::MAX);
    app.alerts.seed_topic(88, 1, Some(PeerValues::default()));
    incoming(&mut app, 2);
    flush(&mut app, &mut s, false);
    assert!(!s.ringing && !app.alerts.traffic.active(), "General inherits its parent mute");
    app.alerts.set_topic(88, 9, None, PeerValues { until: Some(0), tone: Some(Tone::None) });
    post.id = 3;
    enqueue(&mut app, 88, None, &post, Some(notice()), false);
    flush(&mut app, &mut s, false);
    assert!(!s.ringing, "topic sound can be off while visual notifications are enabled");
    assert_eq!(app.alerts.traffic.custom.len(), 1);
    assert_eq!(app.alerts.traffic.custom[0].alert.target.message, 3);
}

#[test]
fn focused_and_read_topics_do_not_suppress_other_threads() {
    let mut app = setup();
    app.selected_chat = Some(88);
    app.forum.chat = Some(88);
    let mut t = alert(&mut app).target;
    t.forum = Some(9);
    assert!(!t.visible(&app, true), "topics list is not the conversation");
    app.forum.selected = Some(9);
    assert!(t.visible(&app, true));
    assert!(!t.visible(&app, false));
    t.forum = Some(8);
    assert!(!t.visible(&app, true));
    for (id, topic) in [(2, 9), (3, 8), (4, 9)] {
        let mut msg = message(id);
        msg.forum_topic_id = Some(topic);
        enqueue(&mut app, 88, None, &msg, Some(notice()), false);
    }
    app.alerts.read_topic(88, 9, 3);
    assert_eq!(app.alerts.traffic.pending.iter().map(|w| w.alert.target.message).collect::<Vec<_>>(), [3,4]);
    app.alerts.connected();
    assert!(!app.alerts.traffic.active());
}

#[test]
fn notification_privacy_permissions_and_account_targeting_are_rechecked(){
    let mut app=setup();
    let a=alert(&mut app);
    let c=&app.chats[0];
    let body=|v|content(&app,c,&a,v,true);
    let hidden=body(NotifyView::Hidden);
    assert_eq!(hidden.title,"RAyugram");
    assert!(hidden.subtitle.is_empty()&&!hidden.picture&&!hidden.reply&&!hidden.mark);
    let label=body(NotifyView::Name);
    assert_eq!(label.title,"Личный чат ➜ Второй");
    assert_eq!(label.body,hidden.body);
    assert!(label.picture&&!label.mark&&!label.reply);
    let visible=body(NotifyView::Preview);
    assert!(visible.mark&&visible.reply&&visible.picture);
    assert_eq!(visible.body,"1");
    app.filter_dialogs.get_mut(&88).unwrap().notification_reply=Access::Denied;
    assert!(!can_reply(&app,&app.chats[0],a.target));
    app.auth_generation+=1;
    assert!(!a.target.belongs(&app));
    a.target.open(&mut app);
    assert_eq!(app.selected_chat,None);
}
#[test]
fn notification_masks_login_and_utf16_spoilers_before_passing_to_windows(){
    let mut msg=message(5);
    msg.formatted=crate::text::entities::TextWithEntities::plain("🥳 1234! Дальше".to_owned());
    assert_eq!(teaser(777000,&msg,None),"🥳 ••••! Дальше");
    msg.formatted.entities.push(crate::text::entities::Entity::new(EntityKind::Spoiler,crate::text::offsets::Utf16Range::new(3,4)));
    assert_eq!(teaser(88,&msg,None),"🥳 ••••! Дальше");
}
#[test]
fn notification_uses_overrides_silent_messages_still_appear_and_reads_cancel(){
    let mut app=setup();
    let mut p=Prefs::default();
    let c=Category::Private;
    p.volume=74;
    p.volumes.insert(crate::ui::notifications::level_key(20,c,None),57);
    p.volumes.insert(crate::ui::notifications::level_key(20,c,Some(88)),22);
    assert_eq!(crate::ui::notifications::delivery_level(&p,20,c,88),22);
    assert_eq!(crate::ui::notifications::delivery_level(&p,20,c,99),57);
    assert_eq!(crate::ui::notifications::delivery_level(&p,21,c,88),74);
    assert_eq!(tone(&app,c,88),Tone::Ringtone(48));
    app.filter_dialogs.get_mut(&88).unwrap().tone=Some(Tone::None);
    let mut s=stack(&p);
    incoming(&mut app,51);
    flush(&mut app,&mut s,false);
    assert!(!s.ringing);
    assert_eq!(app.alerts.traffic.custom.len(),1);
    app.filter_dialogs.get_mut(&88).unwrap().tone=None;
    enqueue(&mut app,88,None,&message(52),Some(MessageNotification{silent:true,..notice()}),true);
    flush(&mut app,&mut s,false);
    assert_eq!(app.alerts.traffic.custom.len(),2);
    assert!(!s.ringing);
    app.alerts.deleted(None,&HashSet::from([51]));
    assert_eq!(app.alerts.traffic.custom[0].alert.target.message,52);
    incoming(&mut app,53);
    app.alerts.read(88);
    assert!(!app.alerts.traffic.active());
}
#[test]
fn notification_rechecks_suppression_after_waiting_for_dialog_and_before_showing(){
    let mut app=setup();
    let p=Prefs{from_all:false,..Default::default()};
    let mut s=stack(&p);
    incoming(&mut app,1);
    app.filter_dialogs.get_mut(&88).unwrap().mute_until=Some(i32::MAX);
    flush(&mut app,&mut s,false);
    assert!(!s.ringing&&!app.alerts.traffic.active());
    app.filter_dialogs.get_mut(&88).unwrap().mute_until=Some(0);
    incoming(&mut app,2);
    process(&mut app,&mut s,false);
    assert!(!app.alerts.traffic.active());
    incoming(&mut app,3);
    app.selected_chat=Some(88);
    flush(&mut app,&mut s,true);
    assert!(!app.alerts.traffic.active());
    app.selected_chat=None;
    app.settings.notifications.pinned_messages=false;
    enqueue(&mut app,88,None,&message(4),Some(MessageNotification{pinned:true,..notice()}),true);
    flush(&mut app,&mut s,false);
    assert!(!app.alerts.traffic.active());
}

#[test]
fn notification_popup_accepts_left_right_reply_close_and_escape(){
    use egui::{Event,Key,Modifiers,PointerButton::*,RawInput,pos2};
    let mut app=setup();
    let a=alert(&mut app);
    let ctx=app.context.clone();
    let info=content(&app,&app.chats[0],&a,NotifyView::Preview,false);
    let paint=|view:&mut popup::Popup,events:Vec<Event>|{
        let size=egui::vec2(320.,view.height());
        let mut action=None;
        let mut output=ctx.run_ui(RawInput{events,screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),
            predicted_dt:0.11,..Default::default()},|ui|{
            let result=view.paint(ui,&app,&info);
            if result.is_some(){action=result;}
        });
        output.textures_delta.clear();
        action
    };
    let click=|view:&mut popup::Popup,pos,button|{
        for _ in 0..3{paint(view,vec![Event::PointerMoved(pos)]);}
        for pressed in [true,false]{
            let result=paint(view,vec![Event::PointerMoved(pos),Event::PointerButton{pos,button,pressed,modifiers:Modifiers::NONE}]);
            if result.is_some(){return result;}
        }
        None
    };
    let key=|key|Event::Key{key,physical_key:None,pressed:true,repeat:false,modifiers:Modifiers::NONE};
    let mut p=popup::Popup::new(a.clone());
    assert_eq!(click(&mut p,pos2(85.,50.),Primary),Some(Action::Open));
    assert_eq!(click(&mut p,pos2(85.,50.),Secondary),Some(Action::Dismiss));
    paint(&mut p,vec![Event::PointerButton{pos:pos2(85.,50.),button:Secondary,pressed:false,modifiers:Modifiers::NONE}]);
    assert_eq!(click(&mut p,pos2(302.,17.),Primary),Some(Action::Dismiss));
    assert_eq!(click(&mut p,pos2(263.,53.),Primary),None);
    assert!(p.editing());
    paint(&mut p,vec![]);
    paint(&mut p,vec![Event::Text("Из уведомления".into())]);
    assert_eq!(paint(&mut p,vec![key(Key::Enter)]),Some(Action::Reply("Из уведомления".into())));
    assert_eq!(paint(&mut p,vec![key(Key::Escape)]),Some(Action::Dismiss));
}
