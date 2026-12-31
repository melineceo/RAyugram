use crate::ui::theme::color as palette_color;
use std::sync::{Arc, Mutex, OnceLock};

use eframe::egui::{self, FontData, FontDefinitions, FontFamily, FontId, RichText, Vec2};
use fontique::{
    Attributes, Collection, CollectionOptions, FontStyle, FontWeight, FontWidth, GenericFamily,
    QueryFamily, QueryStatus, SourceCache, SourceCacheOptions,
};

use crate::app::RAyugramApp;

const SYSTEM: &str = ":system";
const DEFAULT_LABEL: &str = "По умолчанию";
const SYSTEM_LABEL: &str = "Системный";
const REGULAR_PREVIEW: &str = "FontPreviewRegular";
const EMPHASIS_PREVIEW: &str = "FontPreviewSemibold";
const ITALIC_PREVIEW: &str = "FontPreviewItalic";
pub(super) const BOX_DRAWING: &str = "BoxDrawing";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Proportional,
    Monospace,
}

struct NativeFonts {
    collection: Collection,
    sources: SourceCache,
    names: Arc<[String]>,
}

impl NativeFonts {
    fn new() -> Self {
        let mut collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: true,
        });
        let mut names: Vec<_> = collection.family_names().map(str::to_owned).collect();
        names.sort_by_cached_key(|name| name.to_lowercase());
        names.dedup_by(|left, right| left.eq_ignore_ascii_case(right));
        Self {
            collection,
            sources: SourceCache::new(SourceCacheOptions::default()),
            names: names.into(),
        }
    }

    fn face(&mut self, families: &[QueryFamily<'_>], bold: bool, italic: bool) -> Option<FontData> {
        let mut query = self.collection.query(&mut self.sources);
        query.set_families(families.iter().copied());
        query.set_attributes(Attributes::new(
            FontWidth::NORMAL,
            if italic {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            },
            FontWeight::new(if bold { 600.0 } else { 400.0 }),
        ));
        let mut result = None;
        query.matches_with(|font| {
            if (bold && font.synthesis.embolden()) || (italic && font.synthesis.skew().is_some()) {
                return QueryStatus::Continue;
            }
            let (blob, _) = font.blob.clone().into_raw_parts();
            let mut data = FontData::from_blob(blob, font.index);
            for &(tag, value) in font.synthesis.variation_settings() {
                data.tweak.coords.push(tag, value);
            }
            result = Some(data);
            QueryStatus::Stop
        });
        result
    }
}

fn native() -> &'static Mutex<NativeFonts> {
    static FONTS: OnceLock<Mutex<NativeFonts>> = OnceLock::new();
    FONTS.get_or_init(|| Mutex::new(NativeFonts::new()))
}

fn insert_face(
    fonts: &mut FontDefinitions,
    native: &mut NativeFonts,
    key: &str,
    family: FontFamily,
    candidates: &[QueryFamily<'_>],
    bold: bool,
    italic: bool,
) {
    if let Some(data) = native.face(candidates, bold, italic) {
        fonts.font_data.insert(key.to_owned(), Arc::new(data));
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, key.to_owned());
    }
}

fn named(name: &str) -> FontFamily {
    FontFamily::Name(name.to_owned().into())
}

fn proportional_candidates(family: &str) -> Vec<QueryFamily<'_>> {
    match family {
        "" => vec![],
        SYSTEM => vec![
            QueryFamily::Generic(GenericFamily::SystemUi),
            QueryFamily::Generic(GenericFamily::SansSerif),
        ],
        family => vec![QueryFamily::Named(family)],
    }
}

fn monospace_candidates(family: &str) -> Vec<QueryFamily<'_>> {
    if family == SYSTEM {
        return vec![QueryFamily::Generic(GenericFamily::Monospace)];
    }
    let mut candidates = Vec::new();
    if !family.is_empty() {
        candidates.push(QueryFamily::Named(family));
    }
    if cfg!(target_os = "windows") {
        candidates.extend(
            [
                "Cascadia Mono",
                "Consolas",
                "Liberation Mono",
                "Menlo",
                "Courier",
            ]
            .map(QueryFamily::Named),
        );
    }
    candidates.push(QueryFamily::Generic(GenericFamily::Monospace));
    candidates
}

pub fn configure(ctx: &egui::Context, family: &str, mono: &str, preview: Option<(Mode, &str)>) {
    let mut fonts = super::theme::base_fonts();
    let mut native = native().lock().ok();
    if let Some(native) = native.as_deref_mut() {
        let candidates = proportional_candidates(family);
        if !candidates.is_empty() {
            for (key, target, bold, italic) in [
                ("ChosenProportional", FontFamily::Proportional, false, false),
                ("ChosenSemibold", named("OpenSansSemibold"), true, false),
                ("ChosenItalic", named("OpenSansItalic"), false, true),
                (
                    "ChosenSemiboldItalic",
                    named("OpenSansSemiboldItalic"),
                    true,
                    true,
                ),
            ] {
                insert_face(&mut fonts, native, key, target, &candidates, bold, italic);
            }
        }
        insert_face(
            &mut fonts,
            native,
            "ChosenMonospace",
            FontFamily::Monospace,
            &monospace_candidates(mono),
            false,
            false,
        );
        // Windows Qt falls back to full-width box drawing. Keep this
        // family separate so that ordinary Open Sans text is unaffected.
        #[cfg(windows)]
        if family.is_empty() {
            insert_face(
                &mut fonts,
                native,
                BOX_DRAWING,
                named(BOX_DRAWING),
                &[QueryFamily::Named("MS Gothic")],
                false,
                false,
            );
        }
    }
    // Preview is independent from the currently applied family.
    let defaults = super::theme::base_fonts();
    for (key, original, bold, italic) in [
        (REGULAR_PREVIEW, FontFamily::Proportional, false, false),
        (EMPHASIS_PREVIEW, named("OpenSansSemibold"), true, false),
        (ITALIC_PREVIEW, named("OpenSansItalic"), false, true),
    ] {
        let fallback = defaults
            .families
            .get(&original)
            .cloned()
            .unwrap_or_default();
        fonts.families.insert(named(key), fallback);
        if let (Some((mode, family)), Some(native)) = (preview, native.as_deref_mut()) {
            let candidates = match mode {
                Mode::Proportional => proportional_candidates(family),
                Mode::Monospace => monospace_candidates(family),
            };
            if !candidates.is_empty() {
                insert_face(
                    &mut fonts,
                    native,
                    key,
                    named(key),
                    &candidates,
                    mode == Mode::Proportional && bold,
                    mode == Mode::Proportional && italic,
                );
            }
        }
    }
    ctx.set_fonts(fonts);
    ctx.request_repaint();
}

#[derive(Clone)]
struct Picker {
    mode: Mode,
    chosen: String,
    original: String,
    query: String,
    focus: bool,
}

fn id() -> egui::Id {
    egui::Id::unique("choose-chat-font")
}

pub fn label(family: &str) -> &str {
    match family {
        "" => DEFAULT_LABEL,
        SYSTEM => SYSTEM_LABEL,
        family => family,
    }
}

pub fn open(app: &RAyugramApp, mode: Mode, chosen: &str, context: &egui::Context) {
    context.data_mut(|data| {
        data.insert_temp(
            id(),
            Picker {
                mode,
                chosen: chosen.to_owned(),
                original: chosen.to_owned(),
                query: String::new(),
                focus: true,
            },
        )
    });
    app.reload_fonts(Some((mode, chosen)));
}

pub fn show(root: &mut egui::Ui, app: &mut RAyugramApp) {
    let ctx = root.ctx().clone();
    let Some(mut state) = ctx.data(|data| data.get_temp::<Picker>(id())) else {
        return;
    };
    let families = native()
        .lock()
        .ok()
        .map(|fonts| Arc::clone(&fonts.names))
        .unwrap_or_default();
    let previous = state.chosen.clone();
    let mut applied = false;
    let mut cancelled = false;
    let content = ctx.content_rect();
    let width = (content.width() - 36.0).clamp(224.0, 420.0);
    let scroll_height = (content.height() - 270.0).clamp(92.0, 310.0);
    let frame = egui::Frame::new()
        .fill(palette_color("windowBg"))
        .corner_radius(10.0)
        .inner_margin(14.0);
    let modal = egui::Modal::new(id().with("modal"))
        .frame(frame)
        .show(&ctx, |ui| {
            ui.set_width(width);
            ui.label(
                RichText::new(match state.mode {
                    Mode::Proportional => "Выберите шрифт",
                    Mode::Monospace => "Моноширинный шрифт",
                })
                .font(super::theme::semibold(17.0))
                .color(palette_color("windowFg")),
            );
            ui.add_space(10.0);
            let (_, preview_rect) = ui.allocate_space(Vec2::new(ui.available_width(), 104.0));
            let preview = ui.painter().with_clip_rect(preview_rect);
            super::paint_icon(
                &preview,
                &app.assets.background,
                preview_rect,
                egui::Color32::WHITE,
            );
            let bubble = preview_rect.shrink2(Vec2::new(12.0, 13.0));
            preview.rect_filled(bubble, 10.0, palette_color("msgInBg"));
            let draft = match state.mode {
                Mode::Proportional => [
                    ("Предпросмотр шрифта", EMPHASIS_PREVIEW, 15.0),
                    (
                        "Привет! Так будут выглядеть сообщения.",
                        REGULAR_PREVIEW,
                        13.0,
                    ),
                    ("Aa Бб Цц 123", ITALIC_PREVIEW, 13.0),
                ],
                Mode::Monospace => [
                    ("Предпросмотр шрифта", REGULAR_PREVIEW, 15.0),
                    ("let text = \"Привет!\";", REGULAR_PREVIEW, 13.0),
                    ("Aa Бб 123  |  ilMW", REGULAR_PREVIEW, 13.0),
                ],
            };
            for (index, (text, family, size)) in draft.into_iter().enumerate() {
                preview.text(
                    bubble.min + Vec2::new(12.0, 9.0 + index as f32 * 19.0),
                    egui::Align2::LEFT_TOP,
                    text,
                    FontId::new(size, named(family)),
                    palette_color("windowFg"),
                );
            }
            ui.add_space(10.0);
            let edit = ui.add(
                egui::TextEdit::singleline(&mut state.query)
                    .hint_text("Поиск")
                    .desired_width(ui.available_width()),
            );
            if state.focus {
                edit.request_focus();
                state.focus = false;
            }
            let terms: Vec<_> = state
                .query
                .split_whitespace()
                .map(str::to_lowercase)
                .collect();
            let visible = [String::new(), SYSTEM.to_owned()]
                .into_iter()
                .chain(
                    (!state.original.is_empty() && state.original != SYSTEM)
                        .then(|| state.original.clone()),
                )
                .chain(
                    families
                        .iter()
                        .filter(|family| **family != state.original)
                        .cloned(),
                )
                .filter(|family| {
                    let lower = label(family).to_lowercase();
                    terms.iter().all(|term| lower.contains(term))
                })
                .collect::<Vec<_>>();
            if edit.lost_focus()
                && ui.input(|input| input.key_pressed(egui::Key::Enter))
                && let Some(first) = visible.first()
            {
                state.chosen.clone_from(first);
            }
            let scroll = super::scroll::vertical(ui, ("choose-font-list", &state.query), false)
                .max_height(scroll_height)
                .show_rows(ui, 33.0, visible.len(), |ui, rows| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for row in rows {
                        let family = &visible[row];
                        let (rect, response) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 33.0),
                            egui::Sense::click(),
                        );
                        if *family == state.chosen || response.hovered() {
                            ui.painter()
                                .rect_filled(rect, 5.0, palette_color("dialogsBgActive"));
                        }
                        ui.painter().text(
                            egui::pos2(rect.left() + 9.0, rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            label(family),
                            FontId::proportional(13.0),
                            palette_color("windowFg"),
                        );
                        if response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            state.chosen.clone_from(family);
                        }
                    }
                });
            super::scroll::overlay(ui, &scroll, super::scroll::Kind::Dialogs);
            if visible.is_empty() {
                ui.label("Шрифт не найден");
            }
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                applied = ui.button("Применить").clicked();
                cancelled = ui.button("Отмена").clicked();
            });
        });
    if applied {
        match state.mode {
            Mode::Proportional => app.set_font_family(state.chosen),
            Mode::Monospace => {
                app.update_ayu_settings(|settings| settings.mono_font = state.chosen);
                app.reload_fonts(None);
            }
        }
        ctx.data_mut(|data| data.remove::<Picker>(id()));
    } else if cancelled || modal.should_close() {
        ctx.data_mut(|data| data.remove::<Picker>(id()));
        app.reload_fonts(None);
    } else {
        if previous != state.chosen {
            app.reload_fonts(Some((state.mode, &state.chosen)));
        }
        ctx.data_mut(|data| data.insert_temp(id(), state));
    }
}

#[cfg(all(test, target_os = "windows"))]
#[test]
fn native_fonts_supply_distinct_faces_and_preview_is_independent() {
    let ctx = egui::Context::default();
    configure(
        &ctx,
        SYSTEM,
        "Consolas",
        Some((Mode::Proportional, "Times New Roman")),
    );
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        ui.fonts(|fonts| {
            let defs = fonts.definitions();
            assert_eq!(
                defs.families[&FontFamily::Proportional][0],
                "ChosenProportional"
            );
            assert_eq!(defs.families[&FontFamily::Monospace][0], "ChosenMonospace");
            assert_eq!(defs.families[&named(REGULAR_PREVIEW)][0], REGULAR_PREVIEW);
            assert_ne!(
                defs.font_data["ChosenProportional"].bytes(),
                defs.font_data[REGULAR_PREVIEW].bytes()
            );
            let normal = &defs.font_data["ChosenProportional"];
            let emphasis = &defs.font_data["ChosenSemibold"];
            let italic = &defs.font_data["ChosenItalic"];
            assert!(
                normal.bytes() != emphasis.bytes()
                    || normal.index != emphasis.index
                    || normal.tweak != emphasis.tweak
            );
            assert!(
                normal.bytes() != italic.bytes()
                    || normal.index != italic.index
                    || normal.tweak != italic.tweak
            );
        });
    });
    output.textures_delta.clear();
}

#[cfg(test)]
#[test]
fn font_configuration_is_backward_compatible_and_preserves_a_separate_mono_face() {
    let legacy: crate::config::Settings =
        toml::from_str("interface_scale_percent=125\ntext_scale_percent=140").unwrap();
    assert!(legacy.font_family.is_empty());
    assert_eq!(legacy.text_scale_percent, 140);
    let settings = crate::config::Settings {
        font_family: "Segoe UI".into(),
        ..legacy
    };
    let ayu = crate::ayu::settings::AyuSettings {
        mono_font: "Consolas".into(),
        ..Default::default()
    };
    let reloaded: crate::config::Settings =
        toml::from_str(&toml::to_string(&settings).unwrap()).unwrap();
    let ayu_reloaded: crate::ayu::settings::AyuSettings =
        serde_json::from_value(serde_json::to_value(ayu).unwrap()).unwrap();
    assert_eq!(reloaded.font_family, "Segoe UI");
    assert_eq!(ayu_reloaded.mono_font, "Consolas");
}
