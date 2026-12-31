//! The time label and the service text have the same 350 ms tooltip.
//! An entry id belongs to a local history element, not to a Telegram
//! message. In particular it must never be used to open or report a post.
use super::*;
use std::sync::atomic::{AtomicI64, Ordering};

// data_msg_id.h, Data::Session::nextNonHistoryEntryId
const WELCOME_MAX: i64 = (1_i64 << 56) + (3_i64 << 32);
static LAST_ITEM: AtomicI64 = AtomicI64::new(WELCOME_MAX);

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
pub(super) enum Kind {
    Service,
    Summary,
    Message,
}

// InnerWidget::scrollDateCheck / scrollDateCheckDownward. Changing
// filters or laying out another page must not look like a wheel gesture.
#[derive(Default)]
pub(super) struct Follow {
    last: Option<(i64, f32)>,
    until: Option<Instant>,
    after_crossing: bool,
}
impl Follow {
    pub(super) fn update(
        &mut self,
        day: i64,
        offset: f32,
        reflow: bool,
        now: Instant,
    ) -> Option<Duration> {
        if self.until.is_some_and(|end| end <= now) {
            self.until = None;
            self.after_crossing = false;
        }
        if let Some((prior, old)) = self.last.replace((day, offset))
            && !reflow
        {
            if offset < old {
                self.after_crossing = false;
                self.until = Some(now + Duration::from_secs(1));
            } else if offset > old {
                if day != prior {
                    self.after_crossing = true;
                    self.until = Some(now + Duration::from_secs(3));
                } else if !self.after_crossing {
                    self.until = None;
                }
            }
        }
        self.until.map(|end| end.saturating_duration_since(now))
    }
}

#[test]
fn scroll_date_is_directional_and_refresh_does_not_start_or_extend_it() {
    let mut follow = Follow::default();
    let now = Instant::now();
    let sec = Duration::from_secs(1);
    assert_eq!(follow.update(1, 900., true, now), None);
    assert_eq!(follow.update(1, 200., false, now), Some(sec));
    assert_eq!(follow.update(1, 210., false, now), None);
    assert_eq!(follow.update(2, 400., false, now), Some(sec * 3));
    assert_eq!(follow.update(2, 450., false, now + sec), Some(sec * 2));
    assert_eq!(follow.update(2, 1100., true, now + sec * 2), Some(sec));
    assert_eq!(follow.update(2, 1100., false, now + sec * 3), None);
    assert_eq!(follow.update(1, 120., false, now + sec * 4), Some(sec));
}

#[derive(Default)]
pub(super) struct Index {
    items: BTreeMap<(i64, Kind), i64>,
}

impl Index {
    pub(super) fn item(&mut self, event: i64, kind: Kind) -> i64 {
        *self
            .items
            .entry((event, kind))
            .or_insert_with(|| LAST_ITEM.fetch_add(1, Ordering::Relaxed) + 1)
    }

    pub(super) fn show(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        item: i64,
        date: i32,
        sent: Option<i32>,
    ) {
        widgets::delayed_cursor_tooltip(ui, rect, ui.scope_id().with(("log-time", item)), || {
            label(date, item, sent)
        });
    }
}

use crate::model::tooltip_date as long_date;
fn label(date: i32, item: i64, sent: Option<i32>) -> Option<String> {
    let mut result = format!("{}\nID: {item}", long_date(date)?);
    if let Some(original) = sent.filter(|&v| v > 0).and_then(long_date) {
        result.push('\n');
        result.push_str(&tr("lng_sent_date", "Отправлено: {date}").replace("{date}", &original));
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn log_item_id_survives_reflow_but_is_never_the_message_or_event_id() {
        let mut ids = Index::default();
        let a = ids.item(14, Kind::Service);
        let b = ids.item(14, Kind::Message);
        assert!(a > WELCOME_MAX && b > a);
        assert_eq!(ids.item(14, Kind::Service), a);
        assert_ne!(ids.item(14, Kind::Summary), a);
        assert_ne!(ids.item(15, Kind::Message), b);
        assert_eq!(ids.item(14, Kind::Message), b);
    }

    #[test]
    fn hover_waits_350ms_and_stops_on_press_or_popup() {
        let ctx = egui::Context::default();
        let mut index = Index::default();
        let row = index.item(1, Kind::Service);
        let other = index.item(1, Kind::Message);
        let mut frame = |time, item, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(960., 1048.),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    index.show(
                        ui,
                        Rect::from_min_size(egui::pos2(490., 965.), egui::vec2(300., 25.)),
                        item,
                        1_700_000_001,
                        None,
                    );
                },
            );
            output.textures_delta.clear();
            output.shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.text().contains(&format!("ID: {item}")) && t.pos.y < 965.)
            })
        };
        let pos = egui::pos2(600., 978.);
        let moved = egui::Event::PointerMoved(pos);
        assert!(!frame(0., row, vec![]));
        assert!(!frame(1., row, vec![moved]));
        assert!(!frame(1.34, row, vec![]));
        assert!(frame(1.36, row, vec![]));
        assert!(!frame(1.37, other, vec![]));
        assert!(frame(1.73, other, vec![]));
        egui::Popup::open_id(&ctx, Id::unique("log-test-popup"));
        assert!(!frame(1.75, other, vec![]));
        egui::Popup::close_all(&ctx);
        assert!(!frame(1.8, other, vec![]));
        assert!(frame(2.17, other, vec![]));
        assert!(!frame(
            2.2,
            other,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            }]
        ));
    }

    #[test]
    fn sent_date_only_belongs_to_the_copy_of_the_post() {
        let date = 1_700_000_001;
        let item = WELCOME_MAX + 4;
        let tip = label(date, item, None).unwrap();
        assert_eq!(tip, label(date, item, Some(0)).unwrap());
        assert_eq!(tip.lines().count(), 2);
        assert!(tip.ends_with(&format!("\nID: {item}")));
        let sent = label(date, item, Some(date - 68)).unwrap();
        assert!(sent.starts_with(&tip));
        assert!(sent.ends_with(&long_date(date - 68).unwrap()));
        assert_eq!(sent.lines().count(), 3);
    }
}
