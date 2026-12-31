//! Group mode of StickersBox, used by both the management and appearance pages.
use super::super::{hint, visibility};
use super::*;
use crate::telegram::{
    group_admin::appearance::packs::{Catalog, Kind, Pack},
    settings_security::labels::{counted, tr},
    stickers::packs::{Key, Reference},
};
use crate::ui::{channel_settings::modal_footer_button, emoji_panel};

const LOOKUP_DELAY: Duration = Duration::from_secs(1);
pub(super) struct Picker {
    kind: Kind,
    original: Option<i64>,
    choice: Option<Pack>,
    catalog: Option<Catalog>,
    short_name: String,
    due: Option<Instant>,
    read: Option<u64>,
    error: Option<String>,
    focus: bool,
    top: bool,
}

impl Picker {
    pub(super) fn new(kind: Kind) -> Self {
        Self {
            kind,
            original: None,
            choice: None,
            catalog: None,
            short_name: String::new(),
            due: None,
            read: None,
            error: None,
            focus: true,
            top: true,
        }
    }
    pub(super) fn is_emoji(&self) -> bool {
        self.kind == Kind::Emoji
    }
    fn select(&mut self, pack: Option<Pack>) {
        self.read = None;
        self.error = None;
        self.due = None;
        self.short_name = pack
            .as_ref()
            .map_or_else(String::new, |p| p.short_name.clone());
        self.choice = pack;
        self.top = true;
    }
    fn edit(&mut self, now: Instant) {
        let raw = self.kind.short_name(&self.short_name);
        if raw != self.short_name {
            self.short_name = raw.to_owned();
        }
        self.read = None;
        self.error = None;
        self.due = Some(now + LOOKUP_DELAY);
    }
    fn find(&mut self, now: Instant, enter: bool) -> Option<Request> {
        if !enter && self.due.is_none_or(|at| at > now) {
            return None;
        }
        self.due = None;
        if self.short_name.is_empty() {
            self.select(None);
            return None;
        }
        if self
            .choice
            .as_ref()
            .is_some_and(|c| c.short_name == self.short_name)
        {
            return None;
        }
        Some(Request::FindPack(self.kind, self.short_name.clone()))
    }
    fn receive(
        &mut self,
        token: u64,
        result: &Result<super::super::super::ToolPage, String>,
    ) -> bool {
        if self.read != Some(token) {
            return false;
        }
        self.read = None;
        use super::super::super::{Page as ChannelPage, ToolPage};
        use crate::telegram::group_admin::Page as GroupPage;
        match result {
            Ok(ToolPage::Settings(ChannelPage::Group(GroupPage::Appearance(Page::Packs(
                data,
            )))))
                if data.kind == self.kind =>
            {
                self.original = data.current.as_ref().map(|p| p.id);
                self.select(data.current.clone());
                self.catalog = Some(data.clone());
            }
            Ok(ToolPage::Settings(ChannelPage::Group(GroupPage::Appearance(Page::FoundPack(
                pack,
            ))))) => {
                self.select(Some(pack.clone()));
            }
            Err(error) => {
                self.error = Some(error.clone());
                self.choice = None;
            }
            _ => return false,
        }
        true
    }
    fn field(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let rect = space(ui, 44.);
        let at = rect.min + vec2(8., 13.);
        let prefix = ui.painter().text(
            at,
            Align2::LEFT_TOP,
            self.kind.prefix(),
            FontId::proportional(14.),
            color("windowSubTextFg"),
        );
        let width = (rect.right() - prefix.right() - 8.).max(1.);
        let area = Rect::from_min_size(prefix.right_top(), vec2(width, 24.));
        let mut field = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(area)
                .id_salt("group-set-name"),
        );
        let emoji = self.is_emoji();
        let output = egui::TextEdit::singleline(&mut self.short_name)
            .id(ui.scope_id().with("pack-name"))
            .char_limit(128)
            .frame(egui::Frame::NONE)
            .font(FontId::proportional(14.))
            .desired_width(width)
            .margin(egui::Margin::ZERO)
            .hint_text(if emoji { "emojipack" } else { "stickerset" })
            .show(&mut field);
        let resp = &output.response;
        if std::mem::take(&mut self.focus) {
            resp.request_focus();
        }
        let now = Instant::now();
        let menu = crate::ui::appearance::input_menu::show(resp, &mut self.short_name, 128);
        let enter = resp.lost_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter))
            && !egui::Popup::is_any_open(ui.ctx());
        if resp.changed() || menu {
            self.edit(now);
        }
        if enter {
            resp.request_focus();
        }
        let action = self.find(now, enter);
        if let Some(due) = self.due {
            ui.ctx()
                .request_repaint_after(due.saturating_duration_since(now));
        }
        action.map(dispatch)
    }
    fn heading(&self) -> &'static str {
        match self.kind {
            Kind::Stickers => tr("lng_stickers_group_set", "Набор стикеров группы"),
            Kind::Emoji => tr("lng_emoji_group_set", "Набор эмодзи группы"),
        }
    }
    fn subtitle(&self, featured: bool) -> &'static str {
        match (self.kind, featured) {
            (Kind::Stickers, false) => {
                tr("lng_stickers_group_from_your", "Выберите из своих стикеров")
            }
            (Kind::Stickers, true) => tr(
                "lng_stickers_group_from_featured",
                "Выберите из популярных стикеров",
            ),
            (Kind::Emoji, false) => tr("lng_emoji_group_from_your", "Выберите из своих эмодзи"),
            (Kind::Emoji, true) => tr(
                "lng_emoji_group_from_featured",
                "Выберите из популярных эмодзи",
            ),
        }
    }
    fn can_save(&self) -> bool {
        self.catalog.is_some()
            && self.due.is_none()
            && self.read.is_none()
            && self
                .choice
                .as_ref()
                .map_or(self.short_name.is_empty(), |v| {
                    v.short_name == self.short_name
                })
    }
    fn decision(&self, limit: Option<i32>) -> Outcome {
        if !self.can_save() {
            return Outcome::Stay;
        }
        let next = self.choice.as_ref().map(|p| p.id);
        if next == self.original {
            return Outcome::Cancel;
        }
        if self.is_emoji() && next.is_some() && let Some(level) = limit {
            return Outcome::Dispatch(Action::AskBoost(Reason::EmojiPack(level)));
        }
        Outcome::Dispatch(dispatch(Request::SavePack {
            kind: self.kind,
            original: self.original,
            pack: self.choice.clone(),
        }))
    }
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut RAyugramApp,
        pending: bool,
        error: Option<&str>,
        height: f32,
        limit: Option<i32>,
    ) -> Outcome {
        visibility::title(ui, self.heading());
        let mut action = None;
        let block = app.emoji_panel.manager.active() || pending;
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(("group-pack", self.is_emoji()))
            .auto_shrink([false, false])
            .max_height((height - 122.).clamp(76., 492.));
        if std::mem::take(&mut self.top) {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            if self.catalog.is_some() {
                ui.add_enabled_ui(!block, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    let line = space(ui, 1.);
                    ui.painter().rect_filled(line, 0., color("boxDividerBg"));
                    action = self.field(ui);
                    if let Some(current) = &self.choice {
                        let line = space(ui, 1.);
                        ui.painter().rect_filled(line, 0., color("boxDividerBg"));
                        match row(ui, app, current, self.kind, true) {
                            Hit::Choose => {
                                let key = Key {
                                    id: current.id,
                                    access_hash: current.hash,
                                };
                                emoji_panel::packs::open(app, Reference::Id(key), None);
                            }
                            Hit::Clear => {
                                self.select(None);
                                action = None;
                            }
                            Hit::None => {}
                        }
                    }
                    divider(ui);
                    if let Some(data) = &self.catalog {
                        visibility::title(ui, self.subtitle(data.featured));
                        let mut next = None;
                        for pack in &data.sets {
                            if matches!(row(ui, app, pack, self.kind, false), Hit::Choose) {
                                next = Some(pack.clone());
                            }
                        }
                        if let Some(pack) = next {
                            self.select(Some(pack));
                            action = None;
                        }
                    }
                });
            }
            if self.read.is_some() || pending {
                ui.vertical_centered(|ui| ui.spinner());
            }
            if let Some(reason) = self.error.as_deref().or(error) {
                hint(ui, reason);
                if self.catalog.is_none()
                    && !block
                    && self.read.is_none()
                    && footer(ui, "Повторить", true)
                {
                    self.error = None;
                    action = Some(dispatch(Request::Packs(self.kind)));
                }
            }
            ui.add_space(10.);
        });
        let bar = space(ui, 54.);
        let (save, next) = modal_footer_button(
            ui,
            bar,
            bar.right() - 10.,
            "Сохранить",
            !block && self.can_save(),
        );
        let (cancel, _) = modal_footer_button(ui, bar, next - 6., "Отмена", !block);
        if cancel {
            return Outcome::Cancel;
        }
        if save {
            return self.decision(limit);
        }
        action.map_or(Outcome::Stay, Outcome::Dispatch)
    }
}

pub(super) enum Outcome {
    Stay,
    Cancel,
    Dispatch(Action),
}

impl super::super::Panel {
    pub(in crate::ui::channel_settings) fn pack_begin_read(
        &mut self,
        request: &crate::telegram::channel_settings::Request,
        token: u64,
    ) -> bool {
        if matches!(
            request,
            crate::telegram::channel_settings::Request::Group(Edit::Appearance(
                Request::Packs(_) | Request::FindPack(..)
            ))
        ) && let Some(picker) = &mut self.appearance_editor.pack
        {
            picker.read = Some(token);
            picker.error = None;
            return true;
        }
        false
    }
    pub(in crate::ui::channel_settings) fn pack_read(
        &mut self,
        token: u64,
        result: &Result<super::super::super::ToolPage, String>,
    ) -> bool {
        self.appearance_editor
            .pack
            .as_mut()
            .is_some_and(|p| p.receive(token, result))
    }
}

enum Hit {
    None,
    Clear,
    Choose,
}
fn row(ui: &mut egui::Ui, app: &mut RAyugramApp, pack: &Pack, kind: Kind, selected: bool) -> Hit {
    let area = space(ui, 52.);
    if !ui.is_rect_visible(area) {
        return Hit::None;
    }
    let id = ui.scope_id().with(("pack", selected, pack.id));
    let mut body = area;
    let mut clear = false;
    if selected {
        let button = Rect::from_min_size(area.right_top() + vec2(-50., 6.), Vec2::splat(44.));
        body.max.x = button.left();
        let hit = ui
            .interact(button, id.with("clear"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let stroke = egui::Stroke::new(
            1.5,
            color(if hit.hovered() {
                "boxTitleCloseFgOver"
            } else {
                "boxTitleCloseFg"
            }),
        );
        for d in [vec2(6., 6.), vec2(-6., 6.)] {
            ui.painter()
                .line_segment([button.center() - d, button.center() + d], stroke);
        }
        clear = hit.clicked();
    }
    let resp = ui
        .interact(body, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let over = !selected && (resp.hovered() || resp.is_pointer_button_down_on());
    if over {
        ui.painter().rect_filled(area, 0., color("contactsBgOver"));
    }
    let photo = Rect::from_min_size(area.min + vec2(18., 10.), Vec2::splat(32.));
    let shelf = Key {
        id: pack.id,
        access_hash: pack.hash,
    }
    .shelf();
    let media = &mut app.emoji_panel.media;
    media.mark_inline_grid_visible();
    let preview = pack.cover.as_deref().cloned().or_else(|| {
        media
            .items(shelf)?
            .iter()
            .min_by_key(|i| pack.icon != Some(i.doc.id()))
            .cloned()
    });
    if let Some(icon) = preview {
        media.paint_preview(ui, &icon, photo, false, color("windowFg"));
    } else {
        media.request_search_sets(std::iter::once(shelf));
    }
    let p = ui.painter_at(body.shrink2(vec2(6., 0.)));
    let width = (body.width() - 78.).max(1.);
    let name = crate::ui::chats::ellipsize(ui, &pack.title, semibold(13.), width);
    p.text(
        area.min + vec2(66., 7.),
        Align2::LEFT_TOP,
        name,
        semibold(13.),
        color("windowBoldFg"),
    );
    let n = pack.count.max(0) as usize;
    let count = match kind {
        Kind::Emoji => counted("lng_custom_emoji_count", n, ["{count} эмодзи"; 3]),
        Kind::Stickers => counted(
            "lng_stickers_count",
            n,
            ["{count} стикер", "{count} стикера", "{count} стикеров"],
        ),
    };
    p.text(
        area.min + vec2(66., 26.),
        Align2::LEFT_TOP,
        count,
        FontId::proportional(13.),
        color(if over {
            "contactsStatusFgOver"
        } else {
            "contactsStatusFg"
        }),
    );
    if clear {
        Hit::Clear
    } else if resp.clicked() || resp.secondary_clicked() {
        Hit::Choose
    } else {
        Hit::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_pack_waits_one_second_and_discards_lookup_after_new_input_or_selection() {
        let mut p = Picker::new(Kind::Stickers);
        let now = Instant::now();
        p.short_name = "https://t.me/addstickers/valid".into();
        p.edit(now);
        assert_eq!(p.short_name, "valid");
        assert!(p.find(now + Duration::from_millis(999), false).is_none());
        assert!(
            matches!(p.find(now+LOOKUP_DELAY,false),Some(Request::FindPack(Kind::Stickers,name)) if name=="valid")
        );
        p.read = Some(7);
        p.short_name = "other".into();
        p.edit(now);
        assert!(!p.receive(7, &Err("stale".into())));
        assert!(matches!(p.find(now,true),Some(Request::FindPack(_,name)) if name=="other"));
        p.read = Some(8);
        p.select(Some(Pack::fixture(6, Kind::Stickers)));
        assert!(!p.receive(8, &Err("stale".into())));
        assert_eq!(p.short_name, "test_pack_6");
        assert!(p.error.is_none());
    }

    #[test]
    fn group_pack_limit_applies_only_to_a_changed_nonempty_emoji_choice() {
        for kind in [Kind::Emoji, Kind::Stickers] {
            let mut p = Picker::new(kind);
            assert!(matches!(p.decision(None), Outcome::Stay));
            let current = Some(Pack::fixture(1, kind));
            p.catalog = Some(Catalog {
                kind,
                current: current.clone(),
                featured: false,
                sets: vec![],
            });
            p.original = Some(1);
            p.select(current);
            assert!(matches!(p.decision(Some(4)), Outcome::Cancel));
            p.select(None);
            assert!(matches!(
                p.decision(Some(4)),
                Outcome::Dispatch(Action::Request(_))
            ));
            p.select(Some(Pack::fixture(2, kind)));
            assert_eq!(
                matches!(
                    p.decision(Some(4)),
                    Outcome::Dispatch(Action::AskBoost(Reason::EmojiPack(4)))
                ),
                kind == Kind::Emoji
            );
            assert!(matches!(
                p.decision(None),
                Outcome::Dispatch(Action::Request(_))
            ));
            p.short_name = "bad input".into();
            assert!(matches!(p.decision(None), Outcome::Stay));
        }
    }
}
