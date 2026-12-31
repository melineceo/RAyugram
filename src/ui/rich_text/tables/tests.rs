use super::*;
use crate::text::tables::{Align, Cell};
use crate::ui::fragment;
fn fixture() -> (TextWithEntities, Table) {
    let mut text = TextWithEntities::plain("🎨 Проектирование");
    let len = |s: &str| s.encode_utf16().count();
    text.entities.push(Entity::new(
        EntityKind::Heading(2),
        Utf16Range::new(0, len(&text.text)),
    ));
    let mut table = Table {
        bordered: true,
        ..Default::default()
    };
    for (i, line) in [
        ["Скилл", "Назначение"],
        [
            "frontend-design",
            "Создание выразительных интерфейсов, композиция, типографика, визуальный стиль",
        ],
        [
            "gemini-frontend-design",
            "Проектирование сайтов и веб-приложений, первый экран, структура страниц",
        ],
        [
            "m3-expressive",
            "Разработка в стиле Google Material 3 Expressive",
        ],
    ]
    .iter()
    .enumerate()
    {
        text.text.push('\n');
        if i == 0 {
            table.range.offset = len(&text.text);
        }
        let mut row = Vec::new();
        for (n, s) in line.iter().enumerate() {
            if n > 0 {
                text.text.push('\t');
            }
            let range = Utf16Range::new(len(&text.text), len(s));
            text.text.push_str(s);
            let kind = if i == 0 {
                EntityKind::Bold
            } else if n == 0 {
                EntityKind::Code
            } else {
                EntityKind::Url
            };
            text.entities.push(Entity::new(kind, range));
            row.push(Cell {
                range,
                header: i == 0,
                colspan: 1,
                rowspan: 1,
                ..Default::default()
            });
        }
        table.rows.push(row);
    }
    created_end(&mut text, &mut table);
    (text, table)
}
fn created_end(text: &mut TextWithEntities, table: &mut Table) {
    table.range.length = text.text.encode_utf16().count() - table.range.offset;
    text.text.push('\n');
    let start = text.text.encode_utf16().count();
    text.text.push_str("Следующий");
    text.entities.push(Entity::new(
        EntityKind::Heading(2),
        Utf16Range::new(start, 9),
    ));
}
fn lay(
    ui: &egui::Ui,
    app: &crate::app::RAyugramApp,
    text: &TextWithEntities,
    table: &Table,
    width: f32,
) -> blocks::MessageText {
    let mut result = blocks::layout(
        ui,
        (1, 2, 3),
        text,
        &TextColors::incoming(),
        width,
        false,
        13.,
        &app.emoji_panel.media,
    );
    assert!(arrange(
        ui,
        (1, 2, 3),
        &mut result,
        text,
        std::slice::from_ref(table),
        width,
        13.,
        false
    ));
    result
}
fn run(test: impl Fn(&egui::Ui, &crate::app::RAyugramApp)) {
    let ctx = egui::Context::default();
    let app = crate::app::RAyugramApp::isolated(&ctx);
    let mut out = ctx.run_ui(Default::default(), |ui| test(ui, &app));
    out.textures_delta.clear();
}
#[test]
fn heading_table_and_column_widths_at_100_percent() {
    run(|ui, app| {
        let (text, src) = fixture();
        let g = lay(ui, app, &text, &src, 408.);
        let t = &g.tables[0];
        let c = &t.grid.cells;
        assert_eq!(g.galley.text(), text.text);
        assert_eq!(g.galley.size().x, 408.);
        assert_eq!(t.visible.top(), 39.);
        assert_eq!(c[0].outer.height(), 36.);
        assert_eq!(c[0].content, pos2(7., 9.));
        assert!((c[1].content.x - 196.).abs() <= 2., "{:?}", c[1].content);
        assert_eq!(c[2].outer.height(), 70.);
        assert_eq!(c[4].outer.height(), 70.);
        assert_eq!(c[6].outer.height(), 52.);
        let first_line: String = c[5].galley.rows[0].glyphs.iter().map(|g| g.chr).collect();
        assert_eq!(first_line, "Проектирование сайтов и веб-");
        assert_eq!(g.rows.last().unwrap().pos.y, t.visible.bottom() + 10.);
        assert_eq!(
            g.rows
                .iter()
                .map(|r| r.glyphs.len() + usize::from(r.ends_with_newline))
                .sum::<usize>(),
            text.text.chars().count()
        );
    });
}
#[test]
fn second_column_hit_partial_selection_and_crossing_a_cell() {
    run(|ui, app| {
        let (text, src) = fixture();
        let g = lay(ui, app, &text, &src, 408.);
        let grid = &g.tables[0];
        let at = |n: usize| grid.grid.cells[n].content.to_vec2() + grid.shift() + vec2(2., 8.);
        assert_eq!(
            context::offset_at(&g, at(3)),
            Some(src.rows[1][1].range.offset)
        );
        assert_eq!(
            context::offset_at(&g, at(6)),
            Some(src.rows[3][0].range.offset)
        );
        let first = cursor(&g.tables, &g, at(3));
        let within = cursor(&g.tables, &g, at(3) + vec2(63., 0.));
        let next = cursor(&g.tables, &g, at(5));
        let selection =
            |end| fragment::range(&text.text, expand(&g.tables, CCursorRange::two(first, end)));
        assert_eq!(selection(next), src.range);
        let range = selection(within);
        assert!(src.rows[1][1].range.contains_range(range) && !range.is_empty());
        assert_eq!(range.offset, src.rows[1][1].range.offset);
        assert_eq!(text.slice(range).unwrap().text.chars().next(), Some('С'));
    });
}
#[test]
fn narrow_table_uses_horizontal_scroll_and_does_not_split_unrelated_tabs() {
    run(|ui, app| {
        let (text, mut src) = fixture();
        src.compact = true;
        src.rows[0][0].horizontal = Align::End;
        let g = lay(ui, app, &text, &src, 148.);
        let grid = &g.tables[0];
        assert_eq!(grid.visible.width(), 148.);
        assert!(grid.overflow() > 0.);
        assert_eq!(grid.grid.cells[0].outer.height(), 28.);
        ui.data_mut(|d| d.insert_temp(grid.id, grid.overflow()));
        let scrolled = lay(ui, app, &text, &src, 148.);
        assert_eq!(scrolled.tables[0].scroll, grid.overflow());
        let row = g
            .rows
            .iter()
            .position(|r| r.pos.y >= grid.visible.top())
            .unwrap();
        assert!((scrolled.rows[row].pos.x - (g.rows[row].pos.x - grid.overflow())).abs() < 0.01);
        let mut plain = blocks::layout(
            ui,
            (1, 2, 3),
            &text,
            &TextColors::incoming(),
            148.,
            false,
            13.,
            &app.emoji_panel.media,
        );
        src.rows[1][1].range.offset += 1;
        assert!(!arrange(
            ui,
            (1, 2, 3),
            &mut plain,
            &text,
            &[src],
            148.,
            13.,
            false
        ));
        assert!(plain.tables.is_empty());
    });
}

#[test]
fn pointer_press_and_release_across_cells_selects_the_table_and_right_press_preserves_it() {
    let (text, table) = fixture();
    let ctx = egui::Context::default();
    let app = crate::app::RAyugramApp::isolated(&ctx);
    let key = (1, 2, 3);
    let mut points = Vec::new();
    let mut frame = |events| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
                events,
                ..Default::default()
            },
            |ui| {
                let g = lay(ui, &app, &text, &table, 408.);
                let grid = &g.tables[0];
                let origin = ui.cursor().min;
                points = [3, 5]
                    .map(|n| {
                        origin + grid.grid.cells[n].content.to_vec2() + grid.shift() + vec2(14., 9.)
                    })
                    .to_vec();
                let _ = super::super::show_with_emoji(
                    ui,
                    key,
                    Id::unique("table-test"),
                    &text,
                    g,
                    &mut false,
                    &TextColors::incoming(),
                    true,
                    false,
                    &app.emoji_panel.media,
                    |_| {},
                );
            },
        );
        out.textures_delta.clear();
        points.clone()
    };
    let points = frame(vec![]);
    let press = |pos, button, pressed| egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Default::default(),
    };
    use egui::PointerButton::{Primary, Secondary};
    frame(vec![
        egui::Event::PointerMoved(points[0]),
        press(points[0], Primary, true),
    ]);
    frame(vec![
        egui::Event::PointerMoved(points[1]),
        press(points[1], Primary, false),
    ]);
    for button in [None, Some(true), Some(false)] {
        if let Some(pressed) = button {
            frame(vec![press(points[1], Secondary, pressed)]);
        }
        let sel = fragment::current(&ctx, key)
            .unwrap_or_else(|| panic!("selection lost at {button:?}, {points:?}"));
        assert!(sel.over);
        assert_eq!(sel.body, text.slice(table.range).unwrap());
    }
}

#[test]
fn whole_grid_uses_only_one_overlay_but_adjacent_text_stays_selected() {
    run(|ui, app| {
        let (text, src) = fixture();
        let g = lay(ui, app, &text, &src, 408.);
        let range = g.tables[0].chars.clone();
        let runs = |start, end| {
            let mut spans = Vec::new();
            let r = CCursorRange::two(CCursor::new(start), CCursor::new(end));
            text_runs(&g.tables, r, |s| {
                let [a, b] = s.sorted_cursors();
                spans.push(a.index.0..b.index.0);
            });
            spans
        };
        assert!(runs(range.start, range.end).is_empty());
        let len = text.text.chars().count();
        assert_eq!(runs(0, len), [0..range.start, range.end..len]);
        assert_eq!(
            runs(range.start + 2, range.start + 4),
            vec![range.start + 2..range.start + 4]
        );
    });
}
