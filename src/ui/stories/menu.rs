//! The viewer dropdown and the context menu are generated from the same
//! source (OverlayWidget::fillContextMenuActions). Never keep an action for
//! a previous owner alive across a story transition.
use super::*;
use crate::telegram::settings_security::labels::tr;
use crate::ui::{
    assets,
    channel_settings::modal_footer_button,
    channel_tools::resource,
    media_view::menu::{self as popup, Choice},
    theme::color,
};
use egui::{Key, pos2, vec2};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Item {
    Profile(bool),
    Copy(bool),
    Share,
    Delete,
    Save,
    Stats,
    Report,
}

impl Choice for Item {
    fn label(self) -> String {
        match self {
            Self::Profile(true) => tr("lng_mediaview_save_to_profile", "Опубликовать в профиле"),
            Self::Profile(false) => tr("lng_mediaview_archive_story", "Переместить в архив"),
            Self::Copy(true) => "Копировать кадр",
            Self::Copy(false) => "Копировать",
            Self::Share => "Переслать",
            Self::Delete => "Удалить",
            Self::Save => "Сохранить как...",
            Self::Stats => "Статистика",
            Self::Report => "Пожаловаться",
        }
        .to_owned()
    }
    fn icon(self, ui: &egui::Ui) -> egui::TextureHandle {
        macro_rules! mask {
            ($name:literal) => {
                assets::load_adaptive_mask(ui.ctx(), $name, resource!($name))
            };
        }
        match self {
            Self::Profile(true) => mask!("menu/stories_save"),
            Self::Profile(false) => mask!("menu/stories_archive"),
            Self::Copy(_) => mask!("menu/copy"),
            Self::Share => mask!("menu/forward"),
            Self::Delete => mask!("menu/delete"),
            Self::Save => mask!("menu/download"),
            Self::Stats => mask!("menu/stats"),
            Self::Report => mask!("menu/report"),
        }
    }
    fn shortcut(self, key: Key) -> bool {
        matches!((self, key), (Self::Copy(_), Key::C) | (Self::Save, Key::S))
    }
}

pub(super) fn position(ui: &egui::Ui, field: Rect) -> Pos2 {
    let mut corner = ui.available_rect_before_wrap().right_bottom() - vec2(23., 27.);
    if field.right() > corner.x - 115. && field.bottom() > corner.y - 27. {
        corner.y = field.top() - 27.;
    }
    corner
}

impl Viewer {
    pub(super) fn choices(&self, own: bool, stats: bool) -> Vec<Item> {
        let mut items = Vec::new();
        let Some(content) = self.content.as_ref() else {
            return items;
        };
        if own {
            items.push(Item::Profile(!content.in_profile));
        }
        if self.copy_image().is_some() {
            items.push(Item::Copy(matches!(content.media, StoryMedia::Video(_))));
        }
        if content.shareable().is_some() {
            items.push(Item::Share);
        }
        if own || content.can_delete {
            items.push(Item::Delete);
        }
        if content.can_download {
            items.push(Item::Save);
        }
        if stats {
            items.push(Item::Stats);
        }
        if !own {
            items.push(Item::Report);
        }
        items
    }
    fn menu_id(&self, ui: &egui::Ui) -> egui::Id {
        ui.scope_id().with(("story-actions", self.token))
    }
    pub(super) fn close_menu(&mut self, ui: &egui::Ui) {
        egui::Popup::close_id(ui.ctx(), self.menu_id(ui));
        self.actions = false;
    }
    pub(super) fn menu(
        &mut self,
        ui: &egui::Ui,
        bounds: Rect,
        layout: Layout,
        own: bool,
        stats: bool,
        writing: bool,
    ) -> Option<Item> {
        if self.content.is_none()
            || self.composer.modal()
            || self.pending.is_some()
            || self.report.is_some()
            || self.confirm_delete
        {
            return None;
        }
        let id = self.menu_id(ui);
        let more = popup::more_button(ui, position(ui, layout.field));
        let context = ui.input(|i| {
            i.pointer.interact_pos().filter(|p| {
                i.pointer.secondary_clicked()
                    && layout.card.contains(*p)
                    && p.y > bounds.top() + 32.
            })
        });
        let (_, _, choice) = popup::popup(ui, id, bounds, Some(more), false, context, || {
            self.choices(own, stats)
        });
        self.actions = egui::Popup::is_id_open(ui.ctx(), id);
        if writing
            && context.is_none()
            && ui.input(|i| {
                i.modifiers.command || i.events.iter().any(|e| matches!(e, egui::Event::Copy))
            })
        {
            None
        } else {
            choice
        }
    }
}

pub(super) fn confirm_delete(root: &egui::Ui) -> Option<bool> {
    let id = egui::Id::unique("story-delete");
    let mut answer = None;
    let modal = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).constrain_to(root.ctx().content_rect()))
        .frame(
            egui::Frame::new()
                .fill(color("groupCallMenuBg"))
                .corner_radius(6.),
        )
        .backdrop_color(color("layerBg"))
        .show(root.ctx(), |ui| {
            let w = (root.ctx().content_rect().width() - 20.).clamp(150., 320.);
            let mut job = egui::text::LayoutJob::simple(
                tr(
                    "lng_stories_delete_one_sure",
                    "Вы уверены, что хотите удалить эту историю?",
                )
                .to_owned(),
                egui::FontId::proportional(14.),
                color("groupCallMembersFg"),
                w - 48.,
            );
            job.sections[0].format.line_height = Some(22.);
            let galley = ui.painter().layout_job(job);
            let (r, _) =
                ui.allocate_exact_size(vec2(w, 20. + galley.size().y + 8. + 54.), Sense::hover());
            ui.painter()
                .galley(r.min + vec2(24., 20.), galley, color("groupCallMembersFg"));
            let bar = Rect::from_min_max(pos2(r.left(), r.bottom() - 54.), r.max);
            let (ok, right) = modal_footer_button(ui, bar, r.right() - 10., "Удалить", true);
            let (cancel, _) = modal_footer_button(ui, bar, right - 6., "Отмена", true);
            if cancel {
                answer = Some(false);
            }
            if ok {
                answer = Some(true);
            }
        });
    if modal.should_close() {
        Some(false)
    } else {
        answer
    }
}
