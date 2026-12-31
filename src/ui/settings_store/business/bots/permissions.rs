//! data_business_chatbots.cpp and CreateEditChatbotPermissions.
//! Reading the selected chats is implicit, not the mark-as-read RPC flag.
use super::*;
use crate::ui::{
    channel_settings::{group::permissions::arrow, modal_footer_button},
    controls,
};

const NAMES: [&str; 15] = [
    "Чтение сообщений",
    "Ответы на сообщения",
    "Отметки о прочтении",
    "Удаление исходящих",
    "Удаление входящих",
    "Изменение имени",
    "Изменение раздела «О себе»",
    "Изменение фото профиля",
    "Смена имени пользователя",
    "Просмотр подарков и звёзд",
    "Обмен подарков на звёзды",
    "Настройка подарков",
    "Передача и улучшение подарков",
    "Отправка звёзд",
    "Управление историями",
];
const GROUPS: [(&str, usize, usize); 4] = [
    ("Управление сообщениями", 0, 5),
    ("Управление профилем", 5, 9),
    ("Управление подарками и звёздами", 9, 14),
    ("Управление историями", 14, 15),
];

pub(super) struct Rights {
    checked: [bool; 15],
    expanded: [bool; 4],
    notice: Option<(&'static str, &'static str, String)>,
}
impl Default for Rights {
    fn default() -> Self {
        Self::new(None)
    }
}
impl Rights {
    pub(super) fn new(raw: Option<&BusinessBotRights>) -> Self {
        let mut checked = raw
            .map(|r| {
                [
                    true,
                    r.reply,
                    r.read_messages,
                    r.delete_sent_messages,
                    r.delete_received_messages,
                    r.edit_name,
                    r.edit_bio,
                    r.edit_profile_photo,
                    r.edit_username,
                    r.view_gifts,
                    r.sell_gifts,
                    r.change_gift_settings,
                    r.transfer_and_upgrade_gifts,
                    r.transfer_stars,
                    r.manage_stories,
                ]
            })
            .unwrap_or_default();
        checked[0] = true;
        Self {
            checked,
            expanded: [false; 4],
            notice: None,
        }
    }

    pub(super) fn value(&self) -> BusinessBotRights {
        let [
            _,
            reply,
            read_messages,
            delete_sent_messages,
            delete_received_messages,
            edit_name,
            edit_bio,
            edit_profile_photo,
            edit_username,
            view_gifts,
            sell_gifts,
            change_gift_settings,
            transfer_and_upgrade_gifts,
            transfer_stars,
            manage_stories,
        ] = self.checked;
        BusinessBotRights {
            reply,
            read_messages,
            delete_sent_messages,
            delete_received_messages,
            edit_name,
            edit_bio,
            edit_profile_photo,
            edit_username,
            view_gifts,
            sell_gifts,
            change_gift_settings,
            transfer_and_upgrade_gifts,
            transfer_stars,
            manage_stories,
        }
    }

    fn warn_new(&mut self, before: [bool; 15], peer: &Recipient) {
        let enabled = |i: usize| !before[i] && self.checked[i];
        let (key, text) = match (enabled(10) || enabled(12), enabled(13), enabled(8)) {
            (true, true, _) => (
                "lng_chatbots_warning_both_text",
                "Бот {bot} сможет управлять Вашими подарками и звёздами, в том числе передавать их другим пользователям.",
            ),
            (true, _, _) => (
                "lng_chatbots_warning_gifts_text",
                "Бот {bot} сможет управлять Вашими подарками, в том числе передавать их другим пользователям.",
            ),
            (_, true, _) => (
                "lng_chatbots_warning_stars_text",
                "Бот {bot} сможет переводить Ваши звёзды.",
            ),
            (_, _, true) => (
                "lng_chatbots_warning_username_text",
                "Бот {bot} сможет устанавливать и удалять имена пользователя для Вашего аккаунта. Это может привести к потере Вашего текущего имени пользователя.",
            ),
            _ => return,
        };
        self.notice = Some((key, text, peer.title.clone()));
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, peer: &Recipient) {
        let previous = self.checked;
        ui.add_space(6.);
        appearance::subsection_title(ui, "Разрешения для бота");
        for (index, (label, first, end)) in GROUPS.into_iter().enumerate() {
            let rect = ui
                .allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover())
                .0;
            let split = end - first > 1;
            let id = ui.scope_id().with(("bot-permissions", peer.id, index));
            let button = if split {
                rect.with_min_x(rect.right() - 70.)
            } else {
                rect
            };
            let toggle = hit(ui, button, id.with("toggle"));
            let flags = &mut self.checked[first..end];
            if toggle.clicked() {
                let on = !flags.contains(&true);
                flags.fill(on);
                if first == 0 {
                    flags[0] = true;
                }
            }
            let count = flags.iter().filter(|c| **c).count();
            controls::paint_toggle(
                ui,
                toggle.id,
                Rect::from_center_size(rect.right_center() - vec2(36., 0.), vec2(32., 18.)),
                count > 0,
                color("windowBgActive"),
                color("attentionButtonFg"),
            );
            let title = rect.with_max_x(rect.right() - 70.);
            if split {
                let label_hit = hit(ui, title, id.with("label"));
                if label_hit.clicked() {
                    self.expanded[index] = !self.expanded[index];
                }
                ui.painter().vline(
                    title.right() - 0.5,
                    title.center().y - 9. ..=title.center().y + 9.,
                    egui::Stroke::new(1., color("windowBgOver")),
                );
                let p = ui.painter_at(title);
                let count_text = format!("{count}/{}", flags.len());
                let width = p
                    .layout_no_wrap(count_text.clone(), semibold(12.), color("windowFg"))
                    .size()
                    .x;
                let x = title.left() + 22.;
                let advance = paint_left_elided(
                    ui,
                    title,
                    label,
                    FontId::proportional(13.),
                    color("windowFg"),
                    x,
                    title.right() - width - 34.,
                );
                let total = p.text(
                    title.left_center() + vec2(22. + advance + 6., 0.),
                    Align2::LEFT_CENTER,
                    count_text,
                    semibold(12.),
                    color("windowFg"),
                );
                arrow(
                    ui,
                    id.with("arrow"),
                    total.right_center() + vec2(17., 0.),
                    self.expanded[index],
                );
            } else {
                paint_left_elided(
                    ui,
                    title,
                    label,
                    FontId::proportional(14.),
                    color("windowFg"),
                    title.left() + 22.,
                    title.right(),
                );
            }
            if self.expanded[index] {
                for (n, flag) in flags.iter_mut().enumerate() {
                    let row = ui
                        .allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover())
                        .0;
                    if !ui.is_rect_visible(row) {
                        continue;
                    }
                    let i = first + n;
                    let click = ui.interact(row.shrink2(vec2(22., 0.)), id.with(i), Sense::click());
                    if i != 0 && click.clicked() {
                        *flag = !*flag;
                    }
                    controls::check_with_id(
                        ui,
                        click.id,
                        Rect::from_center_size(row.left_center() + vec2(33., 0.), Vec2::splat(22.)),
                        *flag,
                        click.hovered() && i != 0,
                    );
                    paint_left_elided(
                        ui,
                        row,
                        NAMES[i],
                        FontId::proportional(14.),
                        color("windowFg"),
                        row.left() + 59.,
                        row.right() - 16.,
                    );
                }
            }
        }
        ui.add_space(6.);
        if self.checked != previous {
            self.warn_new(previous, peer);
        }
    }

    pub(super) fn warning(&mut self, root: &mut egui::Ui, app: &RAyugramApp) {
        let Some((key, fallback, name)) = &self.notice else {
            return;
        };
        let labels = app.store_settings.premium.as_ref().map(|s| &s.labels);
        let title = labels.map_or("Внимание", |p| {
            p.text("lng_chatbots_warning_title", "Внимание")
        });
        let text = labels
            .map_or(*fallback, |p| p.text(key, fallback))
            .replace("**", "")
            .replace("{bot}", name);
        let mut ok = false;
        let shown = join::dialog(root, "business-privilege-warning").show(root.ctx(), |ui| {
            let width = (root.max_rect().width() - 24.).clamp(212., 320.);
            let mut job = egui::text::LayoutJob::simple(
                text,
                FontId::proportional(14.),
                color("windowFg"),
                width - 48.,
            );
            job.sections[0].format.line_height = Some(22.);
            let g = ui.fonts_mut(|f| f.layout_job(job));
            let r = ui
                .allocate_exact_size(vec2(width, 110. + g.size().y), Sense::hover())
                .0;
            join::heading(ui, r, title);
            ui.painter()
                .galley(r.min + vec2(24., 48.), g, color("windowFg"));
            ok = modal_footer_button(
                ui,
                r.with_min_y(r.bottom() - 54.),
                r.right() - 10.,
                "ОК",
                true,
            )
            .0;
        });
        if ok || shown.should_close() {
            self.notice = None;
        }
    }
}
fn hit(ui: &egui::Ui, r: Rect, id: egui::Id) -> egui::Response {
    let hit = ui
        .interact(r, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.hovered() || hit.is_pointer_button_down_on() {
        ui.painter().rect_filled(r, 0., color("windowBgOver"));
    }
    hit
}
