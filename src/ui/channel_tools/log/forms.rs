//! Media within the journal is not an interactive history item.
//! The admin log delegate has no voting, result navigation or completion action.
use super::*;
use crate::{
    model::MessagePoll,
    telegram::{channel_tools::log::Form, settings_security::labels::counted},
    ui::{chats::ellipsize, paint_icon, rich_text},
};
use egui::{Galley, Pos2};
use std::sync::Arc;

// Keep tied options tied. In particular 1,1,1,0 must not become 34,33,33,0
// or allocate the missing point to the option with no votes.
fn percentages(total: i32, counts: &[i32]) -> Option<Vec<i32>> {
    if total <= 0 || counts.iter().any(|&n| n < 0 || n > total) {
        return None;
    }
    let total = i64::from(total);
    let mut values = Vec::with_capacity(counts.len());
    let mut groups = BTreeMap::new();
    let mut left = 100i64;
    for (i, &n) in counts.iter().enumerate() {
        let fraction = i64::from(n) * 100;
        let whole = fraction / total;
        left -= whole;
        values.push(whole as i32);
        let rest = fraction % total;
        if rest != 0 {
            groups
                .entry((-rest, whole))
                .or_insert_with(Vec::new)
                .push(i);
        }
    }
    if left > 0 && left as usize <= counts.len() {
        for indices in groups.values() {
            if indices.len() <= left as usize {
                for &i in indices {
                    values[i] += 1;
                }
                left -= indices.len() as i64;
            }
        }
    }
    Some(values)
}

fn subtitle(poll: &MessagePoll) -> &'static str {
    match (poll.closed, poll.anonymous, poll.quiz) {
        (true, _, _) => tr("lng_polls_closed", "Опрос завершён"),
        (_, true, true) => tr("lng_polls_anonymous_quiz", "Анонимная викторина"),
        (_, false, true) => tr("lng_polls_public_quiz", "Викторина"),
        (_, true, false) => tr("lng_polls_anonymous", "Анонимный опрос"),
        _ => tr("lng_polls_public", "Опрос"),
    }
}
fn votes(poll: &MessagePoll) -> String {
    match (poll.total.unwrap_or(0).max(0) as usize, poll.quiz) {
        (0, true) => tr("lng_polls_answers_none", "Нет ответов").into(),
        (0, false) => tr("lng_polls_votes_none", "Нет голосов").into(),
        (n, true) => counted(
            "lng_polls_answers_count",
            n,
            ["{count} ответ", "{count} ответа", "{count} ответов"],
        ),
        (n, false) => counted(
            "lng_polls_votes_count",
            n,
            ["{count} голос", "{count} голоса", "{count} голосов"],
        ),
    }
}

fn show_votes(poll: &MessagePoll) -> bool {
    poll.closed
        || if poll.hide_results_until_close {
            poll.creator
        } else {
            poll.answers.iter().any(|a| a.chosen)
        }
}

enum Mark {
    Task(Option<String>),
    Unvoted {
        multiple: bool,
    },
    Result {
        percent: Option<i32>,
        count: i32,
        chosen: bool,
        wrong: bool,
        correct: bool,
        multiple: bool,
        extra: f32,
    },
}

struct Line {
    title: Arc<Galley>,
    top: f32,
    mark: Mark,
}
pub(super) struct Fields {
    caption: &'static str,
    description: Option<Arc<Galley>>,
    lines: Vec<Line>,
    footer: Arc<Galley>,
    pub width: f32,
    pub height: f32,
}

impl Fields {
    pub fn layout(ui: &egui::Ui, form: &Form, min: f32, max: f32, revealed: bool) -> Self {
        let detail = FontId::proportional(13.);
        let fg = color("msgInDateFg");
        let mut width = min.max(268. - 22.).min(max);
        let mut y = 4. + 18. + 2.;
        let mut lines = Vec::new();
        let mut description = None;
        let text_w = (max - 32.).max(1.);
        let (caption, label) = match form {
            Form::Checklist { tasks, shared } => {
                let count = tasks.iter().filter(|(_, by)| by.is_some()).count();
                let label = if count == 0 {
                    tr("lng_todo_completed_none", "Выполнено 0 из {total}").to_owned()
                } else {
                    counted(
                        "lng_todo_completed",
                        count,
                        ["Выполнено {count} из {total}"; 3],
                    )
                }
                .replace("{total}", &tasks.len().to_string());
                for (text, by) in tasks {
                    let title = rich_text::log_galley(ui, text, text_w, revealed);
                    width = width.max(32. + title.size().x);
                    let mark = Mark::Task(by.as_ref().map(|p| p.name.clone()));
                    let top = y;
                    y += 24. + title.size().y;
                    lines.push(Line { title, top, mark });
                }
                (
                    if *shared {
                        tr("lng_todo_title_group", "Групповой список дел")
                    } else {
                        tr("lng_todo_title", "Список дел")
                    },
                    label,
                )
            }
            Form::Poll {
                poll,
                options,
                description: text,
            } => {
                if !text.text.is_empty() {
                    let g = rich_text::log_galley(ui, text, max, revealed);
                    width = width.max(g.size().x);
                    y += g.size().y + 4.;
                    description = Some(g);
                }
                let results = show_votes(poll);
                let counts: Vec<_> = poll.answers.iter().map(|a| a.voters.unwrap_or(0)).collect();
                let pct = results
                    .then(|| percentages(poll.total.unwrap_or(0), &counts))
                    .flatten();
                for (i, (text, answer)) in options.iter().zip(&poll.answers).enumerate() {
                    let title = rich_text::log_galley(ui, text, text_w, revealed);
                    width = width.max(32. + title.size().x);
                    let top = y;
                    y += 20. + title.size().y;
                    let mark = if results {
                        let count = counts[i].max(0);
                        let count_width = if count == 0 {
                            0.
                        } else {
                            ui.painter()
                                .layout_no_wrap(count.to_string(), detail.clone(), fg)
                                .size()
                                .x
                                + 9.
                        };
                        let last = title.rows.last().map_or(0., |r| r.rect().width());
                        let extra = if count_width > 0. && last + count_width > width - 32. {
                            18.
                        } else {
                            0.
                        };
                        if extra > 0. || title.rows.len() > 1 {
                            y += extra + 15.;
                        }
                        Mark::Result {
                            percent: pct.as_ref().and_then(|p| p.get(i).copied()),
                            count,
                            chosen: answer.chosen,
                            wrong: poll.quiz && answer.chosen && !answer.correct,
                            correct: poll.quiz && answer.correct,
                            multiple: poll.multiple,
                            extra,
                        }
                    } else {
                        Mark::Unvoted {
                            multiple: poll.multiple,
                        }
                    };
                    lines.push(Line { title, top, mark });
                }
                (subtitle(poll), votes(poll))
            }
        };
        let footer = ui.painter().layout_no_wrap(label, detail, fg);
        Self {
            caption,
            description,
            lines,
            footer,
            width: width.min(max),
            height: y + 5. + 18.,
        }
    }

    pub fn paint(&self, ui: &egui::Ui, origin: Pos2, width: f32) {
        let p = ui.painter();
        let date = color("msgInDateFg");
        let text = color("historyTextInFg");
        let accent = color("msgFileInBg");
        let font = FontId::proportional(13.);
        p.text(
            origin + vec2(0., 4.),
            Align2::LEFT_TOP,
            self.caption,
            font.clone(),
            date,
        );
        if let Some(g) = &self.description {
            p.galley(origin + vec2(0., 24.), g.clone(), text);
        }
        for line in &self.lines {
            let top = origin + vec2(0., line.top);
            let at = top
                + vec2(
                    32.,
                    match &line.mark {
                        Mark::Task(Some(_)) => 4.,
                        Mark::Task(None) => 12.,
                        _ => 10.,
                    },
                );
            p.galley(at, line.title.clone(), text);
            match &line.mark {
                Mark::Task(by) => {
                    let center = top + vec2(9., 21.);
                    if let Some(name) = by {
                        let icon = assets::load_adaptive_mask(
                            ui.ctx(),
                            "log-complete",
                            resource!("poll_select_check"),
                        );
                        paint_icon(
                            p,
                            &icon,
                            Rect::from_center_size(center, Vec2::splat(18.)),
                            accent,
                        );
                        let name = ellipsize(ui, name, font.clone(), width - 32.);
                        p.text(
                            at + vec2(0., line.title.size().y),
                            Align2::LEFT_TOP,
                            name,
                            font.clone(),
                            date,
                        );
                    } else {
                        p.circle_filled(center, 3.5, accent);
                    }
                }
                Mark::Unvoted { multiple } => {
                    let center = top + vec2(9., 19.);
                    let stroke = egui::Stroke::new(2., date.gamma_multiply(0.7));
                    if *multiple {
                        p.rect_stroke(
                            Rect::from_center_size(center, Vec2::splat(18.)),
                            3.,
                            stroke,
                            egui::StrokeKind::Inside,
                        );
                    } else {
                        p.circle_stroke(center, 8., stroke);
                    }
                }
                Mark::Result {
                    percent,
                    count,
                    chosen,
                    correct,
                    wrong,
                    multiple,
                    extra,
                } => {
                    let bar = if *wrong {
                        color("boxTextFgError")
                    } else if *correct {
                        color("boxTextFgGood")
                    } else {
                        accent
                    };
                    if let Some(percent) = percent {
                        p.text(
                            at - vec2(5., 0.),
                            Align2::RIGHT_TOP,
                            format!("{percent}%"),
                            semibold(13.),
                            text,
                        );
                    }
                    let bottom = at.y + line.title.size().y + *extra;
                    if *count > 0 {
                        p.text(
                            pos2(origin.x + width - 4., bottom),
                            Align2::RIGHT_BOTTOM,
                            count.to_string(),
                            font.clone(),
                            date,
                        );
                    }
                    let start = pos2(at.x, bottom + 6.);
                    let full = (width - 36.).max(4.);
                    let fill = (full * percent.unwrap_or(0) as f32 / 100.).clamp(4., full);
                    p.rect_filled(
                        Rect::from_min_size(start, vec2(full, 4.)),
                        2.,
                        bar.gamma_multiply(0.15),
                    );
                    p.rect_filled(Rect::from_min_size(start, vec2(fill, 4.)), 2., bar);
                    if *chosen || *correct {
                        let (key, masks) = if *wrong {
                            ("poll-choice-wrong", resource!("poll_choice_wrong"))
                        } else {
                            ("poll-choice-right", resource!("poll_choice_right"))
                        };
                        let icon = assets::load_adaptive_mask(ui.ctx(), key, masks);
                        let rect = Rect::from_center_size(start + vec2(-12., 2.), Vec2::splat(14.));
                        p.rect_filled(rect, if *multiple { 3. } else { 7. }, bar);
                        paint_icon(p, &icon, rect, color("activeButtonFg"));
                    }
                }
            }
        }
        p.galley(
            origin + vec2(0., self.height - 18.),
            self.footer.clone(),
            date,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_do_not_break_ties_or_invent_votes() {
        assert_eq!(percentages(3, &[1, 1, 1, 0]).unwrap(), [33, 33, 33, 0]);
        assert_eq!(percentages(3, &[1, 2]).unwrap(), [33, 67]);
        assert_eq!(percentages(7, &[2, 2, 3]).unwrap(), [28, 28, 43]);
        assert_eq!(percentages(10, &[10, 8, 6]).unwrap(), [100, 80, 60]);
        assert_eq!(percentages(i32::MAX, &[i32::MAX]).unwrap(), [100]);
        assert!(percentages(0, &[0]).is_none());
        assert!(percentages(5, &[6, 0]).is_none());
    }

    #[test]
    fn hidden_poll_totals_are_revealed_for_the_author_or_after_closing() {
        let mut poll = MessagePoll {
            answers: vec![crate::model::PollChoice {
                option: vec![0],
                title: "A".into(),
                voters: Some(7),
                chosen: true,
                correct: false,
            }],
            total: Some(7),
            closed: false,
            anonymous: true,
            multiple: false,
            quiz: false,
            revoting_disabled: false,
            hide_results_until_close: true,
            creator: false,
            open_answers: false,
            description: String::new(),
        };
        assert!(!show_votes(&poll));
        poll.creator = true;
        assert!(show_votes(&poll));
        poll.creator = false;
        poll.closed = true;
        assert!(show_votes(&poll));
    }
}
