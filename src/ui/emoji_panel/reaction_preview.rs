//! HistoryView::ShowReactionPreview. This layer belongs to the body of
//! the window that received the click, including a detached chat window.
use super::{EmojiPanelState, packs, sticker_selector::preview::Full};
use crate::{
    app::RAyugramApp as App,
    model::{Chat, ChatKind, Message},
    reactions::model::ReactionId,
    telegram::{
        settings_security::labels::tr,
        stickers::{Item, packs::Reference},
    },
    ui::{power, theme::color},
};
use eframe::egui::{
    self, Color32, Context, Event, FontId, Id, Key, Rect, Sense, Ui, Vec2, pos2, vec2,
};

#[derive(Clone)]
struct Press {
    chat: i64,
    message: i32,
    reaction: ReactionId,
}

pub(super) struct Preview {
    owner: (i64, u64, Option<i64>),
    reaction: ReactionId,
    item: Option<Item>,
    full: Option<Full>,
    size: Vec2,
    closing: bool,
}

fn id(ctx: &Context) -> Id {
    Id::unique(("history-reaction-preview", ctx.viewport_id()))
}

fn owner(app: &App) -> (i64, u64, Option<i64>) {
    (app.account.id, app.auth_generation, app.selected_chat)
}

#[derive(Clone, Copy)]
struct CountHover {
    chip: Id,
    point: egui::Pos2,
    since: f64,
    frame: u64,
}

// HistoryInnerWidget::mouseActionUpdate and Ui::Tooltip. A pending count
// stays above the preview until the mouse moves. A disabled chip behind
// the preview may keep that pending tip, but cannot start a new one.
pub(in crate::ui) fn count_tooltip(panel: &EmojiPanelState, hit: &egui::Response, count: u32) {
    if count < 10_000 {
        return;
    }
    let ctx = &hit.ctx;
    let (Some(point), now, true) = ctx.input(|i| (i.pointer.hover_pos(), i.time, i.focused)) else {
        return;
    };
    if !hit.interact_rect.contains(point) {
        return;
    }
    // egui computes hover from the previous frame. When the modal closes,
    // that frame still contains a disabled chip. Re-arm the timer under a
    // stationary cursor as soon as the history is the top layer again.
    let active = hit.hovered()
        || hit.secondary_clicked()
        || (hit.enabled()
            && panel.reaction_preview.is_none()
            && ctx.layer_id_at(point) == Some(hit.layer_id)
            && !ctx.input(|i| i.pointer.any_down()));
    if !active && panel.reaction_preview.is_none() {
        return;
    }
    let key = id(ctx).with("count-tip");
    let frame = ctx.cumulative_frame_nr();
    let previous = ctx.data(|d| d.get_temp::<CountHover>(key)).filter(|old| {
        let delta = (old.point - point).abs();
        old.chip == hit.id && frame <= old.frame + 1 && delta.x + delta.y <= 10.
    });
    let mut hover = match previous {
        Some(old) => old,
        None if active => CountHover {
            chip: hit.id,
            point,
            since: now,
            frame,
        },
        None => return,
    };
    hover.frame = frame;
    if active && hover.point != point && now - hover.since < 0.35 {
        hover.since = now;
        hover.point = point;
    }
    ctx.data_mut(|d| d.insert_temp(key, hover));
    let delay = hover.since + 0.35 - now;
    if delay > 0. {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(delay));
        return;
    }

    crate::ui::widgets::cursor_tooltip(ctx, key, hover.point, crate::ui::chats::decimal_count(count));
}

// HistoryInner and ListWidget handle purchases, WhoReacted and saved tags
// before trying to resolve a preview. Never use one of them as a fallback
// for a missing sticker or issue a toggle from a secondary button.
fn can_preview(chat: &Chat, message: &Message, reaction: &ReactionId) -> bool {
    !message.reactions.reactions_as_tags()
        && !message.reactions.can_see_list()
        && !matches!(reaction, ReactionId::Paid | ReactionId::CustomEmoji(0))
        && !reaction.is_empty()
        && (chat.kind == ChatKind::Channel || (chat.kind == ChatKind::Group && !message.outgoing))
}

pub(in crate::ui) fn request(
    ctx: &Context,
    app: &App,
    chat: &Chat,
    message: &Message,
    reaction: &ReactionId,
) {
    if !can_preview(chat, message, reaction)
        || app.extras.rendering_shot
        || app.emoji_panel.reaction_preview.is_some()
        || (matches!(reaction, ReactionId::Emoji(_))
            && !app.emoji_panel.favorites.animations.contains_key(reaction))
    {
        return;
    }
    claim(ctx, chat, message, reaction);
}

// The paid chip uses the same right-click exclusion zone but opens its
// own dialog, without creating a sticker preview.
pub(in crate::ui) fn claim(ctx:&Context,chat:&Chat,message:&Message,reaction:&ReactionId) {
    let key = id(ctx);
    ctx.data_mut(|d| {
        d.insert_temp(
            key,
            Press {
                chat: chat.id,
                message: message.id,
                reaction: reaction.clone(),
            },
        )
    });
}

pub(in crate::ui) fn claimed(ctx: &Context, chat: i64, message: i32) -> bool {
    let key = id(ctx);
    ctx.data(|d| d.get_temp::<Press>(key))
        .is_some_and(|p| (p.chat, p.message) == (chat, message))
}

fn document<'a>(panel: &'a EmojiPanelState, reaction: &ReactionId) -> Option<&'a Item> {
    match reaction {
        ReactionId::Emoji(_) => panel.favorites.animations.get(reaction),
        ReactionId::CustomEmoji(doc) => panel
            .large
            .document(*doc)
            .or_else(|| {
                panel
                    .custom_recents
                    .iter()
                    .find(|item| item.doc.id() == *doc)
            })
            .or_else(|| panel.media.document(*doc)),
        ReactionId::Paid => None,
    }
}

pub(in crate::ui) fn capture(root: &Ui, app: &mut App) -> bool {
    let current = owner(app);
    let Some(preview) = &mut app.emoji_panel.reaction_preview else {
        return false;
    };
    if preview.owner != current {
        app.emoji_panel.reaction_preview = None;
        return false;
    }
    // Intercept keys before the composer and the global shortcut dispatcher.
    root.input_mut(|i| {
        preview.closing |= i.key_pressed(Key::Escape);
        i.events.retain(|e| {
            !matches!(
                e,
                Event::Key { .. }
                    | Event::Text(_)
                    | Event::Paste(_)
                    | Event::Copy
                    | Event::Cut
                    | Event::Ime(_)
            )
        });
    });
    true
}

pub(in crate::ui) fn show(root: &Ui, app: &mut App, visible: &mut Vec<i64>) {
    let ctx = root.ctx();
    let key = id(ctx);
    let body = crate::ui::window::body_rect(root);
    let request = ctx.data_mut(|d| {
        let press = d.get_temp::<Press>(key);
        if press.is_some() {
            d.remove::<Press>(key);
        }
        press
    });
    let fade = key.with("fade");
    let mut preview = if let Some(press) = request.filter(|p|p.reaction!=ReactionId::Paid) {
        ctx.animate_bool_with_time(fade, false, 0.);
        Preview {
            owner: owner(app),
            reaction: press.reaction,
            item: None,
            full: None,
            size: body.size(),
            closing: false,
        }
    } else if let Some(preview) = app.emoji_panel.reaction_preview.take() {
        preview
    } else {
        return;
    };
    if preview.owner != owner(app) {
        return;
    }
    preview.closing |= preview.size != body.size();
    let opacity =
        ctx.animate_bool_with_time(fade, !preview.closing, power::interface_duration(ctx, 0.15));
    if preview.closing && opacity <= 0. {
        ctx.request_repaint();
        return;
    }

    if preview.item.is_none() {
        preview.item = document(&app.emoji_panel, &preview.reaction).cloned();
    }
    let mut failed = false;
    let mut open = None;
    egui::Area::new(key)
        .movable(false)
        .order(egui::Order::Foreground)
        .fixed_pos(body.min)
        .default_size(body.size())
        .constrain(false)
        .fade_in(false)
        .show(ctx, |ui| {
            ui.set_clip_rect(body);
            ui.multiply_opacity(opacity);
            let (_, background) = ui.allocate_exact_size(body.size(), Sense::click_and_drag());
            ui.painter()
                .rect_filled(body, 0., color("stickerPreviewBg"));
            if let Some(item) = &preview.item {
                failed =
                    !app.emoji_panel
                        .media
                        .draw_full(ui.painter(), body, item, &mut preview.full);
                if let ReactionId::CustomEmoji(doc) = preview.reaction
                    && let Some((pack, name)) = packs::reaction_source(&app.emoji_panel, doc)
                    && !preview.closing
                    && pack_link(ui, body, name)
                {
                    open = Some(Reference::Id(pack));
                }
            } else if let ReactionId::CustomEmoji(doc) = preview.reaction {
                failed = app.emoji_panel.large.failed(doc);
                visible.push(doc);
                let r = Rect::from_center_size(body.center(), Vec2::splat(224.));
                app.emoji_panel
                    .media
                    .paint_inline_preview(ui, doc, r, true, color("windowFg"));
            } else {
                failed = true;
            }
            if background.clicked() {
                preview.closing = true;
                ctx.request_repaint();
            }
        });
    if let Some(reference) = open {
        packs::open(app, reference, None);
    } else if failed {
        app.status_notice = Some((
            "Не удалось открыть стикер".into(),
            std::time::Instant::now(),
        ));
        ctx.request_repaint();
    } else {
        app.emoji_panel.reaction_preview = Some(preview);
    }
}

fn pack_link(ui: &Ui, body: Rect, name: &str) -> bool {
    let text = tr(
        "lng_context_animated_reaction",
        "Эта реакция из набора **{name}**.",
    );
    let mut job = egui::text::LayoutJob::default();
    for (i, part) in text.split("**").enumerate() {
        job.append(
            &part.replace("{name}", name),
            0.,
            egui::TextFormat {
                font_id: FontId::proportional(13.),
                color: color(if i % 2 == 1 {
                    "windowActiveTextFg"
                } else {
                    "windowFg"
                }),
                ..Default::default()
            },
        );
    }
    let width = (ui.painter().layout_job(job.clone()).size().x * 0.5)
        .ceil()
        .min((body.width() - 24.).max(1.));
    job.wrap.max_width = width;
    let lines = ui.painter().layout_job(job);
    let center = pos2(body.center().x, body.top() + body.height() * 0.75);
    let card = Rect::from_center_size(center, vec2(width + 24., lines.size().y * 2. + 7.));
    let click = ui
        .interact(card, ui.scope_id().with("reaction-pack"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.painter().rect_filled(card, 6., color("windowBg"));
    ui.painter()
        .galley(card.min + vec2(12., 3.), lines, Color32::WHITE);
    click.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reactions::model::ReactionsUpdate;
    use crate::telegram::{Command, stickers::test_item};
    use crate::ui::chats::tests::{private_chat, text_message};
    use egui::{Modifiers, PointerButton, Pos2, RawInput};

    #[test]
    fn count_tip_waits_and_only_follows_the_original_chip_into_preview() {
        let ctx = Context::default();
        let mut app = App::isolated(&ctx);
        let chip = Rect::from_min_size(pos2(100., 80.), vec2(74., 22.));
        let check = |app: &App, time, pos, count| {
            let mut out = ctx.run_ui(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(340., 180.))),
                    events: vec![Event::PointerMoved(pos)],
                    ..Default::default()
                },
                |ui| {
                    if app.emoji_panel.reaction_preview.is_some() {
                        ui.disable();
                    }
                    let hit = ui.interact(chip, Id::unique("chip"), Sense::click());
                    count_tooltip(&app.emoji_panel, &hit, count);
                },
            );
            out.textures_delta.clear();
            out.shapes.into_iter().find_map(|shape| match shape.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
        };
        let pos = chip.center();
        assert_eq!(check(&app, 0., pos, 9_999), None);
        assert_eq!(check(&app, 0.4, pos, 9_999), None);
        assert_eq!(check(&app, 0.5, pos, 29_268), None);
        assert_eq!(check(&app, 0.84, pos, 29_268), None);
        app.emoji_panel.reaction_preview = Some(Preview {
            owner: owner(&app),
            reaction: ReactionId::Emoji("🔥".into()),
            item: None,
            full: None,
            size: vec2(340., 180.),
            closing: false,
        });
        assert_eq!(
            check(&app, 0.86, pos, 29_268).as_deref(),
            Some("29\u{a0}268")
        );
        assert_eq!(check(&app, 0.9, pos + vec2(15., 0.), 29_268), None);
        assert_eq!(check(&app, 1.3, pos, 29_268), None);
        app.emoji_panel.reaction_preview = None;
        assert_eq!(check(&app, 1.4, pos, 10_000), None);
        assert_eq!(
            check(&app, 1.8, pos, 10_000).as_deref(),
            Some("10\u{a0}000")
        );
    }

    #[test]
    fn anonymous_post_preview_does_not_replace_tags_people_or_stars() {
        let mut post = text_message(15);
        post.outgoing = false;
        let mut chat = private_chat(30);
        let fire = ReactionId::Emoji("🔥".into());
        assert!(!can_preview(&chat, &post, &fire));
        chat.kind = ChatKind::Channel;
        assert!(can_preview(&chat, &post, &fire));
        assert!(can_preview(&chat, &post, &ReactionId::CustomEmoji(41)));
        assert!(!can_preview(&chat, &post, &ReactionId::Paid));
        post.reactions.apply_update(ReactionsUpdate {
            can_see_list: true,
            ..Default::default()
        });
        assert!(!can_preview(&chat, &post, &fire));
        post.reactions.apply_update(ReactionsUpdate {
            reactions_as_tags: true,
            ..Default::default()
        });
        assert!(!can_preview(&chat, &post, &fire));
    }

    fn frame(ctx: &Context, app: &mut App, time: f64, width: f32, events: Vec<Event>) -> bool {
        let mut escape = false;
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 540.))),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| {
                capture(ui, app);
                escape |= ui.input(|i| i.key_pressed(Key::Escape));
                show(ui, app, &mut Vec::new());
            },
        );
        out.textures_delta.clear();
        escape
    }
    fn press(ctx: &Context, app: &mut App, t: f64) {
        let mut chat = private_chat(9);
        chat.kind = ChatKind::Channel;
        let fire = ReactionId::Emoji("🔥".into());
        app.selected_chat = Some(9);
        app.emoji_panel
            .favorites
            .animations
            .insert(fire.clone(), test_item(222));
        request(ctx, app, &chat, &text_message(8), &fire);
        assert!(claimed(ctx, 9, 8));
        assert!(!claimed(ctx, 9, 7));
        frame(ctx, app, t, 700., vec![]);
        frame(ctx, app, t + 0.4, 700., vec![]);
        assert!(app.emoji_panel.reaction_preview.is_some());
        assert!(!claimed(ctx, 9, 8));
        assert!(
            matches!(app.emoji_panel.media.commands.last(), Some(Command::AvatarSticker { item, side:224, .. }) if item.doc.id()==222)
        );
    }
    #[test]
    fn preview_belongs_to_one_window_consumes_escape_and_releases_its_job() {
        let ctx = Context::default();
        let mut app = App::isolated(&ctx);
        press(&ctx, &mut app, 0.);
        let mut detached = super::super::WindowState::default();
        detached.exchange(&mut app.emoji_panel);
        assert!(app.emoji_panel.reaction_preview.is_none());
        detached.exchange(&mut app.emoji_panel);
        assert_eq!(app.emoji_panel.media.commands.len(), 1);
        assert!(!frame(
            &ctx,
            &mut app,
            1.,
            700.,
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE
            }]
        ));
        frame(&ctx, &mut app, 1.4, 700., vec![]);
        assert!(app.emoji_panel.reaction_preview.is_none());
        assert_eq!(app.selected_chat, Some(9));
        let Command::AvatarSticker { reply, .. } = app.emoji_panel.media.commands.pop().unwrap()
        else {
            panic!()
        };
        assert!(reply.is_closed());
        press(&ctx, &mut app, 2.);
        frame(&ctx, &mut app, 2.8, 720., vec![]);
        frame(&ctx, &mut app, 3.2, 720., vec![]);
        assert!(app.emoji_panel.reaction_preview.is_none());
        press(&ctx, &mut app, 4.);
        app.auth_generation += 1;
        frame(&ctx, &mut app, 4.6, 700., vec![]);
        assert!(app.emoji_panel.reaction_preview.is_none());
    }
    #[test]
    fn custom_reaction_waits_for_its_own_document_and_rejects_stale_data() {
        let ctx = Context::default();
        let mut app = App::isolated(&ctx);
        let mut chat = private_chat(9);
        chat.kind = ChatKind::Channel;
        app.selected_chat = Some(9);
        let message = text_message(8);
        let custom = ReactionId::CustomEmoji(42);
        request(&ctx, &app, &chat, &message, &custom);
        let mut visible = Vec::new();
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(700., 540.))),
                time: Some(0.),
                ..Default::default()
            },
            |ui| show(ui, &mut app, &mut visible),
        );
        out.textures_delta.clear();
        assert!(visible.contains(&42));
        assert!(app.emoji_panel.media.commands.is_empty());
        app.emoji_panel.custom_recents = vec![test_item(43), test_item(42)];
        frame(&ctx, &mut app, 0.25, 700., vec![]);
        let Command::AvatarSticker { item, reply, .. } =
            app.emoji_panel.media.commands.pop().unwrap()
        else {
            panic!()
        };
        assert_eq!(item.doc.id(), 42);
        app.selected_chat = Some(10);
        frame(&ctx, &mut app, 0.5, 700., vec![]);
        assert!(reply.is_closed());
        assert!(app.emoji_panel.reaction_preview.is_none());
        assert!(app.status_notice.is_none());
    }

    #[test]
    fn right_click_keeps_the_preview_and_primary_click_closes_it() {
        let ctx = Context::default();
        let mut app = App::isolated(&ctx);
        press(&ctx, &mut app, 0.);
        let pos = pos2(500., 360.);
        for (button, t) in [(PointerButton::Secondary, 1.), (PointerButton::Primary, 2.)] {
            for pressed in [true, false] {
                frame(
                    &ctx,
                    &mut app,
                    if pressed { t } else { t + 0.04 },
                    700.,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
            frame(&ctx, &mut app, t + 0.12, 700., vec![]);
            frame(&ctx, &mut app, t + 0.55, 700., vec![]);
            assert_eq!(
                app.emoji_panel.reaction_preview.is_some(),
                button == PointerButton::Secondary
            );
        }
    }
}
