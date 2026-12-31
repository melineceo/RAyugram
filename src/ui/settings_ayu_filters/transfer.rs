//! AyuGram FilterUtils backup v2. Parse into a proposed change first. Neither
//! opening the import dialog nor downloading a file modifies the rule store.
use super::*;
use serde::{Deserialize, Serialize};
use std::{sync::mpsc, time::Duration};
use uuid::Uuid;

const INVALID: &str = "Невозможно импортировать фильтры.";
const FETCH: &str = "Не удалось загрузить фильтры.";
const PUBLISH: &str = "Не удалось опубликовать фильтры.";
const MAX_BYTES: usize = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    id: String,
    text: String,
    dialog_id: Option<i64>,
    #[serde(default)]
    case_insensitive: bool,
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    reversed: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Exception {
    filter_id: String,
    dialog_id: i64,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Backup {
    version: u32,
    filters: Vec<Entry>,
    exclusions: Vec<Exception>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    remove_filters_by_id: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    remove_exclusions: Vec<Exception>,
    peers: BTreeMap<String, String>,
}
fn export(rules: &[Rule], chats: impl Iterator<Item = (i64, String)>) -> Result<String, String> {
    let mut data = Backup {
        version: 2,
        ..Default::default()
    };
    let peers = chats.collect::<BTreeMap<_, _>>();
    for r in rules {
        let id = Uuid::from_slice(&r.id)
            .map_err(|_| "Не удалось экспортировать фильтры.")?
            .to_string();
        data.filters.push(Entry {
            id: id.clone(),
            text: r.text.clone(),
            dialog_id: r.dialog,
            case_insensitive: r.insensitive,
            enabled: r.enabled,
            reversed: r.reversed,
        });
        for did in &r.excluded {
            data.exclusions.push(Exception {
                filter_id: id.clone(),
                dialog_id: *did,
            });
        }
        if let Some(did) = r.dialog
            && let Some(name) = peers.get(&did)
            && !name.is_empty()
        {
            data.peers.insert(did.to_string(), name.clone());
        }
    }
    serde_json::to_string_pretty(&data).map_err(|e| e.to_string())
}
pub(super) struct Plan {
    pub summary: String,
    pub change: Change,
}
fn decode(id: &str) -> Result<Vec<u8>, String> {
    Uuid::parse_str(id)
        .map(|id| id.as_bytes().to_vec())
        .map_err(|_| INVALID.to_owned())
}
fn prepare(input: &str, rules: &[Rule]) -> Result<Plan, String> {
    if input.len() > MAX_BYTES {
        return Err(INVALID.into());
    }
    let data: Backup = serde_json::from_str(input).map_err(|_| INVALID)?;
    if data.version > 2 {
        return Err(INVALID.into());
    }
    let mut map = rules
        .iter()
        .cloned()
        .map(|r| (r.id.clone(), r))
        .collect::<BTreeMap<_, _>>();
    let mut counts = [0usize; 5];
    for entry in data.filters {
        let id = decode(&entry.id)?;
        let mut r = Rule {
            id: id.clone(),
            text: entry.text,
            dialog: entry.dialog_id,
            insensitive: entry.case_insensitive,
            enabled: entry.enabled,
            reversed: entry.reversed,
            ..Default::default()
        };
        if r.text.is_empty() {
            return Err(INVALID.into());
        }
        if let Some(old) = map.get(&id) {
            r.excluded.clone_from(&old.excluded);
            if old == &r {
                continue;
            }
            counts[2] += 1;
        } else {
            counts[0] += 1;
        }
        crate::ayu::filters::validate(&r)?;
        map.insert(id, r);
    }
    for ex in data.exclusions {
        let rule = map.get_mut(&decode(&ex.filter_id)?).ok_or(INVALID)?;
        if rule.excluded.insert(ex.dialog_id) {
            counts[3] += 1;
        }
    }
    for ex in data.remove_exclusions {
        if let Some(rule) = map.get_mut(&decode(&ex.filter_id)?)
            && rule.excluded.remove(&ex.dialog_id)
        {
            counts[4] += 1;
        }
    }
    for id in data.remove_filters_by_id {
        if map.remove(&decode(&id)?).is_some() {
            counts[1] += 1;
        }
    }
    if counts.iter().all(|n| *n == 0) {
        return Err("Фильтры совпадают с текущими.".into());
    }
    let forms = [
        ["новый фильтр", "новых фильтра", "новых фильтров"],
        [
            "удалённый фильтр",
            "удалённых фильтра",
            "удалённых фильтров",
        ],
        [
            "обновлённый фильтр",
            "обновлённых фильтра",
            "обновлённых фильтров",
        ],
        ["новое исключение", "новых исключения", "новых исключений"],
        [
            "удалённое исключение",
            "удалённых исключения",
            "удалённых исключений",
        ],
    ];
    let summary = counts
        .into_iter()
        .zip(forms)
        .filter(|(n, _)| *n > 0)
        .map(|(n, words)| {
            let i = match (n % 10, n % 100) {
                (_, 11..=14) => 2,
                (1, _) => 0,
                (2..=4, _) => 1,
                _ => 2,
            };
            format!("• {n} {}", words[i])
        })
        .collect::<Vec<_>>()
        .join("\n");
    let mut after = rules
        .iter()
        .filter_map(|r| map.remove(&r.id))
        .collect::<Vec<_>>();
    after.extend(map.into_values());
    Ok(Plan {
        summary,
        change: Change::Replace {
            before: rules.to_vec(),
            after,
        },
    })
}

#[cfg(test)]
fn clipboard() -> Result<String, String> {
    // Isolated UI tests must not depend on the user's current clipboard.
    Ok(String::new())
}

#[cfg(not(test))]
fn clipboard() -> Result<String, String> {
    arboard::Clipboard::new()
        .and_then(|mut c| c.get_text())
        .map_err(|_| INVALID.into())
}
async fn request(import: bool, text: String) -> Result<String, String> {
    let failure = if import { FETCH } else { PUBLISH };
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| failure)?;
    if import {
        let url = reqwest::Url::parse(text.trim()).map_err(|_| FETCH)?;
        if !matches!(url.scheme(), "https" | "http")
            || url.password().is_some()
            || !url.username().is_empty()
        {
            return Err(FETCH.into());
        }
        let mut response = client.get(url).send().await.map_err(|_| FETCH)?;
        if !response.status().is_success() {
            return Err(FETCH.into());
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| FETCH)? {
            if chunk.len() > MAX_BYTES - body.len() {
                return Err(INVALID.into());
            }
            body.extend_from_slice(&chunk);
        }
        String::from_utf8(body).map_err(|_| INVALID.into())
    } else {
        let response = client
            .post("https://dpaste.com/api/v2/")
            .form(&[
                ("content", text.as_str()),
                ("syntax", "json"),
                ("title", "AyuGram Filters"),
            ])
            .send()
            .await
            .map_err(|_| PUBLISH)?;
        let location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .ok_or(PUBLISH)?;
        if !response.status().is_success() || !location.starts_with("https://dpaste.com/") {
            return Err(PUBLISH.into());
        }
        Ok(format!("{location}.txt"))
    }
}

pub(super) struct Transfer {
    import: bool,
    url: bool,
    field: String,
    waiting: Option<mpsc::Receiver<Result<String, String>>>,
}
impl Transfer {
    pub fn new(import: bool) -> Self {
        let field = if import {
            clipboard()
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| s.starts_with("http") && s.len() <= 4096)
                .unwrap_or_default()
        } else {
            String::new()
        };
        Self {
            import,
            url: !field.is_empty(),
            field,
            waiting: None,
        }
    }
    pub fn show(&mut self, ui: &mut egui::Ui, app: &RAyugramApp, state: &mut State) {
        let import = self.import;
        let title = if import {
            "Импорт"
        } else {
            "Экспорт"
        };
        let bar = heading(ui, title);
        let close = Rect::from_center_size(bar.right_center() - vec2(24., 0.), Vec2::splat(40.));
        let response = ui.interact(close, ui.scope_id().with("close"), Sense::click());
        let texture = source_texture(
            ui,
            include_bytes!(
                "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/info/info_close.png"
            ),
        );
        crate::ui::paint_icon(
            ui.painter(),
            &texture,
            Rect::from_center_size(close.center(), Vec2::splat(32.)),
            color(if response.hovered() {
                "boxTitleCloseFgOver"
            } else {
                "boxTitleCloseFg"
            }),
        );
        if response.clicked() {
            ui.close();
            return;
        }
        if self.waiting.is_some() {
            ui.disable();
        }
        for (url, label) in [
            (
                false,
                if import {
                    "Вставить из буфера"
                } else {
                    "Копировать в буфер"
                },
            ),
            (
                true,
                if import {
                    "Импортировать по ссылке"
                } else {
                    "Опубликовать на dpaste.com"
                },
            ),
        ] {
            let (r, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
            if response.clicked() {
                self.url = url;
                state.error = None;
            }
            let center = r.left_center() + vec2(33., 0.);
            let fg = color(if self.url == url {
                "windowBgActive"
            } else {
                "windowSubTextFg"
            });
            if response.hovered() {
                ui.painter()
                    .circle_filled(center, 16., color("windowBgOver"));
            }
            ui.painter()
                .circle_stroke(center, 9., egui::Stroke::new(2., fg));
            if self.url == url {
                ui.painter().circle_filled(center, 5., fg);
            }
            ui.painter().text(
                r.left_center() + vec2(59., 0.),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(14.),
                color("windowFg"),
            );
        }
        if self.url && import {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 88.), Sense::hover());
            let field = r.shrink2(vec2(22., 25.));
            let edit = ui.place(
                field,
                egui::TextEdit::singleline(&mut self.field)
                    .hint_text("URL")
                    .frame(egui::Frame::NONE)
                    .align(Align2::LEFT_CENTER),
            );
            ui.painter().hline(
                field.x_range(),
                field.bottom(),
                egui::Stroke::new(
                    1.,
                    color(if edit.has_focus() {
                        "windowBgActive"
                    } else {
                        "windowSubTextFg"
                    }),
                ),
            );
        }
        ui.add_space(11.);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::hover());
        let button = r.shrink2(vec2(22., 0.));
        let submit = ui
            .interact(button, ui.scope_id().with("submit"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(
            button,
            4.,
            color(if submit.hovered() {
                "activeButtonBgOver"
            } else {
                "activeButtonBg"
            }),
        );
        ui.painter().text(
            button.center(),
            Align2::CENTER_CENTER,
            title,
            semibold(13.),
            color("activeButtonFg"),
        );
        ui.add_space(22.);
        let result = if let Some(receiver) = &self.waiting {
            match receiver.try_recv() {
                Ok(data) => {
                    self.waiting = None;
                    data
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                    return;
                }
                Err(_) => {
                    self.waiting = None;
                    Err(if import { FETCH.into() } else { PUBLISH.into() })
                }
            }
        } else if submit.clicked() {
            state.error = None;
            let result = if import {
                if self.url {
                    Ok(self.field.clone())
                } else {
                    clipboard()
                }
            } else {
                export(
                    &app.ayu_filters.rules,
                    app.chats
                        .iter()
                        .chain(&app.archived_chats)
                        .filter_map(|c| c.username.clone().map(|name| (ayu_id(c.id), name))),
                )
            };
            if self.url
                && let Ok(data) = result
            {
                let (tx, rx) = mpsc::channel();
                self.waiting = Some(rx);
                std::thread::spawn(move || {
                    let res = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|e| e.to_string())
                        .and_then(|rt| rt.block_on(request(import, data)));
                    let _ = tx.send(res);
                });
                ui.ctx().request_repaint();
                return;
            }
            result
        } else {
            return;
        };
        match result {
            Ok(data) if import => match prepare(&data, &app.ayu_filters.rules) {
                Ok(plan) => state.layer = Some(Layer::Import(plan)),
                Err(e) => state.error = Some(e),
            },
            Ok(data) => {
                ui.ctx().copy_text(data);
                ui.close();
            }
            Err(e) => state.error = Some(e),
        }
    }
}

#[test]
fn backup_merges_rules_and_exceptions_without_erasing_unrelated_filters() {
    let first = Rule {
        id: Uuid::new_v4().as_bytes().to_vec(),
        text: "test".into(),
        insensitive: true,
        excluded: [-5].into(),
        ..Default::default()
    };
    let second = Rule {
        id: Uuid::new_v4().as_bytes().to_vec(),
        text: "other".into(),
        dialog: Some(-7),
        ..Default::default()
    };
    let text = export(std::slice::from_ref(&first), std::iter::empty()).unwrap();
    let plan = prepare(&text, std::slice::from_ref(&second)).unwrap();
    let Change::Replace { before, after } = plan.change else {
        panic!()
    };
    assert_eq!(before, vec![second.clone()]);
    assert_eq!(after, vec![second, first]);
    assert!(prepare(&text, &after).is_err());
    assert!(prepare(r#"{"version":3}"#, &after).is_err());
    assert!(prepare(r#"{"filters":[{"id":"bad","text":"bad"}]}"#, &after).is_err());
    let id = Uuid::from_slice(&after[1].id).unwrap().to_string();
    let remove =
        serde_json::json!({"version":2,"removeExclusions":[{"filterId":id,"dialogId":-5}]});
    let Change::Replace { after, .. } = prepare(&remove.to_string(), &after).unwrap().change else {
        panic!()
    };
    assert!(after[1].excluded.is_empty());
}
