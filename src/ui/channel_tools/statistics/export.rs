//! A small OOXML writer for the overview and unzoomed statistics graphs.
//! No formulas or external links. All Telegram strings are inline strings.
use super::*;
use anyhow::{Result, ensure};
use std::{
    fmt::Write as _,
    io::{Cursor, Write},
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
};
use zip::{ZipWriter, write::SimpleFileOptions};

#[derive(Default)]
pub(in crate::ui::channel_tools) struct State {
    saving: Option<Receiver<Result<Option<PathBuf>>>>,
    toast: Option<(Instant, PathBuf)>,
}

pub(super) enum Report {
    Post(Box<Post>),
    Peer(Box<Overview>),
}

fn suggested(name: &str, subject: Subject, id: i32) -> String {
    let title = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let file = title
        .chars()
        .filter(|&ch| !ch.is_control() && !r#"\/:*?"<>|"#.contains(ch))
        .take(48)
        .collect::<String>();
    let suffix = match subject {
        Subject::Channel(_) => String::new(),
        Subject::Story => format!("_story_{id}"),
        Subject::Message => format!("_{id}"),
    };
    format!("{}{suffix}_{}.xlsx", file.trim(), Local::now().date_naive())
}

impl State {
    pub(super) fn save(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        subject: Subject,
        id: i32,
        post: Report,
    ) {
        if self.saving.is_some() {
            return;
        }
        let file = suggested(name, subject, id);
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.saving = Some(rx);
        self.toast = None;
        let _ = std::thread::Builder::new()
            .name("statistics-export".into())
            .spawn(move || {
                let save = || -> Result<Option<PathBuf>> {
                    let Some(path) = rfd::FileDialog::new()
                        .set_title(tr("lng_stats_export", "Экспортировать в файл"))
                        .add_filter("Spreadsheets", &["xlsx"])
                        .set_file_name(file)
                        .save_file()
                    else {
                        return Ok(None);
                    };
                    let bytes = workbook(&post)?;
                    std::fs::write(&path, bytes)?;
                    Ok(Some(path))
                };
                let _ = tx.send(save());
                ctx.request_repaint();
            });
    }
    pub(in crate::ui::channel_tools) fn tick(&mut self, root: &egui::Ui) -> Option<String> {
        let error = || tr("lng_stats_export_error", "Не удалось сохранить статистику.").to_string();
        if let Some(rx) = &self.saving {
            match rx.try_recv() {
                Ok(Ok(path)) => {
                    self.saving = None;
                    self.toast = path.map(|p| (Instant::now(), p));
                }
                Err(TryRecvError::Empty) => {
                    root.ctx().request_repaint_after(Duration::from_millis(500));
                }
                _ => {
                    self.saving = None;
                    return Some(error());
                }
            }
        }
        let (start, path) = self.toast.as_ref()?;
        let duration = Duration::from_secs(3);
        let elapsed = start.elapsed();
        if elapsed >= duration {
            self.toast = None;
            return None;
        }
        root.ctx().request_repaint_after(duration - elapsed);
        let file = path.file_name()?.to_string_lossy();
        let text =
            tr("lng_stats_export_done", "Статистика сохранена в {file}.").replace("{file}", &file);
        let clicked = egui::Area::new(egui::Id::unique("statistics-saved"))
            .anchor(Align2::CENTER_CENTER, vec2(0., 12.))
            .order(egui::Order::Foreground)
            .show(root.ctx(), |ui| {
                let output = egui::Frame::new()
                    .fill(color("toastBg"))
                    .corner_radius(6.)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_max_width(320.);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(text).size(13.).color(color("toastFg")),
                            )
                            .sense(Sense::click()),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    });
                output.inner
            })
            .inner;
        if clicked {
            #[cfg(windows)]
            let result = crate::storage::downloads::opener::reveal_file(path);
            #[cfg(not(windows))]
            let result = std::process::Command::new("xdg-open")
                .arg(path.parent()?)
                .spawn();
            self.toast = None;
            if let Err(e) = result {
                return Some(e.to_string());
            }
        }
        None
    }
}

const XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const MIME: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";
const STYLES: &str = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font></fonts>
<fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills>
<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>
<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>
<cellXfs count="5">
<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>
<xf numFmtId="14" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>
<xf numFmtId="22" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>
<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/>
<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1" applyAlignment="1"><alignment horizontal="right"/></xf>
</cellXfs>
<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>
</styleSheet>"#;

fn escaped(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(ch),
            '\u{fffe}' | '\u{ffff}' | '\0'..='\x1f' => {}
            _ => out.push(ch),
        }
    }
    out
}
fn column(mut n: usize) -> String {
    let mut name = String::new();
    while n > 0 {
        n -= 1;
        name.insert(0, (b'A' + (n % 26) as u8) as char);
        n /= 26;
    }
    name
}
fn unique_title(raw: &str, names: &[String]) -> String {
    let mut clean = raw
        .chars()
        .filter(|&ch| !ch.is_control() && !":\\/?*[]".contains(ch))
        .collect::<String>();
    clean = clean.trim().trim_matches('\'').to_string();
    if clean.is_empty() {
        clean = format!("Sheet{}", names.len() + 1);
    }
    let mut suffix = String::new();
    for i in 2.. {
        let mut room = 31 - suffix.len();
        let title = clean
            .chars()
            .take_while(|ch| {
                if ch.len_utf16() <= room {
                    room -= ch.len_utf16();
                    true
                } else {
                    false
                }
            })
            .collect::<String>();
        let result = format!("{}{}", title.trim_end().trim_end_matches('\''), suffix);
        if !names
            .iter()
            .any(|s| s.to_lowercase() == result.to_lowercase())
        {
            return result;
        }
        suffix = format!(" ({i})");
    }
    unreachable!()
}

struct Table {
    data: String,
    widths: Vec<usize>,
    row: usize,
}
impl Table {
    fn new() -> Self {
        Self {
            data: String::new(),
            widths: Vec::new(),
            row: 0,
        }
    }
    fn next(&mut self) {
        if self.row > 0 {
            self.data.push_str("</row>");
        }
        self.row += 1;
        let _ = write!(self.data, r#"<row r="{}">"#, self.row);
    }
    fn put(&mut self, col: usize, value: impl std::fmt::Display, style: usize, text: bool) {
        let value = value.to_string();
        let width = match style {
            1 => 12,
            2 => 18,
            3 | 4 => value.encode_utf16().count() + 3,
            _ => value.encode_utf16().count() + 2,
        };
        if self.widths.len() < col {
            self.widths.resize(col, 8);
        }
        self.widths[col - 1] = self.widths[col - 1].max(width.min(48));
        let _ = write!(
            self.data,
            r#"<c r="{}{}" s="{style}""#,
            column(col),
            self.row
        );
        if text {
            let _ = write!(
                self.data,
                r#" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                escaped(&value)
            );
        } else {
            let _ = write!(self.data, "><v>{value}</v></c>");
        }
    }
    fn xml(mut self) -> String {
        self.data.push_str("</row>");
        let mut s = format!(
            r#"{XML}<worksheet xmlns="{MAIN}"><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><cols>"#
        );
        for (i, width) in self.widths.into_iter().enumerate() {
            let col = i + 1;
            let _ = write!(
                s,
                r#"<col min="{col}" max="{col}" width="{width}" customWidth="1"/>"#
            );
        }
        s.push_str("</cols><sheetData>");
        s.push_str(&self.data);
        s.push_str("</sheetData></worksheet>");
        s
    }
}

fn overview(data: &Post) -> String {
    let mut table = Table::new();
    table.next();
    table.put(2, "Value", 4, true);
    table.put(3, "Previous", 3, true);
    for (label, value) in fields(data) {
        table.next();
        table.put(1, label, 0, true);
        if value >= 0 {
            table.put(2, value, 0, false);
        }
    }
    table.xml()
}

fn chart_data(data: &Chart) -> Result<String> {
    ensure!(
        data.x.len() < 1_048_576 && data.lines.len() < 16_384,
        "Превышен размер листа Excel"
    );
    let hours = data.x[0] < 86_400_000;
    let style = if data.step() >= 86_400_000 { 1 } else { 2 };
    let mut table = Table::new();
    table.next();
    table.put(1, if hours { "Hour" } else { "Date" }, 4, true);
    for (i, line) in data.lines.iter().enumerate() {
        table.put(i + 2, &line.label, 4, true);
    }
    for (row, &x) in data.x.iter().enumerate() {
        table.next();
        if hours {
            table.put(1, x, 0, false);
        } else {
            table.put(
                1,
                format!("{:.10}", 25569. + x as f64 / 86_400_000.),
                style,
                false,
            );
        }
        for (i, line) in data.lines.iter().enumerate() {
            table.put(i + 2, line.y[row], 0, false);
        }
    }
    Ok(table.xml())
}

fn peer_overview(d: &Overview) -> String {
    let mut table = Table::new();
    table.next();
    table.put(2, "Value", 4, true);
    table.put(3, "Previous", 3, true);
    // statistics_sheets.cpp orders the values by post and story. The screen
    // instead pairs them side by side and may elide the zero reactions row.
    let order: &[usize] = if d.broadcast {
        &[0, 2, 4, 6, 3, 5, 7, 1]
    } else {
        &[0, 1, 2, 3]
    };
    for &i in order {
        let Some(v) = d.values.get(i) else { continue };
        table.next();
        table.put(1, super::overview::field(d.broadcast || i == 0, i), 0, true);
        if v.current.is_finite() {
            table.put(2, v.current, 0, false);
        }
        if !(d.broadcast && i == 1) && v.previous.is_finite() {
            table.put(3, v.previous, 0, false);
        }
    }
    table.xml()
}

fn workbook(report: &Report) -> Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut write = |file: &str, s: &str| -> Result<()> {
        zip.start_file(
            file,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
        )?;
        zip.write_all(s.as_bytes())?;
        Ok(())
    };
    let mut book = format!(r#"{XML}<workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets>"#);
    let mut rels = format!(
        r#"{XML}<Relationships xmlns="{PKG}"><Relationship Id="styles" Type="{REL}/styles" Target="styles.xml"/>"#
    );
    let mut types = format!(
        r#"{XML}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{MIME}.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="{MIME}.styles+xml"/>"#
    );
    let mut names = Vec::new();
    let mut sheet = |name: &str, content: String| -> Result<()> {
        let name = unique_title(name, &names);
        let i = names.len() + 1;
        write!(
            book,
            r#"<sheet name="{}" sheetId="{i}" r:id="rId{i}"/>"#,
            escaped(&name)
        )?;
        names.push(name);
        write!(
            rels,
            r#"<Relationship Id="rId{i}" Type="{REL}/worksheet" Target="worksheets/sheet{i}.xml"/>"#
        )?;
        write!(
            types,
            r#"<Override PartName="/xl/worksheets/sheet{i}.xml" ContentType="{MIME}.worksheet+xml"/>"#
        )?;
        write(&format!("xl/worksheets/sheet{i}.xml"), &content)
    };
    let heading = tr("lng_stats_overview_title", "Общая");
    match report {
        Report::Post(data) => {
            sheet(heading, overview(data))?;
            for kind in [Kind::Activity, Kind::Reactions, Kind::Votes] {
                if let Some((_, data)) = data.charts.iter().find(|(t, _)| *t == kind) {
                    sheet(title(kind), chart_data(data)?)?;
                }
            }
        }
        Report::Peer(d) => {
            sheet(heading, peer_overview(d))?;
            for (kind, data) in &d.charts {
                sheet(title(*kind), chart_data(data)?)?;
            }
        }
    }
    write("[Content_Types].xml", &(types + "</Types>"))?;
    write(
        "_rels/.rels",
        &format!(
            r#"{XML}<Relationships xmlns="{PKG}"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
        ),
    )?;
    write("xl/workbook.xml", &(book + "</sheets></workbook>"))?;
    write("xl/_rels/workbook.xml.rels", &(rels + "</Relationships>"))?;
    write("xl/styles.xml", &format!("{XML}{STYLES}"))?;
    Ok(zip.finish()?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    #[test]
    fn spreadsheet_has_previous_counts_even_when_reaction_row_is_hidden() {
        use crate::telegram::channel_tools::statistics::overview::ValuePair;
        let values = (0..8)
            .map(|i| ValuePair {
                current: i as f64,
                previous: (i + 10) as f64,
            })
            .collect();
        let d = Overview {
            broadcast: true,
            values,
            ..Default::default()
        };
        let xml = peer_overview(&d);
        assert!(xml.contains(r#"<c r="C5" s="0"><v>16</v></c>"#));
        assert!(xml.contains(r#"<c r="B9" s="0"><v>1</v></c>"#));
        assert!(!xml.contains(r#"r="C9""#));
        assert!(!suggested("News", Subject::Channel(true), 0).starts_with("News_0_"));
        assert!(suggested("News", Subject::Story, 4).starts_with("News_story_4_"));
    }

    #[test]
    fn xlsx_escapes_labels_and_retains_original_graph_values() {
        let raw = r#"{"columns":[["x",86400000,172800000],["y",9,12]],"names":{"y":"=A1<&\""}} "#;
        let post = Post {
            thumbnail: None,
            views: 17,
            reactions: 2,
            forwards: 4,
            public: Shares {
                total: 1,
                ..Default::default()
            },
            charts: vec![(Kind::Activity, Arc::new(Chart::parse(raw, None).unwrap()))],
        };
        let bytes = workbook(&Report::Post(Box::new(post))).unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        assert_eq!(zip.len(), 7);
        let mut read = |name: &str| {
            let mut out = String::new();
            zip.by_name(name).unwrap().read_to_string(&mut out).unwrap();
            out
        };
        let first = read("xl/worksheets/sheet1.xml");
        assert!(first.contains(r#"<c r="B5" s="0"><v>3</v></c>"#));
        let second = read("xl/worksheets/sheet2.xml");
        assert!(second.contains("=A1&lt;&amp;&quot;"));
        assert!(second.contains(r#"<c r="A2" s="1"><v>25570."#));
        assert!(second.contains("<v>12</v>"));
        assert!(!second.contains("<f>"));
        assert_eq!(column(27), "AA");
        assert_eq!(column(16_384), "XFD");
        assert_eq!(unique_title("Sheet:1", &["Sheet1".into()]), "Sheet1 (2)");
        assert!(!suggested("../A:B  C", Subject::Message, 4).contains(['/', ':']));
    }
}
