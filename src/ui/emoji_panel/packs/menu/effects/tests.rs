use super::*;
use crate::telegram::{TelegramHandle, stickers::test_item};
use crate::ui::emoji_panel::packs::State as Packs;
use egui::{Event, Modifiers, PointerButton};

fn effect(id: i64) -> Arc<Effect> {
    Arc::new(Effect {
        id,
        emoji: "🔥".into(),
        premium: false,
        icon: None,
        sticker: test_item(87),
        around: Some(test_item(56)),
    })
}
fn ready(ctx: &egui::Context) -> App {
    let mut app = App::isolated(ctx);
    app.account.id = 7;
    app.selected_chat = Some(13);
    app.chats.push(crate::app::test_dialog(13));
    app.ayu.show_reactions_panel_in_context_menu = ContextMenuVisibility::Visible;
    app.ayu.sticker_confirmation = false;
    app
}
fn menu(app: &App) -> Menu {
    let mut m = Menu::with(pos2(413., 405.), Origin::Element);
    m.item = Some(test_item(72));
    m.bound(app, Some(13))
}
fn fixture(app: &App) -> Packs {
    let mut packs = Packs::default();
    packs.menu = Some(menu(app));
    packs.effects.owner = Some((app.account.id, app.auth_generation));
    packs.effects.rows = (101..115).map(effect).collect();
    packs.effects.refresh = Some(Instant::now() + Duration::from_secs(60));
    packs
}
fn frame(ctx: &egui::Context, app: &mut App, state: &mut Packs, events: Vec<Event>, escape: bool) {
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
            events,
            ..Default::default()
        },
        |ui| super::super::show(ui, app, state, escape),
    );
    out.textures_delta.clear();
}
fn click(ctx: &egui::Context, app: &mut App, state: &mut Packs, pos: Pos2, button: PointerButton) {
    frame(ctx, app, state, vec![], false);
    frame(ctx, app, state, vec![Event::PointerMoved(pos)], false);
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            state,
            vec![Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            }],
            false,
        );
    }
}

#[test]
fn offer_only_for_stickers_to_a_user_and_respect_extended_menu() {
    let ctx = egui::Context::default();
    let mut app = ready(&ctx);
    let mut m = menu(&app);
    assert!(m.allow_effects);
    assert!(
        !Menu::picker(Pos2::ZERO, Shelf::Gifs, Some(test_item(1)), None, 13)
            .bound(&app, None)
            .allow_effects
    );
    m.origin = Origin::Selector;
    assert!(!m.bound(&app, None).allow_effects);
    app.ayu.show_reactions_panel_in_context_menu = ContextMenuVisibility::VisibleWithModifier;
    assert!(!menu(&app).allow_effects);
    for key in [Modifiers::SHIFT, Modifiers::CTRL] {
        assert!(visible(&app, key));
    }
    app.ayu.show_reactions_panel_in_context_menu = ContextMenuVisibility::Hidden;
    assert!(!visible(&app, Modifiers::CTRL));
    app.ayu.show_reactions_panel_in_context_menu = ContextMenuVisibility::Visible;
    app.selected_chat = Some(-88);
    app.chats.push(crate::app::test_dialog(-88));
    assert!(
        !Menu::picker(Pos2::ZERO, Shelf::Recent, Some(test_item(1)), None, -88)
            .bound(&app, None)
            .allow_effects
    );
}

#[test]
fn fit_whole_cells_and_flip_at_screen_edges() {
    let list: Vec<_> = (1..24).map(effect).collect();
    let p = Panel::from_rows(&list, true);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.));
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(230., 146.));
    let normal = p.layout(bounds, pos2(413., 405.), screen);
    assert_eq!(
        (normal.columns, normal.menu.width(), normal.selector.width()),
        (9, 242., 300.)
    );
    assert_eq!(normal.menu.min, pos2(418., 405.));
    for pt in [
        pos2(955., 1046.),
        pos2(2., 8.),
        pos2(23., 995.),
        pos2(551., 193.),
    ] {
        let r = p.layout(bounds, pt, screen);
        assert!(screen.contains_rect(r.menu) && screen.contains_rect(r.selector));
        assert!(r.menu.top() >= TOP);
    }
}

#[test]
fn both_buttons_open_preview_secondary_opens_options_and_escape_is_layered() {
    for mouse in [PointerButton::Primary, PointerButton::Secondary] {
        let ctx = egui::Context::default();
        let mut app = ready(&ctx);
        let (worker, mut commands) = TelegramHandle::capture();
        app.worker = Some(worker);
        let mut state = fixture(&app);
        click(&ctx, &mut app, &mut state, pos2(420., 376.), mouse);
        let panel = state.effects.panel.as_ref().unwrap();
        assert!(panel.preview.is_some());
        let Command::StickerEffects { request, .. } = commands.try_recv().unwrap() else {
            panic!("expected preview")
        };
        assert!(matches!(*request,Fetch::Preview(ref row,_) if row.id==101));
        click(
            &ctx,
            &mut app,
            &mut state,
            pos2(512., 576.),
            PointerButton::Secondary,
        );
        assert!(
            state
                .effects
                .panel
                .as_ref()
                .unwrap()
                .preview
                .as_ref()
                .unwrap()
                .sub
                .is_some()
        );
        frame(&ctx, &mut app, &mut state, vec![], true);
        assert!(state.menu.is_some());
        assert!(
            state
                .effects
                .panel
                .as_ref()
                .unwrap()
                .preview
                .as_ref()
                .unwrap()
                .sub
                .is_none()
        );
        frame(&ctx, &mut app, &mut state, vec![], true);
        assert!(state.menu.is_none());
        assert!(commands.try_recv().is_err());
    }
}

#[test]
fn only_confirmed_effect_is_sent_and_stale_preview_cannot_retarget() {
    for (stale, silent, confirm) in [
        (false, false, false),
        (false, true, false),
        (true, false, false),
        (false, false, true),
    ] {
        let ctx = egui::Context::default();
        let mut app = ready(&ctx);
        app.ayu.sticker_confirmation = confirm;
        let (worker, mut commands) = TelegramHandle::capture();
        app.worker = Some(worker);
        let mut state = fixture(&app);
        let target = state.menu.as_ref().unwrap().target.unwrap();
        let expected = effect(101).select(target, &test_item(72));
        click(
            &ctx,
            &mut app,
            &mut state,
            pos2(420., 376.),
            PointerButton::Primary,
        );
        assert!(matches!(
            commands.try_recv(),
            Ok(Command::StickerEffects { .. })
        ));
        if stale {
            app.auth_generation += 1;
        }
        if silent {
            click(
                &ctx,
                &mut app,
                &mut state,
                pos2(512., 576.),
                PointerButton::Secondary,
            );
            click(
                &ctx,
                &mut app,
                &mut state,
                pos2(571., 596.),
                PointerButton::Primary,
            );
        } else {
            click(
                &ctx,
                &mut app,
                &mut state,
                pos2(512., 576.),
                PointerButton::Primary,
            );
        }
        if stale || confirm {
            assert_eq!(app.pending_media_send.is_some(), confirm);
            assert!(commands.try_recv().is_err());
        } else {
            let Ok(Command::SendSticker {
                effect: Some(effect),
                item,
                silent: quiet,
                ..
            }) = commands.try_recv()
            else {
                panic!("missing effect")
            };
            assert_eq!((effect, item.doc.id(), quiet), (expected, 72, silent));
        }
    }
}

#[test]
fn category_activates_emoji_matching_and_account_reset_drops_catalog() {
    let ctx = egui::Context::default();
    let mut app = ready(&ctx);
    let mut state = fixture(&app);
    let p = state.effects.prepare(&mut app, true).unwrap();
    p.search.query = "fire".into();
    assert!(!grid::matches(&p.search, &effect(101)));
    p.search.plain_matches =
        std::iter::once(emoji::keywords::base(emoji::find("🔥").unwrap().index)).collect();
    assert!(grid::matches(&p.search, &effect(101)));
    app.auth_generation += 1;
    assert!(state.effects.prepare(&mut app, true).is_none());
    assert!(state.effects.rows.is_empty());
}
