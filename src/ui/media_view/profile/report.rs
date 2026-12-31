//! ReportPhoto uses fixed reason constructors; messages and stories instead
//! receive opaque options from Telegram. Do not route pictures through that flow.
use super::{Edit, Item, Owner, color, photos};
use crate::{
    telegram::settings_security::labels::tr,
    ui::{
        appearance::input_menu, assets, calls::join, channel_settings, channel_tools::resource,
        settings_store::business::header, theme::semibold, window,
    },
};
use eframe::egui::{self, Align2, FontId, Key, Modifiers, Rect, Sense, Stroke, Ui, Vec2, vec2};
use grammers_tl_types::enums::ReportReason as Reason;

#[derive(Default)]
pub(super) struct Form {
    reason: Option<Reason>,
    comment: String,
    edits: input_menu::History,
    focus: bool,
    art: header::State,
}
pub(super) enum Result {
    Stay,
    Close,
    Submit(Edit),
}
const LIMIT: usize = 512;

fn title(owner: Owner, video: bool) -> &'static str {
    match (owner, video) {
        (Owner::Bot, false) => tr("lng_report_profile_photo_title", "Пожаловаться на фото"),
        (Owner::Bot, true) => tr("lng_report_profile_video_title", "Пожаловаться на фото"),
        (Owner::Channel, false) => tr(
            "lng_report_channel_photo_title",
            "Пожаловаться на фото канала",
        ),
        (Owner::Channel, true) => tr(
            "lng_report_channel_video_title",
            "Пожаловаться на фото канала",
        ),
        (Owner::Group, false) => tr(
            "lng_report_group_photo_title",
            "Пожаловаться на фото группы",
        ),
        (Owner::Group, true) => tr(
            "lng_report_group_video_title",
            "Пожаловаться на фото группы",
        ),
    }
}

fn reasons(ui: &mut Ui) -> Option<Reason> {
    use Reason::*;
    let mut result = None;
    let items = [
        (
            InputReportReasonSpam,
            tr("lng_report_reason_spam", "Спам"),
            "menu/delete",
            resource!("menu/delete"),
        ),
        (
            InputReportReasonViolence,
            tr("lng_report_reason_violence", "Насилие"),
            "menu/violence",
            resource!("menu/violence"),
        ),
        (
            InputReportReasonChildAbuse,
            tr("lng_report_reason_child_abuse", "Детская порнография"),
            "menu/block",
            resource!("menu/block"),
        ),
        (
            InputReportReasonPornography,
            tr("lng_report_reason_pornography", "Порнография"),
            "menu/porn",
            resource!("menu/porn"),
        ),
        (
            InputReportReasonCopyright,
            tr("lng_report_reason_copyright", "Авторские права"),
            "menu/copyright",
            resource!("menu/copyright"),
        ),
        (
            InputReportReasonOther,
            tr("lng_report_reason_other", "Другое"),
            "menu/report",
            resource!("menu/report"),
        ),
    ];
    ui.add_space(8.);
    for (reason, label, id, source) in items {
        let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
        if hit.hovered() || hit.has_focus() || hit.is_pointer_button_down_on() {
            ui.painter().rect_filled(
                r,
                0.,
                color(if hit.is_pointer_button_down_on() {
                    "windowBgRipple"
                } else {
                    "windowBgOver"
                }),
            );
        }
        assets::paint_icon(
            ui.painter(),
            &assets::load_adaptive_mask(ui.ctx(), id, source),
            Rect::from_center_size(r.left_center() + vec2(32., 0.), Vec2::splat(24.)),
            color("windowBoldFg"),
        );
        ui.painter().text(
            r.left_center() + vec2(62., 0.),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.),
            color("windowFg"),
        );
        if hit
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            result = Some(reason);
        }
    }
    result
}

impl Form {
    fn details(&mut self, ui: &mut Ui) -> bool {
        let width = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(width, 139.), Sense::hover());
        header::paint(
            ui,
            &mut self.art,
            header::Art::ReportDetails,
            Rect::from_center_size(area.center_top() + vec2(0., 60.), Vec2::splat(120.)),
        );
        let about = tr(
            "lng_report_details_about",
            "Вы можете указать дополнительную информацию в комментарии.",
        );
        let ink = color("windowFg");
        let mut job = egui::text::LayoutJob::simple(
            about.into(),
            FontId::proportional(14.),
            ink,
            width - 48.,
        );
        job.sections[0].format.line_height = Some(22.);
        let galley = ui.painter().layout_job(job);
        let (r, _) = ui.allocate_exact_size(vec2(width, galley.size().y + 8.), Sense::hover());
        ui.painter().galley(r.min + vec2(24., 0.), galley, ink);
        let id = ui.scope_id().with("photo-report-details");
        let enter = ui.memory(|m| m.has_focus(id))
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.input_mut(|i| {
                // InputField::ShouldSubmit(Enter): Ctrl or Shift alone inserts
                // a line break. The plain and Ctrl+Shift chords submit.
                let mut send = false;
                i.events.retain_mut(|event| {
                    if let egui::Event::Key {
                        key: Key::Enter,
                        pressed: true,
                        modifiers,
                        ..
                    } = event
                    {
                        let command = modifiers.command || modifiers.ctrl || modifiers.mac_cmd;
                        if command == modifiers.shift {
                            send = true;
                            return false;
                        }
                        *modifiers = Modifiers::NONE;
                    }
                    true
                });
                send
            });
        let w = (width - 48.).max(32.);
        let (label, _) = ui.allocate_exact_size(vec2(width, 26.), Sense::hover());
        let field = egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(24, 0))
            .show(ui, |ui| {
                // newGroupDescription includes the floating label above the
                // editor and the 5 px bottom area in its 116 px limit.
                ui.spacing_mut().interact_size.y = 24.;
                egui::ScrollArea::vertical()
                    .id_salt(id.with("comment-view"))
                    .max_height(116. - 26. - 5.)
                    .min_scrolled_height(24.)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let hit = ui.add(
                            egui::TextEdit::multiline(&mut self.comment)
                                .id(id)
                                .char_limit(LIMIT)
                                .font(FontId::proportional(14.))
                                .frame(egui::Frame::NONE)
                                .margin(egui::Margin {
                                    left: 1,
                                    right: 1,
                                    top: 0,
                                    bottom: 4,
                                })
                                .desired_width(w)
                                .desired_rows(1),
                        );
                        self.edits.field(&hit, &mut self.comment, LIMIT, true);
                        channel_settings::group::editor::clamp_utf16(&mut self.comment, LIMIT);
                        if std::mem::take(&mut self.focus) {
                            hit.request_focus();
                        }
                        hit
                    })
                    .inner
            });
        let active = field.inner.has_focus();
        let tint = color(if active {
            "windowActiveTextFg"
        } else {
            "windowSubTextFg"
        });
        let floating = active || !self.comment.is_empty();
        let y = if floating {
            label.center().y + 2.
        } else {
            field.response.rect.center().y
        };
        ui.painter().text(
            egui::pos2(label.left() + 24., y),
            Align2::LEFT_CENTER,
            tr("lng_report_details", "Комментарий"),
            if floating {
                semibold(12.)
            } else {
                FontId::proportional(14.)
            },
            tint,
        );
        let (line, _) = ui.allocate_exact_size(vec2(width, 5.), Sense::hover());
        ui.painter().hline(
            line.left() + 24. ..=line.right() - 24.,
            line.bottom() - 1.,
            Stroke::new(if active { 2. } else { 1. }, tint),
        );
        enter
    }

    pub(super) fn show(&mut self, root: &Ui, owner: Owner, photo: Item) -> Result {
        let body = window::body_rect(root);
        let details = self.reason.is_some();
        let name = if details {
            tr("lng_profile_report", "Пожаловаться")
        } else {
            title(owner, photos::video(&photo).is_some())
        };
        let mut reason = None;
        let mut submit = false;
        let mut cancel = false;
        let modal = join::dialog(
            root,
            if details {
                "profile-photo-details"
            } else {
                "profile-photo-reasons"
            },
        )
        .show(root.ctx(), |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let width = 320f32.min((body.width() - 20.).max(120.));
            ui.set_width(width);
            let (r, _) = ui.allocate_exact_size(vec2(width, 48.), Sense::hover());
            join::heading(ui, r, name);
            egui::ScrollArea::vertical()
                .id_salt(("photo-report", details))
                .max_height((body.height() - 122.).max(34.))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if details {
                        submit = self.details(ui);
                    } else {
                        reason = reasons(ui);
                    }
                });
            let (footer, _) = ui.allocate_exact_size(vec2(width, 54.), Sense::hover());
            if details {
                let (send, back) =
                    join::footer(ui, footer, tr("lng_report_button", "Пожаловаться"), true);
                submit |= send;
                cancel = back;
            } else {
                cancel = channel_settings::modal_footer_button(
                    ui,
                    footer,
                    footer.right() - 10.,
                    tr("lng_cancel", "Отмена"),
                    true,
                )
                .0;
            }
        });
        if cancel || modal.should_close() {
            if self.reason.take().is_none() {
                return Result::Close;
            }
            self.comment.clear();
            self.edits = input_menu::History::default();
            self.focus = false;
        } else if let Some(reason) = reason {
            self.reason = Some(reason);
            self.focus = true;
        } else if submit && let Some(reason) = self.reason.take() {
            return Result::Submit(Edit::Report {
                photo,
                reason,
                comment: std::mem::take(&mut self.comment),
            });
        }
        Result::Stay
    }
}
