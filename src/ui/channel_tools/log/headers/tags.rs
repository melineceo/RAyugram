//! boxes/peers/tag_info_box.cpp, history.style and history_view_message.cpp.
//! PrepareLogMessage clears from_rank. The sender badge uses the current
//! roster, independent of the historical permissions in the log entry.
use super::*;
use crate::ui::appearance;
use egui::{Color32, Pos2};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    User,
    Admin,
    Owner,
}

impl Kind {
    fn color(self) -> Color32 {
        color(match self {
            Self::Owner => "rankOwnerFg",
            Self::Admin => "rankAdminFg",
            Self::User => "rankUserFg",
        })
    }
    fn title(self) -> &'static str {
        match self {
            Self::Admin => tr("lng_tag_info_title_admin", "Теги администраторов"),
            Self::Owner => tr("lng_tag_info_title_owner", "Теги владельцев"),
            Self::User => tr("lng_tag_info_title_user", "Теги участников"),
        }
    }
    fn preview(self) -> &'static str {
        match self {
            Self::Admin => tr("lng_tag_info_preview_admin", "Тег админа"),
            Self::Owner => tr("lng_tag_info_preview_owner", "Тег владельца"),
            Self::User => tr("lng_tag_info_preview_member", "Тег участника"),
        }
    }
    fn template(self) -> &'static str {
        match self {
            Self::Admin => tr(
                "lng_tag_info_text_admin",
                "Зелёный тег {emoji} возле имени {author} в {group} — это тег администратора группы.",
            ),
            Self::Owner => tr(
                "lng_tag_info_text_owner",
                "Фиолетовый тег {emoji} возле имени {author} в {group} — это тег владельца группы.",
            ),
            Self::User => tr(
                "lng_tag_info_text_user",
                "Серый тег {emoji} возле имени {author} в {group} — это тег участника группы.",
            ),
        }
    }
}

fn label(role: Option<&admins::Role>) -> Option<(Kind, &str)> {
    match role {
        Some(admins::Role::Admin(a)) => Some((
            Kind::Admin,
            if a.rank.is_empty() {
                tr("lng_admin_badge", "админ")
            } else {
                &a.rank
            },
        )),
        Some(admins::Role::Owner(a)) => Some((
            Kind::Owner,
            if a.rank.is_empty() {
                tr("lng_owner_badge", "владелец")
            } else {
                &a.rank
            },
        )),
        Some(admins::Role::Member(rank)) if !rank.trim().is_empty() => {
            Some((Kind::User, rank.trim()))
        }
        _ => None,
    }
}

pub(super) struct Badge {
    label: String,
    width: f32,
    role: Kind,
}
impl Badge {
    pub(super) fn new(ui: &egui::Ui, role: Option<&admins::Role>, max: f32) -> Option<Self> {
        let (role, label) = label(role)?;
        let clean = super::super::super::admins::clean_rank(label);
        if clean.is_empty() {
            return None;
        }
        let (label, width) = appearance::elided_text(
            ui,
            &clean,
            FontId::proportional(13.),
            role.color(),
            (max - 36.).max(1.),
        );
        Some(Self {
            label,
            width: if role == Kind::User {
                width
            } else {
                (width + 10.).max(17.)
            },
            role,
        })
    }
    pub(super) fn width(&self) -> f32 {
        self.width
    }
    pub(super) fn paint(&self, ui: &egui::Ui, id: Id, right: Pos2) -> bool {
        let r = Rect::from_min_size(right - vec2(self.width, 0.), vec2(self.width, 17.));
        let hit = ui
            .interact(r, id.with("sender-tag"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        pill(
            ui,
            r,
            &self.label,
            self.role,
            hit.is_pointer_button_down_on(),
        );
        hit.clicked()
    }
}

fn pill(ui: &egui::Ui, r: Rect, label: &str, role: Kind, down: bool) {
    let ink = role.color();
    if down || role != Kind::User {
        ui.painter()
            .rect_filled(r, 8.5, ink.gamma_multiply(if down { 0.25 } else { 0.15 }));
    }
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.),
        ink,
    );
}

pub struct Info {
    role: Kind,
    label: String,
    author: String,
}
impl Info {
    pub(super) fn new(badge: &Badge, author: &log::Person) -> Self {
        Self {
            role: badge.role,
            label: badge.label.clone(),
            author: author.name.clone(),
        }
    }

    fn description(
        &self,
        ui: &egui::Ui,
        group: &str,
        width: f32,
    ) -> (Arc<egui::Galley>, Option<Rect>) {
        let mut job = egui::text::LayoutJob::default();
        job.halign = egui::Align::Center;
        job.wrap.max_width = width;
        let normal = egui::TextFormat {
            font_id: FontId::proportional(13.),
            color: color("boxTextFg"),
            line_height: Some(18.),
            ..Default::default()
        };
        let bold = egui::TextFormat {
            font_id: semibold(13.),
            ..normal.clone()
        };
        let label_width = ui
            .painter()
            .layout_no_wrap(
                self.label.clone(),
                normal.font_id.clone(),
                self.role.color(),
            )
            .size()
            .x
            + 10.;
        let mut slot = None;
        let mut rest = self.role.template();
        while let Some((prefix, key)) = rest.split_once('{') {
            job.append(prefix, 0., normal.clone());
            let Some((key, suffix)) = key.split_once('}') else {
                rest = "";
                break;
            };
            match key {
                "emoji" => {
                    slot = Some(job.text.chars().count());
                    job.append("\u{200b}", label_width, normal.clone());
                }
                "author" => job.append(&self.author, 0., bold.clone()),
                "group" => job.append(group, 0., bold.clone()),
                _ => {}
            }
            rest = suffix;
        }
        job.append(rest, 0., normal);
        let g = ui.painter().layout_job(job);
        let r = slot
            .and_then(|i| {
                g.rows
                    .iter()
                    .flat_map(|row| {
                        row.glyphs.iter().map(move |glyph| {
                            pos2(row.pos.x + glyph.pos.x - label_width, row.pos.y)
                        })
                    })
                    .nth(i)
            })
            .map(|p| Rect::from_min_size(p, vec2(label_width, 17.)));
        (g, r)
    }

    fn show(&self, root: &egui::Ui, group: &str, chat: i64, button: Option<bool>) -> (bool, bool) {
        let body = crate::ui::window::body_rect(root);
        let width = (body.width() - 20.).clamp(240., 364.);
        let (description, slot) = self.description(root, group, width - 48.);
        let hint = button.is_none().then(|| {
            root.painter().layout(
                tr(
                    "lng_tag_info_admins_only",
                    "В этой группе только администраторы могут менять теги.",
                )
                .into(),
                FontId::proportional(13.),
                color("windowSubTextFg"),
                width - 48.,
            )
        });
        let extra = hint.as_ref().map_or(0., |g| g.size().y + 8.);
        let height = 140. + description.size().y + 16. + 80. + extra + 24. + 42. + 24.;
        let height = height.min(body.height() - 16.);
        let id = Id::unique(("log-tag-info", chat));
        let mut close = false;
        let mut edit = false;
        let response = egui::Modal::new(id)
            .area(
                egui::Modal::default_area(id)
                    .constrain_to(body)
                    .default_size(vec2(width, height))
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
            )
            .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
            .backdrop_color(color("layerBg"))
            .show(root.ctx(), |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.set_width(width);
                let rect = ui
                    .allocate_exact_size(vec2(width, height), Sense::hover())
                    .0;
                let x = rect.center().x;
                let p = ui.painter();
                let cp = rect.right_top() + vec2(-24., 24.);
                let cross = ui
                    .interact(
                        Rect::from_center_size(cp, Vec2::splat(44.)),
                        id.with("x"),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                crate::ui::multi_select::cross(
                    ui,
                    cp,
                    1.,
                    color(if cross.hovered() {
                        "boxTitleCloseFgOver"
                    } else {
                        "boxTitleCloseFg"
                    }),
                );
                close = cross.clicked();
                let logo = pos2(x, rect.top() + 64.);
                p.circle_filled(logo, 32., self.role.color());
                let icon = assets::load_svg_mask(
                    ui.ctx(),
                    "log-user-tag",
                    include_bytes!(concat!(
                        env!("CARGO_MANIFEST_DIR"),
                        "/.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/large_user_tag.svg"
                    )),
                    48,
                );
                assets::paint_icon(
                    p,
                    &icon,
                    Rect::from_center_size(logo, Vec2::splat(48.)),
                    color("windowFgActive"),
                );
                p.text(
                    pos2(x, rect.top() + 117.),
                    Align2::CENTER_CENTER,
                    self.role.title(),
                    semibold(16.),
                    color("boxTitleFg"),
                );
                let pos = pos2(x, rect.top() + 140.);
                let bottom = pos.y + description.size().y;
                p.galley(pos, description.clone(), color("boxTextFg"));
                if let Some(slot) = slot {
                    pill(
                        ui,
                        slot.translate(pos.to_vec2()),
                        &self.label,
                        self.role,
                        false,
                    );
                }
                let left = rect.left() + 24.;
                let w = (width - 56.) / 2.;
                let available = (rect.bottom() - 90. - extra - bottom - 16.).min(80.);
                if available >= 70. {
                    preview(
                        ui,
                        Rect::from_min_size(pos2(left, bottom + 16.), vec2(w, available)),
                        Kind::User,
                    );
                    preview(
                        ui,
                        Rect::from_min_size(pos2(left + w + 8., bottom + 16.), vec2(w, available)),
                        if self.role == Kind::Owner {
                            Kind::Owner
                        } else {
                            Kind::Admin
                        },
                    );
                }
                if let Some(hint) = hint {
                    p.galley(
                        pos2(x - hint.size().x / 2., rect.bottom() - 90. - hint.size().y),
                        hint,
                        color("windowSubTextFg"),
                    );
                }
                let r =
                    Rect::from_center_size(pos2(x, rect.bottom() - 45.), vec2(width - 48., 42.));
                let hit = ui
                    .interact(r, id.with("edit"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                p.rect_filled(
                    r,
                    4.,
                    color(if hit.hovered() {
                        "activeButtonBgOver"
                    } else {
                        "activeButtonBg"
                    }),
                );
                let text = match button {
                    Some(true) => tr("lng_tag_info_edit_my_tag", "Изменить свой тег"),
                    Some(false) => tr("lng_tag_info_add_my_tag", "Добавить свой тег"),
                    None => tr("lng_stars_rating_understood", "Понятно"),
                };
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    text,
                    semibold(13.),
                    color("activeButtonFg"),
                );
                if hit.clicked() {
                    close = true;
                    edit = button.is_some();
                }
            });
        (close || response.should_close(), edit)
    }
}

fn preview(ui: &egui::Ui, rect: Rect, role: Kind) {
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    p.rect_filled(rect, 8., color("sideBarBg"));
    let bubble = Rect::from_min_max(rect.min + vec2(-8., 8.), rect.max - vec2(10., 8.));
    p.rect_filled(bubble, 8., color("msgInBg"));
    let right = bubble.right() - 10.;
    let (text, width) = appearance::elided_text(
        ui,
        role.preview(),
        FontId::proportional(13.),
        role.color(),
        rect.width() - 40.,
    );
    let width = width + if role == Kind::User { 0. } else { 10. };
    pill(
        ui,
        Rect::from_min_size(pos2(right - width, bubble.top() + 6.), vec2(width, 17.)),
        &text,
        role,
        false,
    );
    let time = p.text(
        pos2(right, bubble.bottom() - 8.),
        Align2::RIGHT_BOTTOM,
        "12:00",
        FontId::proportional(13.),
        color("msgInDateFg"),
    );
    for (i, k) in [1., 0.65, 0.65].into_iter().enumerate() {
        let line = rect.min + vec2(10., 35. + i as f32 * 10.);
        let mut w = (right - line.x) * k;
        if i > 0 && line.y + 6. > time.top() - 4. {
            w = w.min(time.left() - 10. - line.x);
        }
        p.rect_filled(
            Rect::from_min_size(line, vec2(w.max(0.), 6.)),
            3.,
            color("windowFg").gamma_multiply(0.1),
        );
    }
    for dx in 0..24 {
        let r = Rect::from_min_size(
            rect.min + vec2(dx as f32, 8.),
            vec2(1., rect.height() - 16.),
        );
        p.rect_filled(
            r,
            0.,
            color("sideBarBg").gamma_multiply(1. - dx as f32 / 24.),
        );
    }
}

impl Screen {
    pub(in crate::ui::channel_tools::log) fn tag_info(&mut self, root: &egui::Ui, app: &mut App) {
        let Some(info) = self.headers.info.as_ref() else {
            return;
        };
        if app.ayu.streamer_mode {
            self.headers.info = None;
            return;
        }
        let own = self
            .headers
            .own
            .as_ref()
            .zip(self.moderation.access)
            .filter(|(user, access)| {
                user.id == app.account.id && user.is_self && !user.outside && access.can_tag(user)
            });
        let Some(chat) = app
            .chats
            .iter()
            .chain(&app.archived_chats)
            .find(|c| c.id == self.chat)
            .or_else(|| app.discussion(self.chat).and_then(|thread| thread.chat()))
            .or(self.linked.as_ref())
        else {
            self.headers.info = None;
            return;
        };
        let (close, edit) = info.show(
            root,
            app.chat_display_title(chat),
            self.chat,
            own.map(|(u, _)| !u.role.rank().is_empty()),
        );
        if close {
            self.headers.info = None;
        }
        if edit && let Some((user, access)) = own {
            super::super::super::admins::log_tag(app, self.chat, user.clone(), access);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn current_roster_overrides_historical_group_rank() {
        let admin = admins::Admin {
            rights: Default::default(),
            rank: "moderator".into(),
        };
        assert_eq!(
            label(Some(&admins::Role::Admin(admin.clone()))),
            Some((Kind::Admin, "moderator"))
        );
        assert_eq!(
            label(Some(&admins::Role::Owner(admin))),
            Some((Kind::Owner, "moderator"))
        );
        assert_eq!(
            label(Some(&admins::Role::Member("member".into()))),
            Some((Kind::User, "member"))
        );
        assert_eq!(label(Some(&admins::Role::Member(" ".into()))), None);
        assert_eq!(label(None), None);
    }
}
