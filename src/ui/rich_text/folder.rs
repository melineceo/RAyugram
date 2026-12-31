//! Same title and animation preference in Settings, SideBarButton and the tabs strip.
use super::*;
use crate::{app::RAyugramApp, telegram::filters::ChatFilter};
use egui::{Painter, Pos2};

fn documents() -> egui::Id {
    egui::Id::unique("folder-emoji-visible")
}

pub(in crate::ui) fn take_visible(ctx: &egui::Context) -> Vec<i64> {
    ctx.data_mut(|d| d.remove_temp::<Vec<i64>>(documents()))
        .unwrap_or_default()
}

pub(in crate::ui) struct Title<'a> {
    pub galley: Arc<Galley>,
    custom: Option<(&'a Library, Vec<(i64, Rect)>, bool)>,
    fg: Color32,
}

impl<'a> Title<'a> {
    pub(in crate::ui) fn new(
        ui: &egui::Ui,
        source: Option<(&'a RAyugramApp, &ChatFilter)>,
        mut job: LayoutJob,
    ) -> Self {
        let fg = job.sections[0].format.color;
        let font = job.sections[0].format.font_id.clone();
        if let Some((app, filter)) = source.filter(|(app, f)| !app.ayu.streamer_mode && f.id != 0) {
            let grammers_tl_types::enums::TextWithEntities::Entities(title) = &filter.title;
            if !title.entities.is_empty() && job.text == title.text {
                let media = &app.emoji_panel.media;
                let mut rich = crate::telegram::entities::from_tl(&title.text, &title.entities);
                rich.entities.retain(
                    |e| matches!(e.kind,EntityKind::CustomEmoji{document_id} if document_id!=0),
                );
                if !rich.entities.is_empty() {
                    job.sections =
                        sections_for(&rich, &TextColors::from_text(fg), true, font.size, |id| {
                            media.has_preview(id)
                        });
                    for section in &mut job.sections {
                        section.format.font_id = font.clone();
                    }
                    let galley = ui.painter().layout_job(job);
                    let mut slots = inline_emoji_rects(&rich, &galley, true);
                    if galley.elided
                        && let Some(row) = galley.rows.last()
                        && let Some(last) = row.glyphs.last()
                    {
                        let overflow = row.pos.x + last.pos.x;
                        slots.retain(|(_, r)| r.center().y < row.pos.y || r.center().x < overflow);
                    }
                    return Self {
                        galley,
                        custom: Some((media, slots, !filter.title_noanimate)),
                        fg,
                    };
                }
            }
        }
        Self {
            galley: ui.painter().layout_job(job),
            custom: None,
            fg,
        }
    }

    pub(in crate::ui) fn paint(self, ui: &egui::Ui, p: &Painter, at: Pos2) {
        p.galley(at, self.galley, self.fg);
        let Some((media, icons, animated)) = self.custom else {
            return;
        };
        let animate = animated && crate::ui::power::effective(ui.ctx()).emoji_chat;
        for (id, slot) in icons {
            let r = slot.translate(at.to_vec2());
            if ui.is_rect_visible(r) && p.clip_rect().contains(r.center()) {
                ui.ctx()
                    .data_mut(|d| d.get_temp_mut_or_default::<Vec<i64>>(documents()).push(id));
                media.paint_inline_preview(ui, id, r, animate, self.fg);
            }
        }
    }
}

pub(in crate::ui) fn row(
    ui: &egui::Ui,
    app: &RAyugramApp,
    filter: &ChatFilter,
    at: Pos2,
    right: f32,
    fg: Color32,
) {
    let grammers_tl_types::enums::TextWithEntities::Entities(t) = &filter.title;
    if right <= at.x {
        return;
    }
    let mut job = LayoutJob::simple_singleline(app.display_text(&t.text).into(), semibold(13.), fg);
    job.wrap.max_width = right - at.x;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let title = Title::new(ui, Some((app, filter)), job);
    let pos = at - egui::vec2(0., title.galley.size().y * 0.5);
    title.paint(ui, ui.painter(), pos);
}

#[test]
fn folder_emojis_use_utf16_offsets_and_respect_masking_and_static_flags() {
    use grammers_tl_types::types as t;
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let mut filter = ChatFilter::default_filter();
    filter.id = 19;
    filter.title_noanimate = true;
    filter.title = t::TextWithEntities {
        text: "😊 ⭐".into(),
        entities: vec![
            t::MessageEntityCustomEmoji {
                offset: 3,
                length: 1,
                document_id: 47,
            }
            .into(),
        ],
    }
    .into();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let job = || LayoutJob::simple_singleline("😊 ⭐".into(), semibold(13.), Color32::WHITE);
        let title = Title::new(ui, Some((&app, &filter)), job());
        let (_, icons, animate) = title.custom.as_ref().unwrap();
        assert!(!animate);
        assert_eq!(icons.len(), 1);
        assert_eq!(icons[0].0, 47);
        assert!(icons[0].1.center().x > 10.);
        title.paint(ui, ui.painter(), egui::pos2(20., 20.));
        assert_eq!(take_visible(ui.ctx()), [47]);
        app.ayu.streamer_mode = true;
        row(
            ui,
            &app,
            &filter,
            egui::pos2(20., 36.),
            300.,
            Color32::WHITE,
        );
        assert!(take_visible(ui.ctx()).is_empty());
    });
    out.textures_delta.clear();
}
