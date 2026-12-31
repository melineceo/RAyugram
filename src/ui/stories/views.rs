//! Media::Stories::RecentViews. A channel exposes counts to subscribers,
//! the reaction list to admins. Only self receives individual view records.
use super::*;
use crate::{
    reactions::model::ReactionId,
    telegram::{
        settings_security::labels::tr,
        stories::views::{Kind, Page, Row},
    },
    ui::{
        assets,
        channel_tools::resource,
        emoji_panel::emoji,
        theme::{color, semibold},
    },
};
use egui::{FontId, pos2, vec2};
use std::collections::HashSet;
use visuals::{Symbol, control};

#[derive(Default)]
pub(super) struct Audience {
    pub(super) open: bool,
    anchor: Option<Pos2>,
    just_opened: bool,
    rows: Vec<Row>,
    seen: HashSet<(i64, Kind)>,
    requested: HashSet<String>,
    pending: Option<(u64, String)>,
    next: Option<String>,
    error: Option<String>,
    visible: Vec<i64>,
}

impl Viewer {
    pub(crate) fn receive_views(&mut self, token: u64, result: Result<Page, String>) {
        let state = &mut self.audience;
        if !state.pending.as_ref().is_some_and(|(id, _)| *id == token) {
            return;
        }
        let Some((_, offset)) = state.pending.take() else {
            return;
        };
        let Some(c) = self.content.as_mut() else {
            return;
        };
        match result {
            Err(e) => {
                state.error = Some(e);
                state.next = Some(offset);
            }
            Ok(mut page) => {
                state.requested.insert(offset);
                page.rows
                    .retain(|row| state.seen.insert((row.id, row.kind)));
                if let Some(count) = page.views {
                    c.views = Some(count);
                }
                c.reactions = Some(page.reactions);
                state.next = page
                    .next
                    .filter(|offset| !page.rows.is_empty() && !state.requested.contains(offset));
                state.rows.extend(page.rows);
                state.error = None;
            }
        }
    }
    pub(in crate::ui) fn visible_caption(&self) -> &[i64] {
        &self.caption.visible
    }
    pub(in crate::ui) fn visible_reactions(&self) -> &[i64] {
        if self.audience.open {
            &self.audience.visible
        } else {
            &[]
        }
    }
}
fn request(app: &mut RAyugramApp, key: (i64, i32), offset: String) {
    if app.account.id <= 0
        || app.worker.is_none()
        || app.story_view.audience.pending.is_some()
        || app.story_view.audience.requested.contains(&offset)
    {
        return;
    }
    let target = target(app, key);
    app.story_view.audience.pending = Some((target.token, offset.clone()));
    app.story_view.audience.error = None;
    app.send(Command::StoryViews { target, offset });
}

fn count(n: i32) -> String {
    if n <= 0 {
        return tr("lng_stories_no_views", "Пока нет просмотров").into();
    }
    let plural = if (11..=14).contains(&(n % 100)) {
        "просмотров"
    } else {
        match n % 10 {
            1 => "просмотр",
            2..=4 => "просмотра",
            _ => "просмотров",
        }
    };
    format!("{n} {plural}")
}

fn reaction(ui: &egui::Ui, app: &RAyugramApp, rect: Rect, item: &ReactionId) {
    match item {
        ReactionId::Paid => crate::ui::settings_store::affiliate_star(ui, rect),
        ReactionId::CustomEmoji(id) => {
            app.emoji_panel.media.paint_inline_preview(
                ui,
                *id,
                rect,
                crate::ui::power::effective(ui.ctx()).emoji_chat,
                Color32::WHITE,
            );
        }
        ReactionId::Emoji(text) => {
            if !emoji::find(text).is_some_and(|entry| {
                emoji::paint_emoji(ui.painter(), entry.index, rect, Color32::WHITE)
            }) {
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    text,
                    FontId::proportional(15.),
                    Color32::WHITE,
                );
            }
        }
    }
}

// Returns whether the like button was clicked. No network operation occurs
// until the composer has checked that this story has no pending reaction.
pub(super) fn footer(ui: &egui::Ui, app: &mut RAyugramApp, field: Rect, key: (i64, i32)) -> bool {
    let Some(content) = app.story_view.content.as_ref() else {
        return false;
    };
    let own = key.0 == app.account.id;
    let channel = content.channel;
    let service = key.0 == 777000;
    let views = content.views.unwrap_or_default();
    let reactions = content.reactions.unwrap_or_default();
    let allowed = own && (content.has_viewers || !content.recent.is_empty())
        || content.can_view_reactions && (reactions > 0 || content.forwards > 0);
    let mut clicked = false;
    let center = field.center() - vec2(0., 15.);
    let fg = color("groupCallMembersFg");
    let subtle = color("groupCallMemberInactiveIcon");
    if channel || service {
        let y = field.center().y + 9.;
        let text = if service {
            tr("lng_stories_cant_reply", "Нельзя ответить").into()
        } else {
            crate::model::compact_count(views.max(1) as u32)
        };
        if channel {
            let icon = assets::load_adaptive_mask(
                ui.ctx(),
                "mediaview/views",
                resource!("mediaview/views"),
            );
            assets::paint_icon(
                ui.painter(),
                &icon,
                Rect::from_center_size(pos2(field.left() + 20., y), Vec2::splat(20.)),
                subtle,
            );
        }
        ui.painter().text(
            pos2(field.left() + if channel { 34. } else { 15. }, y),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(13.),
            subtle,
        );
        let total = if channel && reactions > 0 {
            crate::model::compact_count(reactions as u32)
        } else {
            String::new()
        };
        let g = ui
            .painter()
            .layout_no_wrap(total, FontId::proportional(13.), fg);
        let x = field.right() - 12. - g.size().x;
        ui.painter()
            .galley(pos2(x, y - g.size().y * 0.5), g.clone(), fg);
        clicked = control(
            ui,
            pos2(x - 21., y),
            Vec2::splat(42.),
            if content.liked {
                Symbol::Liked
            } else {
                Symbol::Like
            },
            "Реакция",
        );
        if g.size().x > 0. {
            clicked |= ui
                .interact(
                    Rect::from_min_size(pos2(x, y - 20.), vec2(g.size().x + 6., 40.)),
                    ui.scope_id().with("story-like-count"),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked();
        }
    }
    if !(own || allowed) {
        return clicked;
    }
    let state = &app.story_view.audience;
    let center = center + vec2(0., if channel { 16. } else { 0. });
    let names = if state.rows.is_empty() {
        content
            .recent
            .iter()
            .filter_map(|id| {
                let chat = app
                    .chats
                    .iter()
                    .chain(&app.archived_chats)
                    .find(|chat| chat.id == *id)?;
                Some((*id, chat.title.as_str()))
            })
            .collect::<Vec<_>>()
    } else {
        state
            .rows
            .iter()
            .take(3)
            .map(|r| (r.id, r.title.as_str()))
            .collect()
    };
    let label = if channel {
        tr("lng_stories_view_reactions", "Посмотреть реакции").into()
    } else {
        count(views)
    };
    let painter = ui.painter();
    let g = painter.layout_no_wrap(label, FontId::proportional(13.), fg);
    let likes = (!channel && reactions > 0)
        .then(|| painter.layout_no_wrap(reactions.to_string(), FontId::proportional(13.), fg));
    let extra = likes.as_ref().map_or(0., |g| g.size().x + 23.);
    let photos = if names.is_empty() {
        0.
    } else {
        24. + (names.len() - 1) as f32 * 15. + 8.
    };
    let width = (photos + g.size().x + extra).min(field.width());
    let x = (center.x - 0.5 * width).floor();
    for (i, (id, name)) in names.into_iter().enumerate().rev() {
        let at = pos2(x + 12. + i as f32 * 15., center.y);
        painter.circle_filled(at, 14., Color32::from_black_alpha(120));
        visuals::avatar(
            ui,
            app,
            id,
            name,
            Rect::from_center_size(at, Vec2::splat(24.)),
        );
    }
    painter.galley(pos2(x + photos, center.y - 0.5 * g.size().y), g, fg);
    if let Some(g) = likes {
        let xx = x + width - g.size().x;
        reaction(
            ui,
            app,
            Rect::from_center_size(pos2(xx - 10., center.y), Vec2::splat(17.)),
            &ReactionId::Emoji("❤️".into()),
        );
        painter.galley(pos2(xx, center.y - 0.5 * g.size().y), g, fg);
    }
    if allowed && (views > 0 || reactions > 0 || content.forwards > 0) {
        let initial =
            state.pending.is_none() && state.requested.is_empty() && state.error.is_none();
        let can_open =
            initial || !state.rows.is_empty() || state.error.is_some() || state.pending.is_some();
        if can_open {
            let r = Rect::from_center_size(center, vec2(width + 16., 24.));
            let response = ui
                .interact(r, ui.scope_id().with("story-views"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                app.story_view.audience.open = true;
                app.story_view.audience.just_opened = true;
                app.story_view.audience.anchor = Some(r.center_top());
            }
        }
        if initial {
            request(app, key, String::new());
        }
    }
    clicked
}

fn row(ui: &mut egui::Ui, app: &RAyugramApp, rect: Rect, v: &Row) -> bool {
    let hit = ui
        .interact(rect, ui.scope_id().with((v.id, v.kind)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.hovered() {
        ui.painter().rect_filled(
            rect,
            0.,
            color(if hit.is_pointer_button_down_on() {
                "groupCallMenuBgRipple"
            } else {
                "groupCallMenuBgOver"
            }),
        );
    }
    visuals::avatar(
        ui,
        app,
        v.id,
        &v.title,
        Rect::from_center_size(rect.left_center() + vec2(27., 0.), Vec2::splat(30.)),
    );
    let ink = color("groupCallMembersFg");
    let x = rect.left() + 54.;
    let available = rect.width() - 67. - if v.reaction.is_some() { 28. } else { 0. };
    let mut job = egui::text::LayoutJob::simple_singleline(v.title.clone(), semibold(13.), ink);
    job.wrap.max_width = available;
    job.wrap.max_rows = 1;
    ui.painter()
        .galley(pos2(x, rect.top() + 2.), ui.painter().layout_job(job), ink);
    if let Some(reaction_id) = &v.reaction {
        reaction(
            ui,
            app,
            Rect::from_center_size(rect.right_center() - vec2(24., 0.), Vec2::splat(20.)),
            reaction_id,
        );
    }
    let subtle = color("groupCallMemberInactiveIcon");
    let mark = match v.kind {
        Kind::Viewed => assets::load_adaptive_mask(ui.ctx(), "menu/read", resource!("menu/read")),
        Kind::Forwarded(_) => {
            assets::load_adaptive_mask(ui.ctx(), "menu/forward", resource!("menu/forward"))
        }
        Kind::Reposted(_) => assets::load_adaptive_mask(
            ui.ctx(),
            "menu/stories_archive",
            resource!("menu/stories_archive"),
        ),
    };
    assets::paint_icon(
        ui.painter(),
        &mark,
        Rect::from_center_size(pos2(x + 7., rect.top() + 28.), Vec2::splat(15.)),
        subtle,
    );
    let label = visuals::relative_date(v.date, crate::telegram::clock::server_time());
    ui.painter().text(
        pos2(x + 18., rect.top() + 28.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.),
        subtle,
    );
    hit.clicked()
}

pub(super) fn menu(ui: &egui::Ui, app: &mut RAyugramApp, key: (i64, i32)) {
    if !app.story_view.audience.open {
        return;
    }
    let state = &app.story_view.audience;
    let Some(anchor) = state.anchor else {
        return;
    };
    let id = ui
        .scope_id()
        .with(("story-views-list", app.story_view.token));
    let mut choice = None;
    let mut load = None;
    let mut visible = Vec::new();
    let bounds = ui.ctx().content_rect();
    let w = 240f32.min(bounds.width());
    let extra =
        usize::from(state.error.is_some() || state.pending.is_some() || state.next.is_some());
    let max_h = (anchor.y - bounds.top() - 10.).clamp(60., 320.);
    let height = (40. * (state.rows.len() + extra).max(1) as f32 + 10.).min(max_h);
    let pos = pos2(
        (anchor.x - w / 2. + 5.).clamp(bounds.left(), bounds.right() - w),
        anchor.y - height,
    );
    let menu = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .default_size(vec2(w, height))
        .show(ui.ctx(), |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.set_width(w);
            egui::Frame::new()
                .fill(color("groupCallMenuBg"))
                .corner_radius(7.)
                .inner_margin(egui::Margin {
                    left: 0,
                    right: 0,
                    top: 6,
                    bottom: 4,
                })
                .show(ui, |ui| {
                    ui.set_width(w);
                    egui::ScrollArea::vertical()
                        .id_salt(id.with("items"))
                        .max_height(height - 10.)
                        .auto_shrink([false, false])
                        .show_rows(ui, 40., (state.rows.len() + extra).max(1), |ui, indices| {
                            if state.pending.is_none()
                                && state.error.is_none()
                                && indices.end + 16 >= state.rows.len()
                            {
                                load = state.next.clone();
                            }
                            for index in indices {
                                let (r, _) = ui.allocate_exact_size(vec2(w, 40.), Sense::hover());
                                if let Some(v) = state.rows.get(index) {
                                    if let Some(ReactionId::CustomEmoji(id)) = v.reaction {
                                        visible.push(id);
                                    }
                                    if row(ui, app, r, v) {
                                        choice = Some((v.peer.clone(), v.title.clone()));
                                    }
                                } else if let Some(error) = &state.error {
                                    let hit = ui
                                        .interact(r, id.with("retry"), Sense::click())
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(error);
                                    ui.painter().text(
                                        r.center(),
                                        Align2::CENTER_CENTER,
                                        "Повторить",
                                        semibold(13.),
                                        color("windowActiveTextFg"),
                                    );
                                    if hit.clicked() {
                                        load = state.next.clone();
                                    }
                                } else if extra > 0 {
                                    egui::Spinner::new().size(16.).paint_at(ui, r);
                                } else {
                                    ui.painter().text(
                                        r.center(),
                                        Align2::CENTER_CENTER,
                                        "Нет просмотров",
                                        FontId::proportional(13.),
                                        color("groupCallMembersFg"),
                                    );
                                }
                            }
                        });
                });
        });
    app.story_view.audience.visible = visible;
    if !std::mem::take(&mut app.story_view.audience.just_opened)
        && menu.response.clicked_elsewhere()
    {
        app.story_view.audience.open = false;
    } else if let Some((peer, title)) = choice {
        app.story_view.audience.open = false;
        super::super::peer_info::open_story_peer(
            app,
            crate::telegram::discovery_chat(&peer, title),
        );
    } else if let Some(offset) = load {
        request(app, key, offset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::stories::views::Kind;
    #[tokio::test]
    async fn viewer_pages_merge_once_preserve_retry_and_ignore_late_results() {
        let pool = grammers_mtsender::SenderPool::new(
            Arc::new(grammers_session::storages::MemorySession::default()),
            1,
        );
        let client = grammers_client::Client::new(pool.handle);
        let row = Row {
            peer: crate::media::stories::test_source(&client, 210, false, 0, &[1]).peer,
            id: 210,
            kind: Kind::Viewed,
            title: "Viewer".into(),
            date: 17,
            reaction: None,
        };
        let mut v = Viewer {
            content: Some(super::super::tests::photo()),
            ..Default::default()
        };
        let page = Page {
            rows: vec![row.clone(), row.clone()],
            views: Some(14),
            reactions: 3,
            next: Some("more".into()),
        };
        v.audience.pending = Some((1, String::new()));
        v.receive_views(4, Ok(page.clone()));
        assert!(v.audience.rows.is_empty());
        assert_eq!(v.audience.pending.as_ref().unwrap().0, 1);
        v.receive_views(1, Ok(page));
        assert_eq!(v.audience.rows.len(), 1);
        assert_eq!(v.content.as_ref().unwrap().views, Some(14));
        assert_eq!(v.audience.next.as_deref(), Some("more"));
        v.audience.pending = Some((2, "more".into()));
        v.receive_views(2, Err("retry".into()));
        assert_eq!(v.audience.next.as_deref(), Some("more"));
        assert!(v.audience.error.is_some());
        v.audience.pending = Some((3, "more".into()));
        v.receive_views(
            3,
            Ok(Page {
                rows: vec![
                    Row {
                        kind: Kind::Reposted(8),
                        ..row.clone()
                    },
                    row,
                ],
                views: None,
                reactions: 4,
                next: Some("more".into()),
            }),
        );
        assert!(v.audience.next.is_none());
        assert_eq!(v.audience.rows.len(), 2);
        assert_eq!(v.content.as_ref().unwrap().reactions, Some(4));
        assert_eq!(v.content.as_ref().unwrap().views, Some(14));
        v.clear_media();
        v.receive_views(3, Err("stale".into()));
        assert!(v.audience.rows.is_empty() && v.audience.error.is_none());
    }
}
