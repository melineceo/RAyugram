//! info/channel_statistics/boosts/giveaway/select_countries_box.cpp.
//! Polls use Telegram's default English display names, including Fragment.
use crate::{
    app::RAyugramApp,
    ui::{
        calls::join, controls, emoji_panel::emoji, multi_select::Selection, scroll, theme::color,
    },
};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Vec2, vec2};

struct Entry {
    iso: String,
    name: String,
    terms: Vec<String>,
    flag: u32,
}

fn flag(iso: &str) -> Option<String> {
    if iso == "FT" {
        return Some("🏴‍☠️".to_owned());
    }
    if iso.len() != 2 || !iso.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    iso.bytes()
        .map(|b| char::from_u32(0x1f1e6 + u32::from(b - b'A')))
        .collect()
}
pub(in crate::ui) struct Catalog(Vec<Entry>);
impl Default for Catalog {
    fn default() -> Self {
        Self::from(
            crate::telegram::countries::fallback()
                .into_iter()
                .map(|c| (c.iso, c.name)),
        )
    }
}
impl Catalog {
    pub(super) fn from(names: impl Iterator<Item = (String, String)>) -> Self {
        let mut seen = std::collections::HashSet::new();
        let mut entries = names
            .filter_map(|(iso, original)| {
                if !seen.insert(iso.clone()) {
                    return None;
                }
                let glyph = flag(&iso)?;
                let flag = emoji::index_of(&glyph)?;
                let mut terms = vec![glyph, original.to_lowercase()];
                if original == "USA" {
                    terms.push("united states of america".to_owned());
                }
                let name = if iso == "FT" {
                    terms.push("fragment".to_owned());
                    "Fragment".to_owned()
                } else {
                    original
                };
                Some(Entry {
                    iso,
                    name,
                    terms,
                    flag,
                })
            })
            .collect::<Vec<_>>();
        entries.sort_by_cached_key(|e| e.name.to_lowercase());
        Self(entries)
    }
    pub(in crate::ui) fn label(&self, selected: &[String]) -> String {
        match selected {
            [] => String::new(),
            [iso] => self
                .0
                .iter()
                .find(|e| &e.iso == iso)
                .map(|e| e.name.clone())
                .unwrap_or_default(),
            many => format!(
                "{} {}",
                many.len(),
                crate::ui::chats::plural_ru(many.len() as i32, "страна", "страны", "стран")
            ),
        }
    }
}

#[derive(Default)]
pub(in crate::ui) struct Picker {
    selected: Vec<String>,
    focus: bool,
    query: String,
    chips: Selection,
    warning: Option<std::time::Instant>,
}
impl Picker {
    pub(in crate::ui) fn new(catalog: &Catalog, selection: &[String]) -> Self {
        Self {
            selected: catalog
                .0
                .iter()
                .filter(|c| selection.contains(&c.iso))
                .map(|c| c.iso.clone())
                .collect(),
            focus: true,
            ..Self::default()
        }
    }
    fn toggle(&mut self, iso: &str, limit: usize) {
        if self.selected.iter().any(|s| s == iso) {
            self.selected.retain(|s| s != iso);
        } else if self.selected.len() < limit {
            self.selected.push(iso.into());
        } else {
            self.warning = Some(std::time::Instant::now());
        }
        self.focus = true;
    }
    pub(in crate::ui) fn show(
        &mut self,
        root: &egui::Ui,
        app: &RAyugramApp,
        catalog: &Catalog,
        committed: &mut Vec<String>,
        limit: usize,
    ) -> bool {
        let size = (crate::ui::window::body_rect(root).size() - vec2(20., 20.)).clamp(
            vec2(130., 170.),
            vec2(320., (catalog.0.len() as f32 * 34. + 116.).max(200.)),
        );
        let out = join::dialog(root, "poll-choose-countries").show(root.ctx(), |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let r = ui.allocate_exact_size(size, Sense::hover()).0;
            let mut flags = Vec::new();
            let mut chips = Vec::new();
            for iso in &self.selected {
                if let Some((idx, c)) = catalog.0.iter().enumerate().find(|(_, e)| &e.iso == iso) {
                    flags.push(c.flag);
                    chips.push((idx as i64 + 1, c.name.as_str(), false));
                }
            }
            let (height, removed, changed) = self.chips.countries(
                ui,
                app,
                r.translate(vec2(0., 8.)),
                &chips,
                &mut self.query,
                &mut self.focus,
                &flags,
            );
            if let Some(i) = removed.and_then(|i| chips.get(i)) {
                self.toggle(&catalog.0[(i.0 - 1) as usize].iso, limit);
            }
            let view = Rect::from_min_max(r.min + vec2(0., 8. + height), r.max - vec2(0., 54.));
            let mut body = ui.new_child(egui::UiBuilder::new().max_rect(view));
            body.shrink_clip_rect(view);
            let query = self.query.to_lowercase();
            let rows = catalog
                .0
                .iter()
                .filter(|c| c.terms.iter().any(|s| s.starts_with(&query)))
                .collect::<Vec<_>>();
            if changed {
                scroll::reset(&body, "country-list");
            }
            let area = scroll::vertical(&body, "country-list", false)
                .auto_shrink([false, false])
                .show(&mut body, |ui| {
                    ui.add_space(5.);
                    if rows.is_empty() {
                        let r = ui
                            .allocate_exact_size(vec2(view.width(), 90.), Sense::hover())
                            .0;
                        ui.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            "Нет результатов",
                            FontId::proportional(14.),
                            color("windowSubTextFg"),
                        );
                    }
                    for c in rows {
                        let (row, hit) =
                            ui.allocate_exact_size(vec2(view.width(), 34.), Sense::click());
                        if !ui.is_rect_visible(row) {
                            continue;
                        }
                        if hit.hovered() {
                            ui.painter().rect_filled(row, 0., color("windowBgOver"));
                        }
                        if hit
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.toggle(&c.iso, limit);
                        }
                        controls::paint_radio(
                            ui,
                            ui.scope_id().with(&c.iso),
                            row.left_center() + vec2(32., 0.),
                            self.selected.contains(&c.iso),
                        );
                        emoji::paint_emoji(
                            ui.painter(),
                            c.flag,
                            Rect::from_center_size(
                                row.left_center() + vec2(72., 0.),
                                Vec2::splat(16.),
                            ),
                            Color32::WHITE,
                        );
                        let font = FontId::proportional(14.);
                        let fg = color("windowFg");
                        let label = crate::ui::appearance::elided_text(
                            ui,
                            &c.name,
                            font.clone(),
                            fg,
                            (row.width() - 96.).max(20.),
                        )
                        .0;
                        ui.painter().text(
                            row.left_center() + vec2(86., 0.),
                            Align2::LEFT_CENTER,
                            label,
                            font,
                            fg,
                        );
                    }
                    ui.add_space(5.);
                });
            scroll::overlay(&body, &area, scroll::Kind::Dialogs);
            ui.painter()
                .hline(r.x_range(), view.bottom(), (1., color("shadowFg")));
            if self
                .warning
                .is_some_and(|at| at.elapsed().as_secs_f32() < 2.5)
            {
                let name = crate::ui::chats::plural_ru(limit as i32, "страны", "стран", "стран");
                super::controls::toast(ui, &format!("Можно выбрать до {limit} {name}."));
            }
            join::footer(ui, r, "Сохранить", self.selected.len() <= limit)
        });
        let (save, cancel) = out.inner;
        if save {
            committed.clone_from(&self.selected);
        }
        save || cancel || out.should_close()
    }
}

#[test]
fn only_available_countries_are_offered_and_limited() {
    let catalog = Catalog::from(
        [
            ("US", "USA"),
            ("AM", "Armenia"),
            ("FT", "Anonymous Numbers"),
            ("AM", "Armenia"),
            ("zz", "Unknown"),
        ]
        .into_iter()
        .map(|(i, n)| (i.to_string(), n.to_string())),
    );
    assert_eq!(
        catalog.0.iter().map(|c| &*c.name).collect::<Vec<_>>(),
        ["Armenia", "Fragment", "USA"]
    );
    let initial = vec!["AM".into()];
    let mut picker = Picker::new(&catalog, &initial);
    picker.toggle("FT", 1);
    assert!(picker.warning.is_some());
    assert_eq!(picker.selected, initial);
    picker.toggle("AM", 1);
    picker.toggle("FT", 1);
    assert_eq!(catalog.label(&picker.selected), "Fragment");
    assert_eq!(catalog.label(&initial), "Armenia");
    assert!(catalog.0[2].terms.iter().any(|s| s.starts_with("united")));
}
