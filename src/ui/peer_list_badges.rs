//! Shared name and badges of a PeerListRow, including remote search results.
use crate::{
    app::RAyugramApp as App,
    model::{Chat, ChatKind},
    telegram::PeerFlags,
    ui::{
        appearance::source_texture,
        assets::paint_icon,
        chats::ellipsize_emoji,
        theme::{color, semibold},
    },
};
use eframe::egui::{self, Align2, Rect, Vec2, vec2};

mod dialogs;
pub(super) use dialogs::Title;

#[derive(Default)]
pub(super) struct Badges {
    verified: bool,
    premium: bool,
    leading: Option<i64>,
    status: Option<i64>,
    extera: Option<crate::ayu::badges::Badge>,
    warning: Option<&'static str>,
}
impl Badges {
    fn collect(&self, emoji: &mut Vec<i64>) {
        emoji.extend(self.leading);
        emoji.extend(self.status);
        emoji.extend(self.extera.as_ref().and_then(|b| b.document()));
    }
}

impl Badges {
    pub(super) fn for_peer(
        app: &App,
        id: i64,
        chat: Option<&Chat>,
        remote: Option<PeerFlags>,
    ) -> Self {
        Self::resolve(app, id, chat, remote, false)
    }

    fn resolve(
        app: &App,
        id: i64,
        chat: Option<&Chat>,
        remote: Option<PeerFlags>,
        both_verify_and_status: bool,
    ) -> Self {
        if app.ayu.streamer_mode
            || matches!(id, 0 | 1_271_266_957 | 489_000)
            || chat.is_some_and(|c| matches!(c.kind, ChatKind::Archive | ChatKind::Saved))
        {
            return Self::default();
        }
        let marks = remote
            .map(|raw| raw.marks)
            .or_else(|| chat.map(|c| c.marks))
            .unwrap_or_default();
        let mut result = Self {
            leading: marks.bot_icon.filter(|&v| v != 0),
            ..Self::default()
        };
        result.warning = if chat.is_some_and(|c| c.scam) || remote.is_some_and(|r| r.scam) {
            Some("SCAM")
        } else if chat.is_some_and(|c| c.fake) || remote.is_some_and(|r| r.fake) {
            Some("FAKE")
        } else if chat.is_some_and(|c| c.direct_messages)
            || remote.is_some_and(|r| r.direct_messages)
        {
            Some("СООБЩЕНИЯ")
        } else {
            None
        };
        if result.warning.is_some() {
            return result;
        }
        let has_status = marks
            .status
            .filter(|(doc, until)| {
                *doc != 0 && until.is_none_or(|t| i64::from(t) > chrono::Utc::now().timestamp())
            })
            .filter(|_| marks.premium || id < 0)
            .map(|(doc, _)| doc);
        result.verified = (chat.is_some_and(|c| c.verified) || remote.is_some_and(|r| r.verified))
            && (both_verify_and_status || has_status.is_none());
        if !app.ayu.hide_premium_statuses {
            result.premium = marks.premium && !result.verified && has_status.is_none();
            result.status = has_status;
            if let Some(bare) = grammers_session::types::PeerId::from_bot_api_dialog_id(id)
                .and_then(|p| p.bare_id())
            {
                result.extera = crate::ayu::badges::lookup(bare);
            }
        }
        result
    }

    pub(super) fn paint(
        self,
        ui: &egui::Ui,
        app: &App,
        title: &str,
        bounds: Rect,
        fg: egui::Color32,
        over: bool,
    ) {
        if !ui.is_rect_visible(bounds) || bounds.width() <= 0. {
            return;
        }
        if self.leading.is_some() || self.status.is_some() || self.extera.is_some() {
            ui.ctx().data_mut(|data| {
                self.collect(
                    data.get_temp_mut_or_default::<Vec<i64>>(egui::Id::unique("memberDocuments")),
                );
            });
        }
        let mut start = bounds.left_center();
        let available = bounds.width();
        let Badges {
            verified,
            premium,
            status,
            leading,
            extera,
            warning,
        } = self;
        let tint = color(if over {
            "dialogsVerifiedIconBgOver"
        } else {
            "dialogsVerifiedIconBg"
        });
        let animate = crate::ui::power::effective(ui.ctx()).emoji_status;
        let mut width = available;
        if let Some(id) = leading {
            app.emoji_panel.media.paint_inline_preview(
                ui,
                id,
                Rect::from_center_size(start + vec2(8., 0.), Vec2::splat(18.)),
                animate,
                tint,
            );
            start.x += 18.;
            width -= 18.;
        }
        let primary = if verified || premium || status.is_some() {
            20.
        } else {
            0.
        };
        width -= primary;
        if extera.is_some() {
            width -= 18.;
        }
        let warning_ink = color(match (warning, over) {
            (Some("СООБЩЕНИЯ"), true) => "windowSubTextFgOver",
            (Some("СООБЩЕНИЯ"), false) => "windowSubTextFg",
            (_, true) => "dialogsScamFgOver",
            (_, false) => "dialogsScamFg",
        });
        let warning = warning.map(|s| {
            ui.painter()
                .layout_no_wrap(s.into(), semibold(9.), warning_ink)
        });
        if let Some(g) = &warning {
            width -= g.size().x + 8.;
        }
        let title = ellipsize_emoji(
            ui,
            app.display_text(title),
            semibold(13.),
            fg,
            width.max(0.),
        );
        let name_rect = ui
            .painter()
            .text(start, Align2::LEFT_CENTER, title, semibold(13.), fg);
        if let Some(g) = warning {
            let rect = Rect::from_center_size(
                name_rect.right_center() + vec2(6. + g.size().x / 2., 0.),
                g.size() + vec2(4., 0.),
            );
            let fg = warning_ink;
            ui.painter()
                .rect_stroke(rect, 2, (1., fg), egui::StrokeKind::Inside);
            ui.painter().galley(rect.min + vec2(2., 0.), g, fg);
        }
        if let Some(badge) = &extera {
            crate::ui::profile_badges::draw(
                ui,
                app,
                badge,
                Rect::from_center_size(
                    name_rect.right_center() + vec2(primary + 9., 0.),
                    Vec2::splat(18.),
                ),
                tint,
            );
        }
        if let Some(id) = status {
            app.emoji_panel.media.paint_inline_preview(
                ui,
                id,
                Rect::from_center_size(name_rect.right_center() + vec2(11., 0.), Vec2::splat(18.)),
                animate,
                tint,
            );
        } else if premium {
            let icon = source_texture(
                ui,
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_premium@2x.png"
                ),
            );
            paint_icon(
                ui.painter(),
                &icon,
                Rect::from_center_size(name_rect.right_center() + vec2(9., 0.), vec2(18., 16.)),
                tint,
            );
        } else if verified {
            let badge =
                Rect::from_center_size(name_rect.right_center() + vec2(9., 0.), vec2(18., 16.));
            let star = source_texture(
                ui,
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_verified_star@2x.png"
                ),
            );
            let tick = source_texture(
                ui,
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_verified_check@2x.png"
                ),
            );
            paint_icon(ui.painter(), &star, badge, tint);
            paint_icon(
                ui.painter(),
                &tick,
                badge,
                color(if over {
                    "dialogsVerifiedIconFgOver"
                } else {
                    "dialogsVerifiedIconFg"
                }),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PeerMarks;
    #[test]
    fn alerts_and_visibility_have_priority_over_decorations() {
        let mut app = App::isolated(&egui::Context::default());
        let mut chat = crate::app::test_dialog(8001);
        chat.marks = PeerMarks {
            inaccessible: false,
            premium: true,
            status: Some((22, None)),
            bot_icon: Some(11),
            ..Default::default()
        };
        chat.verified = true;
        let read = |app: &App, c: &Chat| Badges::for_peer(app, c.id, Some(c), None);
        let badges = read(&app, &chat);
        assert_eq!(badges.status, Some(22));
        assert!(!badges.verified && !badges.premium);
        chat.marks.status = Some((22, Some(1)));
        let badges = read(&app, &chat);
        assert!(badges.verified && !badges.premium && badges.status.is_none());
        chat.verified = false;
        assert!(read(&app, &chat).premium);
        chat.scam = true;
        let badges = read(&app, &chat);
        assert_eq!(badges.warning, Some("SCAM"));
        assert!(!badges.premium && !badges.verified);
        assert_eq!(badges.leading, Some(11));
        let mut remote = PeerFlags::default();
        remote.marks = chat.marks;
        remote.marks.status = Some((33, None));
        assert_eq!(
            Badges::for_peer(&app, 8001, None, Some(remote)).status,
            Some(33)
        );
        app.ayu.hide_premium_statuses = true;
        assert!(
            Badges::for_peer(&app, 8001, None, Some(remote))
                .status
                .is_none()
        );
        app.ayu.streamer_mode = true;
        let mut docs = vec![];
        read(&app, &chat).collect(&mut docs);
        assert!(docs.is_empty());
    }
}
