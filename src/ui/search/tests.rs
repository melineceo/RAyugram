use super::*;

fn frame(ctx: &egui::Context, app: &mut RAyugramApp, events: Vec<egui::Event>) -> SearchState {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(802., 656.))),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        let mut left = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(
            egui::pos2(73., 24.),
            egui::pos2(333., 656.),
        )));
        if search_field(&mut left, app, false) {
            search_results(&mut left, app, &mut Vec::new());
        }
    });
    output.textures_delta.clear();
    load_state(ctx, app)
}

fn click(ctx: &egui::Context, app: &mut RAyugramApp, x: f32, y: f32) -> SearchState {
    press_at(ctx,app,x,y,egui::PointerButton::Primary)
}

fn press_at(ctx: &egui::Context, app: &mut RAyugramApp, x: f32, y: f32, button:egui::PointerButton) -> SearchState {
    let pos = egui::pos2(x, y);
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    frame(ctx, app, vec![])
}

fn escape(ctx: &egui::Context, app: &mut RAyugramApp) -> SearchState {
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
    }
    frame(ctx, app, vec![])
}

#[test]
fn escape_dismisses_confirmation_before_search_and_never_removes_a_chat() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    app.chats.push(crate::app::test_dialog(101));
    app.remember_recent(101);
    frame(&ctx, &mut app, vec![]);
    assert!(click(&ctx, &mut app, 140., 50.).engaged);
    assert!(click(&ctx, &mut app, 290., 125.).confirm_clear);
    let state = escape(&ctx, &mut app);
    assert!(!state.confirm_clear);
    assert!(state.engaged, "cancel closes only the active layer");
    assert!(app.recent_peers.get(101).is_some());
    assert!(!escape(&ctx, &mut app).engaged);
    assert!(app.recent_peers.get(101).is_some());
}

#[test]
fn cancel_search_returns_to_the_dialogs_with_and_without_text() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    app.chats.push(crate::app::test_dialog(822));
    app.remember_recent(822);
    frame(&ctx, &mut app, vec![]);
    for text in ["", "Testa"] {
        assert!(click(&ctx, &mut app, 138., 51.).engaged);
        if !text.is_empty() {
            frame(&ctx, &mut app, vec![egui::Event::Text(text.into())]);
            assert_eq!(app.search, text);
        }
        assert!(!click(&ctx, &mut app, 304., 51.).engaged);
        assert_eq!(app.search, "");
        assert!(!ctx.memory(|m| m.has_focus(input_id())));
    }
}

#[test]
fn recent_modal_and_tab_do_not_follow_a_session_switch() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let mut state = load_state(&ctx, &app);
    state.engaged = true;
    state.confirm_clear = true;
    state.tab = SearchTab::Links;
    save_state(&ctx, &state);
    app.auth_generation += 1;
    let next = load_state(&ctx, &app);
    assert!(!next.engaged && !next.confirm_clear && next.tab == SearchTab::Chats);
}


#[test]
fn recent_context_menu_keeps_the_right_peer_when_rows_move() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    app.account.id=81;
    app.chats.extend([crate::app::test_dialog(101),crate::app::test_dialog(102)]);
    app.remember_recent(102);
    app.remember_recent(101);
    frame(&ctx, &mut app, vec![]);
    click(&ctx, &mut app, 140., 50.);
    press_at(&ctx,&mut app, 152.,170.,egui::PointerButton::Secondary);
    assert!(egui::Popup::is_any_open(&ctx));
    app.remember_recent(102);
    frame(&ctx,&mut app,vec![]);
    // Shifted up by 46. Without folders, remove is the fourth action.
    click(&ctx,&mut app,222.,276.);
    assert!(app.recent_peers.get(101).is_none());
    assert!(app.recent_peers.get(102).is_some());
    assert!(load_state(&ctx,&app).engaged);
    assert_eq!(app.chats.len(),2);
}

#[cfg(windows)]
#[test]
fn download_search_is_local_wheel_accessible_and_dismisses_on_escape_or_jump() {
    use egui::{Event,PointerButton};
    use crate::storage::downloads::tests::{Temp,save};
    let ctx=egui::Context::default();
    let tmp=Temp::new();
    let mut app=RAyugramApp::isolated(&ctx);
    app.account.id=101;
    let catalog=tmp.manager(101);
    app.downloads=Some(catalog.clone());
    app.chats.push(crate::app::test_dialog(-4123));
    assert!(!downloads::available(&app));
    save(&catalog,54,&tmp.0.join("local-fixture.rayu_unknown"),false);
    let until=std::time::Instant::now()+std::time::Duration::from_secs(10);
    while !downloads::available(&app){
        crate::ui::chats::files::refresh(&mut app);
        assert!(std::time::Instant::now()<until,"catalog unavailable");
        std::thread::yield_now();
    }
    // Inspect the actual painted tab positions in the 260 px dialog column.
    let paint=|app:&mut RAyugramApp|{
        let mut response=ctx.run_ui(egui::RawInput{
            screen_rect:Some(Rect::from_min_size(Pos2::ZERO,Vec2::new(802.,656.))),
            ..Default::default()
        },|ui|{
            let mut left=ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(
                egui::pos2(73.,24.),egui::pos2(333.,656.))));
            if search_field(&mut left,app,false){
                search_results(&mut left,app,&mut Vec::new());
            }
        });
        response.textures_delta.clear();
        response.shapes.into_iter().filter_map(|shape|if let egui::Shape::Text(ref t)=shape.shape{
            let pos=t.pos+t.galley.size()*0.5;
            shape.clip_rect.contains(pos).then(||(t.galley.job.text.clone(),pos))
        }else{None}).collect::<Vec<_>>()
    };
    frame(&ctx,&mut app,vec![]);
    assert!(click(&ctx,&mut app,133.,52.).engaged);
    let wheel=|app:&mut RAyugramApp,unit,amount|{
        frame(&ctx,app,vec![Event::PointerMoved(egui::pos2(193.,96.)),Event::MouseWheel{
            unit,phase:egui::TouchPhase::Move,
            source:egui::MouseWheelSource::Unknown,delta:Vec2::new(0.,amount),modifiers:egui::Modifiers::NONE,
        }])
    };
    assert_eq!(wheel(&mut app,egui::MouseWheelUnit::Line,-1.).tabs.offset,120.);
    assert_eq!(wheel(&mut app,egui::MouseWheelUnit::Point,-174.).tabs.offset,294.);
    let tab=|app:&mut RAyugramApp|{
        let labels=paint(app);
        let x=labels.iter().find(|(s,_)|s==downloads::label()).unwrap_or_else(||panic!("{labels:?}")).1.x;
        assert!((80.0..325.0).contains(&x),"{labels:?}");
        x
    };
    let x=tab(&mut app);
    assert!(press_at(&ctx,&mut app,x,95.,PointerButton::Secondary).downloads.is_some());
    let state=frame(&ctx,&mut app,vec![Event::Text("private".into())]);
    assert_eq!(state.downloads.as_deref(),Some("private"));
    assert!(app.search.is_empty()&&app.global_search.request.is_none());
    assert!(click(&ctx,&mut app,304.,50.).downloads.is_some());
    assert_eq!(frame(&ctx,&mut app,vec![Event::Text("fix".into())]).downloads.as_deref(),Some("fix"));
    assert!(paint(&mut app).iter().any(|(name,_)|name.starts_with("local-")));
    assert!(!escape(&ctx,&mut app).engaged);
    assert!(app.search.is_empty()&&app.global_search.request.is_none());
    let reopened=click(&ctx,&mut app,133.,52.);
    assert!(reopened.engaged);
    assert_eq!(reopened.tabs.offset,0.);
    wheel(&mut app,egui::MouseWheelUnit::Line,-2.5);
    let x=tab(&mut app);
    assert!(click(&ctx,&mut app,x,95.).downloads.is_some());
    assert!(!click(&ctx,&mut app,181.,173.).engaged);
    assert_eq!(app.selected_chat,Some(-4123));
    assert!(app.global_search.request.is_none());
    app.ayu.streamer_mode=true;
    assert!(!downloads::available(&app));
}
