//! Dialogs::Suggestions uses plain peer list rows for apps. Recent apps
//! and grossing apps deliberately have different click targets.
use super::*;
use crate::telegram::{
    Command,
    directory::{Destination, PeerTarget},
    settings_security::labels::tr,
};
use crate::ui::{
    appearance,
    chats::{bot_keyboard, entry_menu},
    history_menu,
    peer_list_badges::Badges,
};
const COLLAPSED: usize = 5;
const GUIDE: &str = "https://core.telegram.org/bots/webapps#launching-the-main-mini-app";
const MANAGER: &str = "https://t.me/botfather";

#[derive(Clone, Default)]
pub(super) struct State {
    expanded: bool,
    pub about: bool,
    cursor: Option<i64>,
    delta: isize,
    enter: bool,
    separate: bool,
}

impl State {
    pub(super) fn reset_cursor(&mut self) {
        self.cursor = None;
        self.delta = 0;
        self.enter = false;
        self.separate = false;
    }
}

pub(super) fn capture(ui: &egui::Ui, state: &mut State) {
    if !ui.is_enabled()
        || egui::Popup::is_any_open(ui.ctx())
        || ui.memory(|m| m.top_modal_layer().is_some())
    {
        return;
    }
    use egui::{Key, Modifiers as M};
    let page = ((ui.ctx().content_rect().height() - 112.) / SEARCH_ROW_HEIGHT)
        .floor()
        .max(1.) as isize;
    ui.input_mut(|i| {
        state.separate = i.consume_key(M::CTRL, Key::Enter);
        state.enter = state.separate || i.consume_key(M::NONE, Key::Enter);
        state.delta = i.count_and_consume_key(M::NONE, Key::ArrowDown) as isize
            - i.count_and_consume_key(M::NONE, Key::ArrowUp) as isize
            + page
                * (i.count_and_consume_key(M::NONE, Key::PageDown) as isize
                    - i.count_and_consume_key(M::NONE, Key::PageUp) as isize);
    });
}

fn sections(used: &[i64], popular: &[i64], expanded: bool) -> (Vec<i64>, usize) {
    let mut seen = HashSet::new();
    let mut rows = used
        .iter()
        .copied()
        .filter(|&id| seen.insert(id))
        .take(if expanded { used.len() } else { COLLAPSED })
        .collect::<Vec<_>>();
    let split = rows.len();
    rows.extend(popular.iter().copied().filter(|&id| seen.insert(id)));
    (rows, split)
}

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    state: &mut State,
    selected: &mut Option<Suggestion>,
    shown: &mut HashSet<i64>,
) {
    let page = &app.global_search.page;
    let many = page.my_chats.len() > COLLAPSED;
    if !many {
        state.expanded = false;
    }
    if !page.my_chats.is_empty() {
        let link = if state.expanded {
            tr("lng_channels_your_less", "Свернуть")
        } else {
            tr("lng_channels_your_more", "Все")
        };
        let title = tr("lng_bot_apps_your", "Используемые приложения");
        let w = ui.available_width()
            - 28.
            - if many {
                ui.painter()
                    .layout_no_wrap(link.into(), FontId::proportional(13.), Color32::WHITE)
                    .size()
                    .x
                    + 12.
            } else {
                0.
            };
        let mut label = title;
        while ui
            .painter()
            .layout_no_wrap(label.into(), FontId::proportional(13.), Color32::WHITE)
            .size()
            .x
            > w
        {
            let Some((a, _)) = label.rsplit_once(' ') else {
                break;
            };
            label = a;
        }
        if section_header(ui, label, many.then_some(link)).1.clicked() {
            state.expanded = !state.expanded;
            state.reset_cursor();
        }
        ui.add_space(4.);
    }
    let (rows, split) = sections(&page.my_chats, &page.found_chats, state.expanded);
    let jump = std::mem::take(&mut state.delta);
    let submit = std::mem::take(&mut state.enter);
    let separate = std::mem::take(&mut state.separate);
    if jump != 0 {
        let at = rows
            .iter()
            .position(|&id| Some(id) == state.cursor)
            .map_or(-1, |x| x as isize);
        let pos = (at + jump).min(rows.len() as isize - 1);
        state.cursor = rows.get(pos as usize).copied();
    } else if ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
        state.cursor = None;
    }
    for (index, &id) in rows.iter().enumerate() {
        if index == split {
            if split > 0 {
                ui.add_space(4.);
            }
            section_header(ui, tr("lng_bot_apps_popular", "Кассовые приложения"), None);
            ui.add_space(4.);
        }
        let Some(peer) = page.peers.get(&id) else {
            continue;
        };
        shown.insert(id);
        let (rect, r) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), SEARCH_ROW_HEIGHT),
            Sense::click(),
        );
        let highlighted = state.cursor == Some(id);
        if highlighted && jump != 0 {
            r.scroll_to_me(None);
        }
        let recent = index < split;
        if !ui.is_rect_visible(rect)
            && !highlighted
            && !entry_menu::is_open(&r, app, id, "search-app")
        {
            continue;
        }
        let bot = peer_chat(app, peer, search_peer_title(peer));
        let chat = find_chat(app, id).unwrap_or(&bot);
        if let Some(choice) = row(
            ui,
            app,
            chat,
            r,
            recent,
            highlighted,
            submit && highlighted,
            separate,
        ) {
            *selected = Some(choice);
        }
    }
    if !rows.is_empty() {
        ui.add_space(4.);
    }
    if rows.len() > split
        && page.next.is_none()
        && app.global_search.pending.is_none()
        && footer(ui)
    {
        state.about = true;
    }
}

fn action(chat: &Chat, recent: bool, separate: bool) -> Suggestion {
    if !recent {
        Suggestion::Info(chat.id)
    } else if chat.bot_has_main_app {
        Suggestion::App(chat.id, chat.title.clone())
    } else if separate {
        Suggestion::Window(chat.id)
    } else {
        Suggestion::Top(chat.id)
    }
}

/// StarsExamplesBox reuses the PopularAppsController rows. Selection on
/// this surface opens the main app instead of the search result profile.
pub(in crate::ui::chats) fn example_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    highlight: bool,
    jump: bool,
) -> bool {
    let (rect, r) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), SEARCH_ROW_HEIGHT),
        Sense::click(),
    );
    if jump && highlight {
        r.scroll_to_me(None);
    }
    if !ui.is_rect_visible(rect) {
        return false;
    }
    app.request_avatar(chat.id);
    matches!(
        row(ui, app, chat, r, false, highlight, false, false),
        Some(Suggestion::Info(_))
    )
}

fn row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    r: Response,
    recent: bool,
    highlighted: bool,
    submit: bool,
    separate: bool,
) -> Option<Suggestion> {
    if recent && let Some(choice) = suggestions::menu(&r, app, chat, suggestions::Source::App) {
        return Some(choice);
    }
    let hover = highlighted
        || r.hovered()
        || r.is_pointer_button_down_on()
        || entry_menu::is_open(&r, app, chat.id, "search-app");
    let rect = r.rect;
    if hover {
        ui.painter()
            .rect_filled(rect, 0., palette_color("contactsBgOver"));
    }
    paint_search_avatar(ui, app, chat, rect.min + egui::vec2(31., 28.), 42.);
    let left = rect.left() + 64.;
    let width = (rect.right() - 10. - left).max(1.);
    let title = Rect::from_min_size(egui::pos2(left, rect.top() + 9.), egui::vec2(width, 18.));
    if app.ayu.streamer_mode {
        ui.painter().text(
            title.left_center(),
            Align2::LEFT_CENTER,
            "…",
            semibold(13.),
            palette_color("contactsNameFg"),
        );
    } else {
        Badges::for_peer(app, chat.id, Some(chat), None).paint(
            ui,
            app,
            &chat.title,
            title,
            palette_color("contactsNameFg"),
            hover,
        );
        let status = if !recent
            && chat.members_count.unwrap_or(0) == 0
            && let Some(name) = chat.username.as_ref().filter(|s| !s.is_empty())
        {
            format!("@{name}")
        } else {
            crate::ui::chats::chat_status(chat).0
        };
        let font = FontId::proportional(13.);
        ui.painter().text(
            egui::pos2(left, rect.top() + 30.),
            Align2::LEFT_TOP,
            ellipsize(ui, &status, font.clone(), width),
            font,
            palette_color(if hover {
                "contactsStatusFgOver"
            } else {
                "contactsStatusFg"
            }),
        );
    }
    if r.middle_clicked() {
        return Some(Suggestion::Window(chat.id));
    }
    (r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() || submit)
        .then(|| action(chat, recent, separate || ui.input(|i| i.modifiers.ctrl)))
}

pub(super) fn remove(app: &RAyugramApp, id: i64) {
    let state = &app.global_search;
    if !state.page.my_chats.contains(&id)
        || !matches!(state.page.peers.get(&id),Some(Peer::User(u)) if u.is_bot()&&!u.deleted())
    {
        return;
    }
    app.send(Command::PrivacyOverview {
        account: app.account.id,
        generation: app.auth_generation,
        action: crate::telegram::settings_privacy::OverviewAction::RemoveTopApp(id),
        peer: None,
    });
}

fn footer(ui: &mut egui::Ui) -> bool {
    let label = tr("lng_bot_apps_which_link", "Подробнее >");
    let source = tr("lng_bot_apps_which", "Что это за приложения? {link}");
    let (before, after) = source.split_once("{link}").unwrap_or((source, ""));
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = (ui.available_width() - 20.).max(1.);
    let font = FontId::proportional(13.);
    let fg = palette_color("windowSubTextFg");
    job.append(before, 0., egui::TextFormat::simple(font.clone(), fg));
    job.append(
        label,
        0.,
        egui::TextFormat::simple(font.clone(), palette_color("windowActiveTextFg")),
    );
    job.append(after, 0., egui::TextFormat::simple(font, fg));
    let text = ui.painter().layout_job(job);
    let (r, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), text.size().y + 20.),
        Sense::hover(),
    );
    ui.painter()
        .rect_filled(r, 0., palette_color("boxDividerBg"));
    let origin = r.min + egui::vec2(10., 8.);
    let start = before.chars().count();
    let link = spans(
        ui,
        &text,
        origin,
        start,
        start + label.chars().count(),
        None,
    );
    ui.painter().galley(origin, text, fg);
    link
}

fn spans(
    ui: &egui::Ui,
    text: &egui::Galley,
    origin: Pos2,
    start: usize,
    end: usize,
    url: Option<&str>,
) -> bool {
    let a = text.pos_from_cursor(egui::text::CCursor {
        index: egui::text::CharIndex(start),
        prefer_next_row: true,
    });
    let b = text.pos_from_cursor(egui::text::CCursor::new(end));
    let mut clicked = false;
    for (i, line) in text.rows.iter().enumerate() {
        let mut rect = line.rect();
        if rect.bottom() <= a.top() + 0.1 || rect.top() >= b.bottom() - 0.1 {
            continue;
        }
        if (rect.top() - a.top()).abs() < 1. {
            rect.min.x = a.left();
        }
        if (rect.top() - b.top()).abs() < 1. {
            rect.max.x = b.right();
        }
        rect = rect.translate(origin.to_vec2());
        let r = ui
            .interact(
                rect,
                ui.make_persistent_id(("bot-app-link", start, i)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if let Some(url) = url {
            appearance::copy_link_menu(&r, url);
        }
        if r.hovered() {
            ui.painter().hline(
                rect.x_range(),
                rect.bottom() - 3.,
                Stroke::new(1., palette_color("windowActiveTextFg")),
            );
        }
        clicked |= r.clicked();
    }
    clicked
}

pub(super) fn about(root: &egui::Ui, app: &mut RAyugramApp, state: &mut State) {
    let id = egui::Id::unique(("apps-about", app.account.id, app.auth_generation));
    let body = crate::ui::window::body_rect(root);
    let area = egui::Modal::default_area(id).anchor(
        Align2::CENTER_CENTER,
        body.center() - root.ctx().content_rect().center(),
    );
    let mut follow = None;
    let modal=egui::Modal::new(id).area(area).frame(egui::Frame::new().fill(palette_color("boxBg")).corner_radius(6.)).backdrop_color(palette_color("layerBg")).show(root.ctx(),|ui|{
        ui.set_width((body.width()-20.).clamp(1.,320.));
        ui.spacing_mut().item_spacing=Vec2::ZERO;
        history_menu::dialog_heading(ui,tr("lng_popular_apps_info_title","Кассовые приложения"));
        let raw=tr("lng_popular_apps_info_text","В этом каталоге представлены мини-приложения, собирающие наибольшее количество звёзд в среднем за день. Чтобы приложение заняло место в рейтинге, его разработчикам необходимо настроить в боте основное мини-приложение с помощью {bot} (по {link}), у него должно быть более **1000** пользователей в день, а его дневная выручка должна составлять более **1000** звёзд (учитывается среднее значение за неделю).");
        let plain=palette_color("boxTextFg");
        let mut job=egui::text::LayoutJob::default();
        job.wrap.max_width=(ui.available_width()-48.).max(1.);
        let mut links=Vec::new();
        for (i,part) in raw.split("**").enumerate(){
            let font=if i%2==1{semibold(14.)}else{FontId::proportional(14.)};
            let mut source=part;
            while !source.is_empty(){
                let (piece,url)=if let Some(rest)=source.strip_prefix("{bot}"){
                    source=rest;("@botfather",Some(MANAGER))
                }else if let Some(rest)=source.strip_prefix("{link}"){
                    source=rest;(tr("lng_popular_apps_info_here","инструкции"),Some(GUIDE))
                }else{
                    let (head,rest)=source.split_at(source.char_indices().skip(1).find(|(_,c)|*c=='{').map_or(source.len(),|(n,_)|n));
                    source=rest;(head,None)
                };
                if let Some(url)=url{
                    let start=job.text.chars().count();
                    links.push((start,start+piece.chars().count(),url));
                }
                let mut fmt=egui::TextFormat::simple(font.clone(),if url.is_some(){palette_color("windowActiveTextFg")}else{plain});
                fmt.line_height=Some(22.);
                job.append(piece,0.,fmt);
            }
        }
        let g=ui.painter().layout_job(job);
        crate::ui::scroll::vertical(ui,id.with("text"),false).max_height((body.height()-112.).max(32.)).show(ui,|ui|{
            let (rect,_)=ui.allocate_exact_size(Vec2::new(ui.available_width(),g.size().y+19.),Sense::hover());
            let origin=rect.min+egui::vec2(24.,10.);
            for (start,end,url) in links{
                if spans(ui,&g,origin,start,end,Some(url)){follow=Some(url);}
            }
            ui.painter().galley(origin,g,plain);
        });
        history_menu::footer(ui,tr("lng_popular_apps_info_confirm","ОК"),false,false,false,true).0
    });
    if modal.inner
        || modal.should_close()
        || follow.is_some()
        || (modal.is_top_modal
            && root.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)))
    {
        state.about = false;
        root.memory_mut(|m| m.request_focus(input_id()));
    }
    match follow {
        Some(MANAGER) => {
            app.open_peer_link(PeerTarget::Username("BotFather".into()), Destination::Chat)
        }
        Some(GUIDE) => bot_keyboard::open_link(app, GUIDE.into(), true),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn list_only_suppresses_apps_currently_shown_above() {
        let used = [10, 20, 30, 40, 50, 60, 70];
        let top = [10, 60, 80, 80];
        assert_eq!(
            sections(&used, &top, false),
            (vec![10, 20, 30, 40, 50, 60, 80], 5)
        );
        assert_eq!(
            sections(&used, &top, true),
            (vec![10, 20, 30, 40, 50, 60, 70, 80], 7)
        );
        assert_eq!(sections(&[], &top, false), (vec![10, 60, 80], 0));
    }
}
