use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Vec2, vec2};

use crate::{
    app::RAyugramApp,
    ayu::userpic::{AvatarCorners, DEFAULT_AVATAR_CORNERS},
    model::{Chat, ChatKind, Message},
    reactions::model::{MessageReactions, ReactionCount, ReactionId},
    ui::{
        paint_icon,
        theme::{color, semibold},
    },
};

use super::{MainAction, outgoing_layout, reactions_allowed};

// ui/chat/chat.style, reactionInline* and mediaInBubbleSkip.
const EMOJI_SIZE: f32 = 18.;
const PADDING: Vec2 = vec2(5., 2.);
const RIGHT_PADDING: f32 = 7.;
const CHIP_HEIGHT: f32 = EMOJI_SIZE + 2. * PADDING.y;
const COUNT_SKIP: f32 = 3.;
const CHIP_GAP: f32 = 4.;
const AVATAR_SIZE: f32 = 20.;
const AVATAR_OVERLAP: f32 = 7.;
const AVATAR_STROKE: f32 = 1.;
const MAX_RECENT_AVATARS: u32 = 3;
pub(super) const MEDIA_GAP: f32 = 5.;

struct Chip<'a> {
    reaction: std::borrow::Cow<'a, ReactionCount>,
    people: Vec<i64>,
    count: String,
    width: f32,
}

#[derive(Default)]
pub(super) struct InlineReactions<'a>(Vec<Chip<'a>>);

impl<'a> InlineReactions<'a> {
    pub(super) fn new(ui: &egui::Ui, app: &RAyugramApp, chat: &Chat, message: &'a Message) -> Self {
        let planned = app.channel_tools.paid.planned((chat.id,message.id));
        if (message.reactions.counts().is_empty() && planned==0) || !reactions_allowed(app, chat.id) {
            return Self::default();
        }
        let reactions = &message.reactions;
        let private = chat.kind == ChatKind::Private && app.account.id != 0;
        let show_people = !app.ayu.streamer_mode
            && !reactions.reactions_as_tags()
            && (private || complete_recent_reactions(reactions));
        let paid=reactions.counts().iter().find(|r|r.id==ReactionId::Paid);
        let first=if planned>0 {
            Some(std::borrow::Cow::Owned(ReactionCount{
                id:ReactionId::Paid,
                count:paid.map_or(0,|r|r.count).saturating_add(planned),
                chosen_order:None,
                my:true,
            }))
        }else{paid.map(std::borrow::Cow::Borrowed)};
        let chips = first.into_iter()
            .chain(reactions.counts().iter().filter(|r|r.id!=ReactionId::Paid).map(std::borrow::Cow::Borrowed))
            .map(|reaction| {
                let mut people = Vec::new();
                if show_people && reaction.id != ReactionId::Paid {
                    if private {
                        if !reaction.my || reaction.count > 1 {
                            people.push(chat.id);
                        }
                        if reaction.my {
                            people.push(app.account.id);
                        }
                    } else if let Some(recent) = reactions.recent().get(&reaction.id) {
                        people.extend(recent.iter().map(|entry| entry.peer_id));
                    }
                }
                let mut width = PADDING.x + EMOJI_SIZE;
                let count = if reactions.reactions_as_tags() {
                    let text=app.saved_tags.title(&reaction.id).unwrap_or_default().to_owned();
                    width=super::tags::base_width(ui,&text)+if text.is_empty(){0.}else{COUNT_SKIP};
                    text
                } else if people.is_empty() {
                    let text = crate::model::compact_count(reaction.count);
                    width += COUNT_SKIP
                        + RIGHT_PADDING
                        + ui.painter()
                            .layout_no_wrap(text.clone(), semibold(13.), color("windowFg"))
                            .size()
                            .x;
                    text
                } else {
                    width += AVATAR_SIZE
                        + 2. * AVATAR_STROKE
                        + people.len().saturating_sub(1) as f32 * (AVATAR_SIZE - AVATAR_OVERLAP);
                    String::new()
                };
                Chip {
                    reaction,
                    people,
                    count,
                    width,
                }
            })
            .collect();
        Self(chips)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn single_row_width(&self) -> f32 {
        self.0.iter().map(|chip| chip.width).sum::<f32>()
            + self.0.len().saturating_sub(1) as f32 * CHIP_GAP
    }

    fn slots(&self, width: f32) -> impl Iterator<Item = (&Chip<'a>, Vec2)> {
        self.0.iter().scan(Vec2::ZERO, move |cursor, chip| {
            if cursor.x > 0. && cursor.x + chip.width > width {
                cursor.x = 0.;
                cursor.y += CHIP_HEIGHT + CHIP_GAP;
            }
            let pos = *cursor;
            cursor.x += chip.width + CHIP_GAP;
            Some((chip, pos))
        })
    }

    pub(super) fn height(&self, width: f32, info_width: f32, info_height: f32) -> f32 {
        self.slots(width).last().map_or(0., |(chip, pos)| {
            pos.y
                + CHIP_HEIGHT
                + if pos.x + chip.width + info_width > width {
                    info_height
                } else {
                    0.
                }
        })
    }

    pub(super) fn show(
        &self,
        ui: &mut egui::Ui,
        app: &RAyugramApp,
        chat: &Chat,
        message: &Message,
        action: &mut Vec<MainAction>,
    ) {
        if !self.is_empty() {
            let width = ui.available_width();
            let (rect, _) =
                ui.allocate_exact_size(vec2(width, self.height(width, 0., 0.)), Sense::hover());
            self.paint(ui, app, chat, message, rect, false, action);
        }
    }

    pub(super) fn paint_outside(
        &self,
        ui: &egui::Ui,
        app: &RAyugramApp,
        chat: &Chat,
        message: &Message,
        rect: Rect,
        action: &mut Vec<MainAction>,
    ) {
        self.paint(ui, app, chat, message, rect, true, action);
    }

    fn paint(
        &self,
        ui: &egui::Ui,
        app: &RAyugramApp,
        chat: &Chat,
        message: &Message,
        rect: Rect,
        outside: bool,
        action: &mut Vec<MainAction>,
    ) {
        let outgoing = outgoing_layout(chat, message);
        let base = color(if outgoing {
            "msgFileOutBg"
        } else {
            "msgFileInBg"
        });
        let service_bg = color("msgServiceBg");
        let service_fg = color("msgServiceFg");
        let corners = AvatarCorners::new(
            app.ayu.avatar_corners.clamp(0, DEFAULT_AVATAR_CORNERS),
            DEFAULT_AVATAR_CORNERS,
        )
        .expect("validated avatar corners");
        let radius = corners.radius(f64::from(CHIP_HEIGHT)) as f32;
        let body_color = if outgoing {
            "msgFileThumbLinkOutFg"
        } else {
            "msgFileThumbLinkInFg"
        };
        for (chip, mut pos) in self.slots(rect.width()) {
            if outside && outgoing {
                pos.x = rect.width() - pos.x - chip.width;
            }
            let chip_rect = Rect::from_min_size(rect.min + pos, vec2(chip.width, CHIP_HEIGHT));
            if !ui.is_rect_visible(chip_rect) {
                continue;
            }
            let chosen = chip.reaction.my;
            let paid = chip.reaction.id == ReactionId::Paid;
            let base = if paid { color("creditsBg3") } else { base };
            let (fill, ink) = if outside {
                if chosen {
                    let [r, g, b, alpha] = service_bg.to_srgba_unmultiplied();
                    (
                        if paid { color("creditsBg2") } else { service_fg },
                        Color32::from_rgba_unmultiplied(r, g, b, alpha.max(192)),
                    )
                } else {
                    (service_bg, service_fg)
                }
            } else if chosen {
                (base, color(if outgoing { "historyFileOutIconFg" } else { "historyFileInIconFg" }))
            } else {
                (
                    base.gamma_multiply(if outgoing { 0.18 } else { 0.12 }),
                    color(if paid { "creditsFg" } else { body_color }),
                )
            };
            let response = ui
                .interact(
                    chip_rect,
                    ui.scope_id()
                        .with(("inline-reaction", message.id, &chip.reaction.id)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if message.reactions.reactions_as_tags(){
                super::tags::shape(ui,chip_rect,fill,true);
                let icon=Rect::from_min_size(chip_rect.min+PADDING,Vec2::splat(EMOJI_SIZE));
                paint_reaction(ui,app,&chip.reaction.id,icon,ink,action);
                ui.painter().text(icon.right_center()+vec2(COUNT_SKIP,0.),Align2::LEFT_CENTER,&chip.count,FontId::proportional(12.),ink);
                if !app.extras.rendering_shot{
                    super::tags::message(ui,app,chat.id,message.id,&chip.reaction.id,&response,action);
                }
                continue;
            }
            ui.painter().rect_filled(chip_rect, radius, fill);
            let emoji_rect = Rect::from_min_size(chip_rect.min + PADDING, Vec2::splat(EMOJI_SIZE));
            paint_reaction(ui, app, &chip.reaction.id, emoji_rect, ink, action);
            if chip.people.is_empty() {
                ui.painter().text(
                    Pos2::new(emoji_rect.right() + COUNT_SKIP, chip_rect.center().y),
                    Align2::LEFT_CENTER,
                    &chip.count,
                    semibold(13.),
                    ink,
                );
            } else {
                for (index, &peer) in chip.people.iter().enumerate().rev() {
                    let x = emoji_rect.right()
                        + AVATAR_STROKE
                        + index as f32 * (AVATAR_SIZE - AVATAR_OVERLAP);
                    let avatar = Rect::from_min_size(
                        Pos2::new(x, chip_rect.top() + AVATAR_STROKE),
                        Vec2::splat(AVATAR_SIZE),
                    );
                    paint_userpic(ui, app, chat, message, peer, avatar, fill, corners);
                }
            }
            if app.extras.rendering_shot {
                continue;
            }
            if chip.people.is_empty() {
                crate::ui::emoji_panel::reaction_preview::count_tooltip(
                    &app.emoji_panel, &response, chip.reaction.count,
                );
            }
            if paid {
                if response.secondary_clicked() {
                    crate::ui::emoji_panel::reaction_preview::claim(ui.ctx(),chat,message,&ReactionId::Paid);
                    action.push(MainAction::Reaction(chat.id,message.id,ReactionId::Paid));
                } else if response.clicked() {
                    action.push(MainAction::QuickStar(chat.id,message.id));
                }
            } else if response.secondary_clicked() {
                crate::ui::emoji_panel::reaction_preview::request(
                    ui.ctx(), app, chat, message, &chip.reaction.id,
                );
            } else if response.clicked() {
                action.push(MainAction::Reaction(
                    chat.id,
                    message.id,
                    chip.reaction.id.clone(),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reactions::model::{ReactionsUpdate, RecentReaction};

    #[test]
    fn a_right_click_on_a_channel_reaction_previews_it_without_sending() {
        use super::super::{
            message_bubble,
            tests::{private_chat, text_message},
        };
        use crate::ui::emoji_panel::reaction_preview;
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut chat = private_chat(42);
        chat.kind = ChatKind::Channel;
        chat.broadcast = true;
        let mut post = text_message(7);
        post.outgoing = false;
        let fire = ReactionId::Emoji("🔥".into());
        app.emoji_panel
            .favorites
            .animations
            .insert(fire.clone(), crate::telegram::stickers::test_item(3));
        post.reactions.apply_update(ReactionsUpdate {
            counts: vec![ReactionCount {
                id: fire.clone(),
                count: 29266,
                my: false,
                chosen_order: None,
            }],
            ..Default::default()
        });
        let render = |events: Vec<Event>, actions: &mut Vec<MainAction>| {
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(860., 600.))),
                    events,
                    ..Default::default()
                },
                |ui| message_bubble(ui, &app, &chat, &post, false, false, None, false, actions),
            );
            out.textures_delta.clear();
            out
        };
        let mut actions = Vec::new();
        render(vec![], &mut actions);
        let out = render(vec![], &mut actions);
        let pos = out
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "29.2K" => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("short reaction count");
        for button in [PointerButton::Primary, PointerButton::Secondary] {
            actions.clear();
            for pressed in [true, false] {
                render(
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    &mut actions,
                );
            }
            assert_eq!(
                actions
                    .iter()
                    .filter(|a| matches!(a, MainAction::Reaction(42,7,id) if *id==fire))
                    .count(),
                usize::from(button == PointerButton::Primary)
            );
            assert_eq!(
                reaction_preview::claimed(&ctx, 42, 7),
                button == PointerButton::Secondary
            );
            assert!(!egui::Popup::is_any_open(&ctx));
        }
    }

    #[test]
    fn group_reactions_show_people_only_when_the_server_provides_every_reactor() {
        let id = ReactionId::Emoji("❤️".into());
        let build = |count: u32, peers: u32| {
            let mut model = MessageReactions::new(None);
            model.apply_update(ReactionsUpdate {
                counts: vec![ReactionCount {
                    id: id.clone(),
                    count,
                    my: false,
                    chosen_order: None,
                }],
                recent: (1..=peers)
                    .map(|peer| {
                        (
                            id.clone(),
                            RecentReaction {
                                peer_id: i64::from(peer),
                                date: 0,
                                big: false,
                                unread: false,
                                my: false,
                            },
                        )
                    })
                    .collect(),
                ..Default::default()
            });
            complete_recent_reactions(&model)
        };
        assert!(build(3, 3));
        assert!(!build(3, 2));
        assert!(!build(4, 4));
    }
}

fn complete_recent_reactions(reactions: &MessageReactions) -> bool {
    let counts = reactions.counts();
    let recent = reactions.recent();
    recent.len() == counts.len()
        && counts
            .iter()
            .map(|count| u64::from(count.count))
            .sum::<u64>()
            <= u64::from(MAX_RECENT_AVATARS)
        && counts.iter().all(|reaction| {
            recent
                .get(&reaction.id)
                .is_some_and(|people| people.len() == reaction.count as usize)
        })
}

pub(super) fn paint_reaction(
    ui: &egui::Ui,
    app: &RAyugramApp,
    reaction: &ReactionId,
    rect: Rect,
    ink: Color32,
    action: &mut Vec<MainAction>,
) {
    if *reaction==ReactionId::Paid {
        crate::ui::settings_store::affiliate_star(ui,rect);
    } else if let ReactionId::CustomEmoji(id) = reaction {
        action.push(MainAction::VisibleInlineEmoji(*id));
        app.emoji_panel
            .media
            .paint_inline_preview(ui, *id, rect, crate::ui::power::effective(ui.ctx()).emoji_chat && !app.extras.rendering_shot, ink);
    } else {
        use crate::ui::emoji_panel::emoji;
        let text = crate::ui::rich_text::reaction_label(reaction);
        if !emoji::find(&text).is_some_and(|entry| {
            emoji::paint_emoji(ui.painter(), entry.index, rect, Color32::WHITE)
        }) {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(EMOJI_SIZE),
                ink,
            );
        }
    }
}

pub(super) fn paint_userpic(
    ui: &egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    peer: i64,
    rect: Rect,
    fill: Color32,
    corners: AvatarCorners,
) {
    ui.painter()
        .rect_filled(rect, corners.radius(f64::from(AVATAR_SIZE)) as f32, fill);
    let image = rect.shrink(AVATAR_STROKE);
    if let Some(texture) = app.avatar_for(peer) {
        paint_icon(ui.painter(), texture, image, Color32::WHITE);
        return;
    }
    app.request_avatar(peer);
    if let Some(texture) = crate::ui::cached_fallback_texture(ui.ctx(), peer, corners.value()) {
        paint_icon(ui.painter(), &texture, image, Color32::WHITE);
        let name = if peer == app.account.id {
            Some(app.account.name.as_str())
        } else if peer == chat.id {
            Some(chat.title.as_str())
        } else if message.sender_id == Some(peer) {
            message.sender.as_deref()
        } else {
            app.saved_authors.get(&peer).map(|a| a.name.as_str())
        };
        if let Some(name) = name {
            crate::ui::avatar::paint_letter(ui.painter(), image, name, Color32::WHITE);
        }
    }
}
