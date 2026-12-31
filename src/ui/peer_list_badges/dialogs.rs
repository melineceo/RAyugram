//! PeerBadge in Dialogs::Layout and HistoryView::TopBarWidget.
//! The icons are part of the title, with the row/header as the only hit target.
use super::{App, Badges, Chat, color, ellipsize_emoji, paint_icon, semibold, source_texture};
use crate::{ayu::badges::Badge, telegram::saved::Source, ui::chats::emoji_layout};
use eframe::egui::{self, Color32, Pos2, Rect, Vec2, vec2};

const ICON: f32 = 18.;
const LEADING: f32 = ICON + 3.;
// lib_ui AdjustCustomEmojiSize(18) = 20. PeerBadge accounts for the
// negative one-pixel inset twice on each side and four more for a status.
const CUSTOM: f32 = ICON + 4.;
const STATUS: f32 = CUSTOM + 4.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Normal,
    Over,
    Active,
    Header,
}
impl Place {
    fn tint(self, normal: &'static str, over: &'static str, active: &'static str) -> Color32 {
        color(match self {
            Self::Active => active,
            Self::Over => over,
            _ => normal,
        })
    }

    fn accent(self) -> Color32 {
        self.tint(
            "dialogsVerifiedIconBg",
            "dialogsVerifiedIconBgOver",
            "dialogsVerifiedIconBgActive",
        )
    }
}

pub(in crate::ui) struct Title {
    id: i64,
    marks: Badges,
    place: Place,
}

impl Title {
    pub(in crate::ui) fn row(
        app: &App,
        chat: &Chat,
        anonymous: bool,
        over: bool,
        active: bool,
    ) -> Self {
        let place = if active {
            Place::Active
        } else if over {
            Place::Over
        } else {
            Place::Normal
        };
        let marks = if anonymous {
            Badges::default()
        } else {
            Badges::for_peer(app, chat.id, Some(chat), None)
        };
        Self::new(chat.id, marks, place)
    }

    pub(in crate::ui) fn header(
        app: &App,
        chat: &Chat,
        sender: Option<&Source>,
        discussion: bool,
    ) -> Self {
        if discussion {
            return Self::new(0, Badges::default(), Place::Header);
        }
        let (id, local, remote) = if let Some(source) = sender {
            let known = app
                .chats
                .iter()
                .chain(&app.archived_chats)
                .find(|c| c.id == source.id);
            let flags = source.avatar_peer.as_ref().map(crate::telegram::peer_flags);
            (source.id, known, flags)
        } else {
            (chat.id, Some(chat), None)
        };
        Self::new(
            id,
            Badges::resolve(app, id, local, remote, true),
            Place::Header,
        )
    }

    fn new(id: i64, mut marks: Badges, place: Place) -> Self {
        // Official/supporter replaces the checkmark. A custom badge can
        // precede it, but in that case it replaces the generic Premium star.
        match &marks.extera {
            Some(Badge::Official | Badge::Supporter) => marks.verified = false,
            Some(Badge::Custom { .. }) => marks.premium = false,
            None => {}
        }
        Self { id, marks, place }
    }

    pub(in crate::ui) fn leading(&self, ui: &egui::Ui, app: &App, at: Pos2) -> Option<f32> {
        let doc = self.marks.leading?;
        let rect = Rect::from_min_size(at + vec2(0., 1.), Vec2::splat(16.));
        if ui.is_rect_visible(rect) {
            track(ui, doc);
            // ScaledBotVerifiedEmoji samples only the first frame at 88%.
            app.emoji_panel
                .media
                .paint_inline_preview(ui, doc, rect, false, self.place.accent());
        }
        Some(LEADING)
    }

    fn width(&self) -> f32 {
        let marks = &self.marks;
        (if marks.status.is_some() { STATUS } else { 0. })
            + (if marks.verified || marks.premium {
                ICON
            } else {
                0.
            })
            + match &marks.extera {
                Some(Badge::Custom { .. }) => CUSTOM,
                Some(_) => ICON,
                None => 0.,
            }
    }

    /// Returns the distance to the end of the name including its badges.
    pub(in crate::ui) fn paint(
        &self,
        ui: &egui::Ui,
        app: &App,
        bounds: Rect,
        title: &str,
        fg: Color32,
    ) -> f32 {
        if bounds.width() <= 0. || !ui.is_rect_visible(bounds) {
            return 0.;
        }
        let painter = ui.painter().with_clip_rect(bounds);
        let p = self.place;
        let warning = self.marks.warning.map(|label| {
            let ink = if label == "СООБЩЕНИЯ" {
                p.tint(
                    "windowSubTextFg",
                    "windowSubTextFgOver",
                    "dialogsDraftFgActive",
                )
            } else if p == Place::Header {
                color("attentionButtonFg")
            } else {
                p.tint("dialogsScamFg", "dialogsScamFgOver", "dialogsScamFgActive")
            };
            (painter.layout_no_wrap(label.into(), semibold(9.), ink), ink)
        });
        let reserved = warning
            .as_ref()
            .map_or_else(|| self.width(), |(g, _)| g.size().x + 8.);
        let available = (bounds.width() - reserved).max(0.);
        let font = semibold(13.);
        let full = emoji_layout(ui, title, &font, fg);
        let width = full.size().x.min(available);
        if width > 0. {
            let displayed = if full.size().x <= available {
                full
            } else {
                let text = ellipsize_emoji(ui, title, font.clone(), fg, available);
                emoji_layout(ui, &text, &font, fg)
            };
            let area = Rect::from_min_size(bounds.min, vec2(available, bounds.height()));
            painter
                .with_clip_rect(area)
                .galley(bounds.min, displayed, fg);
        }
        if reserved <= 0. || reserved > bounds.width() {
            return width;
        }
        let mut pos = bounds.min + vec2(width, 0.);
        if let Some((g, ink)) = warning {
            let rect = Rect::from_min_size(
                pos + vec2(4., (18. - g.size().y) * 0.5),
                g.size() + vec2(4., 0.),
            );
            painter.rect_stroke(rect, 2., (1., ink), egui::StrokeKind::Inside);
            painter.galley(rect.min + vec2(2., 0.), g, ink);
            return width + reserved;
        }

        let tint = p.accent();
        let emoji = |doc: i64, pos: Pos2| {
            track(ui, doc);
            let area = Rect::from_min_size(pos + vec2(2., -1.), Vec2::splat(20.));
            let key = if p == Place::Header {
                "header-status"
            } else {
                "row-status"
            };
            app.emoji_panel.media.paint_dialog_emoji(
                ui,
                &painter,
                egui::Id::unique((key, self.id)),
                doc,
                area,
                tint,
                crate::ui::power::effective(ui.ctx()).emoji_status,
            );
        };
        let icon = |at, bytes: &'static [u8], tint| {
            paint_icon(
                &painter,
                &source_texture(ui, bytes),
                Rect::from_min_size(at, vec2(ICON, 16.)),
                tint,
            )
        };
        macro_rules! mask {
            ($name:literal) => {
                include_bytes!(concat!(
                    "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                    $name,
                    ".png"
                ))
                .as_slice()
            };
        }
        if let Some(doc) = self.marks.status {
            emoji(doc, pos);
            pos.x += STATUS;
        }
        if self.marks.premium {
            icon(pos, mask!("dialogs/dialogs_premium"), tint);
            pos.x += ICON;
        }
        match &self.marks.extera {
            Some(Badge::Custom { document, .. }) => {
                emoji(*document, pos);
                pos.x += CUSTOM;
            }
            Some(Badge::Official) => icon(pos, mask!("ayu/dialogs_extera_official"), tint),
            Some(Badge::Supporter) => icon(pos, mask!("ayu/dialogs_extera_supporter"), tint),
            None => {}
        }
        if self.marks.verified {
            icon(pos, mask!("dialogs/dialogs_verified_star"), tint);
            icon(
                pos,
                mask!("dialogs/dialogs_verified_check"),
                p.tint(
                    "dialogsVerifiedIconFg",
                    "dialogsVerifiedIconFgOver",
                    "dialogsVerifiedIconFgActive",
                ),
            );
        }
        width + reserved
    }
}

fn track(ui: &egui::Ui, doc: i64) {
    ui.ctx().data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<i64>>(egui::Id::unique("memberDocuments"))
            .push(doc)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_dialog;

    #[test]
    fn a_verified_status_reserves_both_only_in_the_header() {
        let mut app = App::isolated(&egui::Context::default());
        let mut peer = test_dialog(8001);
        peer.verified = true;
        peer.marks.premium = true;
        peer.marks.status = Some((40, None));
        peer.marks.bot_icon = Some(41);
        let row = |app: &App| Title::row(app, &peer, false, false, false);
        let header = |app: &App| Title::header(app, &peer, None, false);
        assert_eq!(row(&app).width(), 26.);
        assert_eq!(header(&app).width(), 44.);
        assert_eq!(header(&app).marks.leading, Some(41));
        assert!(
            Title::header(&app, &peer, None, true)
                .marks
                .leading
                .is_none()
        );
        assert!(
            Title::row(&app, &peer, true, true, false)
                .marks
                .status
                .is_none()
        );
        app.ayu.hide_premium_statuses = true;
        assert_eq!(header(&app).width(), ICON);
        assert_eq!(row(&app).width(), 0.);
        assert_eq!(row(&app).marks.leading, Some(41));
        app.ayu.streamer_mode = true;
        assert!(header(&app).marks.leading.is_none());
        assert_eq!(header(&app).width(), 0.);
    }

    #[test]
    fn official_and_custom_marks_follow_peer_badge_priority() {
        let custom = Badge::Custom {
            document: 32,
            text: "".into(),
            developer: false,
        };
        for (extra, verified, premium, expected) in [
            (Badge::Official, true, false, 18.),
            (Badge::Supporter, false, true, 36.),
            (custom.clone(), true, false, 40.),
            (custom, false, true, 22.),
        ] {
            let marks = Badges {
                verified,
                premium,
                extera: Some(extra),
                ..Default::default()
            };
            assert_eq!(Title::new(200, marks, Place::Normal).width(), expected);
        }
    }

    #[test]
    fn elided_dialog_name_only_requests_visible_documents_and_leaves_room_for_date() {
        let ctx = egui::Context::default();
        let app = App::isolated(&ctx);
        let mut peer = test_dialog(8001);
        peer.marks.bot_icon = Some(31);
        peer.marks.premium = true;
        peer.marks.status = Some((35, None));
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(240., 200.))),
                ..Default::default()
            },
            |ui| {
                let _ = crate::ui::peer_info::take_member_documents(ui.ctx());
                let title = Title::row(&app, &peer, false, true, true);
                assert_eq!(title.place.accent(), color("dialogsVerifiedIconBgActive"));
                let origin = egui::pos2(22., 55.);
                assert_eq!(title.leading(ui, &app, origin), Some(21.));
                let rect = Rect::from_min_size(origin + vec2(21., 0.), vec2(96., 22.));
                let label = "A very long channel title that cannot fit";
                let used = title.paint(ui, &app, rect, label, Color32::WHITE);
                assert_eq!(used, rect.width());
                let offscreen = rect.translate(vec2(0., 400.));
                title.leading(ui, &app, offscreen.min);
                assert_eq!(title.paint(ui, &app, offscreen, label, Color32::WHITE), 0.);
                assert_eq!(
                    crate::ui::peer_info::take_member_documents(ui.ctx()),
                    vec![31, 35]
                );
            },
        );
        out.textures_delta.clear();
        assert!(
            out.shapes
                .iter()
                .any(|shape| matches!(&shape.shape, egui::Shape::Text(t)
            if t.galley.job.text.ends_with('…') && shape.clip_rect.right()<=113.))
        );
    }
}
