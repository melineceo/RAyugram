use std::io::Read;

use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2};

use super::{
    MainAction,
    dialog_list::{self, search::results},
};
use crate::{
    app::RAyugramApp,
    model::Chat,
    telegram::search::{Request, Scope},
    ui::{
        archive_preferences::{self, Scope as ArchiveScope},
        assets, channel_tools,
        theme::{color, semibold},
        widgets,
    },
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum SearchIn {
    #[default]
    Peer,
    All,
    Archive,
    PublicPosts,
}

impl SearchIn {
    fn label(self, chat: &Chat) -> &'static str {
        match self {
            Self::Peer if chat.broadcast => "Этот канал",
            Self::Peer if chat.kind == crate::model::ChatKind::Group => "Эта группа",
            Self::Peer => "Этот чат",
            Self::All => "Мои чаты",
            Self::Archive => "Архив",
            Self::PublicPosts => "Публичные посты",
        }
    }
}

// Search can be open on the same chat in the main and standalone windows.
// Compute the ID *before* entering egui's data or memory lock.
pub(in crate::ui) fn input_id(ctx: &egui::Context, app: &RAyugramApp, chat: i64) -> egui::Id {
    egui::Id::unique((
        "message-search",
        ctx.viewport_id(),
        app.account.id,
        app.auth_generation,
        chat,
    ))
}

pub(super) fn reset_scope(ctx: &egui::Context, app: &RAyugramApp, chat: i64) {
    let id = input_id(ctx, app, chat).with("scope");
    ctx.data_mut(|data| data.remove::<SearchIn>(id));
    super::tags::reset(ctx, chat);
}

fn cancel_peer(ui: &egui::Ui, app: &mut RAyugramApp, chat: i64, full: bool) {
    let clear_only = !full && !app.chat_search.is_empty();
    app.chat_search.clear();
    app.set_global_search(None);
    if clear_only {
        let input = input_id(ui.ctx(), app, chat);
        ui.memory_mut(|m| m.request_focus(input));
    } else {
        app.chat_search_active = false;
        app.channel_tools.search = Default::default();
        reset_scope(ui.ctx(), app, chat);
    }
    ui.ctx().request_repaint();
}

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    chat: &Chat,
    actions: &mut Vec<MainAction>,
    field: bool,
) {
    let archive = chat.id == crate::model::ARCHIVE_ROW_ID;
    let scope_key = input_id(ui.ctx(), app, chat.id).with("scope");
    let mut scope = if archive {
        match app.archive_panel.search {
            Some(ArchiveScope::Archive) => SearchIn::Archive,
            Some(ArchiveScope::All) => SearchIn::All,
            Some(ArchiveScope::Posts) => SearchIn::PublicPosts,
            None => return,
        }
    } else {
        ui.ctx()
            .data(|data| data.get_temp(scope_key))
            .unwrap_or_default()
    };
    let cancel = ui.is_enabled()
        && !app.show_menu
        && !app.show_settings
        && !app.show_logout
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.memory(|m| m.top_modal_layer().is_none())
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if cancel && archive {
        archive_preferences::cancel_search(app);
        return;
    }
    if cancel {
        cancel_peer(ui, app, chat.id, false);
        return;
    }
    let initial = scope;
    if archive {
        if !archive_field(ui, app, actions) {
            return;
        }
        if scope == SearchIn::PublicPosts && !app.chat_search.trim().starts_with(['#', '$']) {
            scope = SearchIn::Archive;
        }
        if !app.chat_search.trim().is_empty() {
            app.archive_panel.empty_scope = false;
        } else if scope == SearchIn::All && !app.archive_panel.empty_scope {
            app.set_global_search(None);
            return;
        }
    } else {
        if field {
            search_field(ui, app, chat.id, scope);
        }
        if scope == SearchIn::PublicPosts && !app.chat_search.trim().starts_with(['#', '$']) {
            scope = SearchIn::Peer;
        }
    }
    if !archive && !app.chat_search_active {
        return;
    }
    if scope != SearchIn::Peer {
        super::tags::reset(ui.ctx(), chat.id);
    }
    if scope != SearchIn::Peer
        || app
            .channel_tools
            .search
            .author
            .as_ref()
            .is_some_and(|(id, _)| *id != chat.id)
    {
        app.channel_tools.search.author = None;
    }
    let field_id = if archive {
        egui::Id::unique(("archive-search", ui.ctx().viewport_id()))
    } else {
        input_id(ui.ctx(), app, chat.id)
    };
    let filter = if scope == SearchIn::All {
        results::Filter::current(app)
    } else {
        results::Filter::default()
    };
    let query = app.chat_search.trim();
    let author = app
        .channel_tools
        .search
        .author
        .as_ref()
        .map(|(_, a)| a.peer);
    let saved_tag = super::tags::selected(ui.ctx(), app, chat.id);
    let request = (!query.is_empty() || author.is_some() || saved_tag.is_some()).then(|| Request {
        saved_tag: saved_tag.clone(),
        scope: match scope {
            SearchIn::Peer if author.is_some() => Scope::Discussion {
                root: app.composer_topic(chat.id).unwrap_or(0),
                author,
            },
            SearchIn::Archive => Scope::Archive,
            SearchIn::PublicPosts => Scope::Posts,
            _ => Scope::Chats,
        },
        query: query.to_owned(),
        chat: (scope == SearchIn::Peer).then_some(chat.id),
        chat_type: filter.chats,
        include_archived: scope == SearchIn::All && filter.archive,
    });
    app.set_global_search(request);
    let mut tag_actions = Vec::new();
    let chosen = results::show(ui, app, actions, field_id, |ui, app| {
        if scope == SearchIn::Peer && chat.id == app.account.id {
            super::tags::bar(ui, app, chat.id, &mut tag_actions);
        }
        if !archive || scope != SearchIn::All || !app.chat_search.trim().is_empty() {
            if !scope_row(ui, app, chat, &mut scope) {
                return false;
            }
        }
        if initial != scope {
            if archive {
                app.archive_panel.search = Some(match scope {
                    SearchIn::Archive => ArchiveScope::Archive,
                    SearchIn::PublicPosts => ArchiveScope::Posts,
                    _ => ArchiveScope::All,
                });
                app.archive_panel.empty_scope = false;
                app.archive_panel.focus_search = true;
            } else {
                app.channel_tools.search.focus = true;
                ui.ctx().data_mut(|data| data.insert_temp(scope_key, scope));
            }
            app.set_global_search(None);
            return false;
        }
        if let Some((_, author)) = &app.channel_tools.search.author {
            let title = format!("{}  ×", app.display_text(&author.title));
            if ui.button(title).on_hover_text("Сбросить автора").clicked() {
                app.channel_tools.search.author = None;
                app.set_global_search(None);
                return false;
            }
        }
        true
    });
    actions.extend(tag_actions);
    if chosen.is_some() {
        app.archive_panel.search = None;
        app.archive_panel.empty_scope = false;
        cancel_peer(ui, app, chat.id, true);
        ui.memory_mut(|m| m.surrender_focus(field_id));
    }
}

fn archive_field(ui: &mut egui::Ui, app: &mut RAyugramApp, actions: &mut Vec<MainAction>) -> bool {
    let separate = app.in_archive_window();
    let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 54.), Sense::hover());
    if !separate && dialog_list::archive_back(ui, app, row) {
        actions.push(MainAction::Select(crate::model::ARCHIVE_ROW_ID));
        return false;
    }
    let rect = Rect::from_min_max(
        row.min + egui::vec2(if separate { 18. } else { 55. }, 10.),
        row.max - egui::vec2(11., 9.),
    );
    let id = egui::Id::unique(("archive-search", ui.ctx().viewport_id()));
    if std::mem::take(&mut app.archive_panel.focus_search) {
        ui.memory_mut(|m| m.request_focus(id));
    }
    edit_search(ui, app, rect, id);
    let cancel =
        Rect::from_center_size(rect.right_center() - egui::vec2(17.5, 0.), Vec2::splat(35.));
    if icon(
        ui,
        cancel,
        "archive-search-cancel",
        channel_tools::resource!("dialogs/dialogs_cancel_search"),
        Vec2::splat(18.),
    )
    .clicked()
    {
        archive_preferences::cancel_search(app);
        return false;
    }
    true
}

// dialogsFilter reserves an additional five pixels for the placeholder.
fn edit_search(ui: &mut egui::Ui, app: &mut RAyugramApp, rect: Rect, id: egui::Id) {
    let active = ui.memory(|m| m.has_focus(id));
    ui.painter().rect_filled(
        rect,
        18.,
        color(if active {
            "filterInputActiveBg"
        } else {
            "filterInputInactiveBg"
        }),
    );
    let text_rect = Rect::from_min_max(
        rect.min + egui::vec2(12., -2.),
        rect.max - egui::vec2(35., 2.),
    );
    results::capture(ui, id);
    ui.place(
        text_rect,
        egui::TextEdit::singleline(&mut app.chat_search)
            .id(id)
            .frame(egui::Frame::NONE)
            .font(FontId::proportional(13.))
            .margin(egui::Margin::ZERO)
            .min_size(text_rect.size())
            .desired_width(text_rect.width())
            .align(Align2::LEFT_CENTER),
    );
    if app.chat_search.is_empty() {
        ui.painter_at(text_rect).text(
            rect.left_center() + egui::vec2(17., 0.),
            Align2::LEFT_CENTER,
            "Поиск",
            FontId::proportional(13.),
            color(if active {
                "placeholderFgActive"
            } else {
                "placeholderFg"
            }),
        );
    }
}

fn search_field(ui: &mut egui::Ui, app: &mut RAyugramApp, chat: i64, scope: SearchIn) {
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.), Sense::hover());
    let input = Rect::from_min_max(row.min + Vec2::new(11., 10.), row.max - Vec2::new(11., 9.));
    let id = input_id(ui.ctx(), app, chat);
    if std::mem::take(&mut app.channel_tools.search.focus) {
        ui.memory_mut(|m| m.request_focus(id));
    }
    edit_search(ui, app, input, id);
    if !app.chat_search.is_empty() {
        let cancel = Rect::from_center_size(
            input.right_center() - egui::vec2(17.5, 0.),
            Vec2::splat(35.),
        );
        if icon(
            ui,
            cancel,
            "peer-search-cancel",
            channel_tools::resource!("dialogs/dialogs_cancel_search"),
            Vec2::splat(18.),
        )
        .clicked()
        {
            cancel_peer(ui, app, chat, false);
        }
    } else if scope == SearchIn::Peer {
        let control =
            Rect::from_center_size(input.right_center() - Vec2::new(20., 0.), Vec2::splat(34.));
        calendar_button(ui, app, chat, control);
    }
}

pub(super) fn calendar_button(ui: &egui::Ui, app: &mut RAyugramApp, chat: i64, control: Rect) {
    let key = input_id(ui.ctx(), app, chat).with("scope");
    let scope: SearchIn = ui.ctx().data(|data| data.get_temp(key)).unwrap_or_default();
    if scope == SearchIn::Peer
        && icon(
            ui,
            control,
            "search-by-date",
            channel_tools::resource!("dialogs/dialogs_calendar"),
            Vec2::new(30., 24.),
        )
        .on_hover_text("Перейти к дате")
        .clicked()
    {
        channel_tools::open(app, chat, channel_tools::Mode::Date);
    }
}

fn section(ui: &mut egui::Ui, label: &str) {
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.), Sense::hover());
    ui.painter().rect_filled(row, 0., color("dialogsBgOver"));
    ui.painter_at(row).text(
        row.left_center() + Vec2::new(14., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.),
        color("windowSubTextFg"),
    );
}

fn scope_row(ui: &mut egui::Ui, app: &mut RAyugramApp, chat: &Chat, scope: &mut SearchIn) -> bool {
    use channel_tools::resource;

    section(ui, "Область поиска");
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.), Sense::hover());
    let target = Rect::from_min_max(row.min, row.max - Vec2::new(38., 0.));
    let response = ui
        .interact(
            target,
            ui.scope_id().with("chat-search-scope"),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() {
        ui.painter().rect_filled(target, 0., color("windowBgOver"));
    }
    scope_icon(ui, app, chat, *scope, row.min);
    let title = scope.label(chat);
    let galley = ui
        .painter()
        .layout_no_wrap(title.into(), semibold(13.), color("windowFg"));
    let x = row.left() + 48.;
    let width = galley.size().x;
    ui.painter().galley(
        egui::pos2(x, row.center().y - galley.size().y * 0.5),
        galley,
        color("windowFg"),
    );
    let arrow = assets::load_adaptive_mask(
        ui.ctx(),
        "search-scope-arrow",
        resource!("intro_country_dropdown"),
    );
    assets::paint_icon(
        ui.painter(),
        &arrow,
        Rect::from_center_size(
            egui::pos2(x + width + 10., row.center().y),
            Vec2::new(14., 10.),
        ),
        color("windowBoldFg"),
    );
    // ChatSearchIn::showMenu puts the selected entry on top of the source row.
    let archive = chat.id == crate::model::ARCHIVE_ROW_ID;
    let types = [
        Some(if archive {
            SearchIn::Archive
        } else {
            SearchIn::Peer
        }),
        Some(SearchIn::All),
        app.chat_search
            .trim()
            .starts_with(['#', '$'])
            .then_some(SearchIn::PublicPosts),
    ];
    let active = types
        .iter()
        .position(|item| *item == Some(*scope))
        .unwrap_or(0);
    let popup_width = types
        .iter()
        .flatten()
        .map(|t| {
            ui.painter()
                .layout_no_wrap(t.label(chat).into(), semibold(13.), color("windowFg"))
                .size()
                .x
                .ceil()
                + 82.
        })
        .fold(156., f32::max);
    egui::Popup::menu(&response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .at_position(row.min - Vec2::new(0., 38. * active as f32))
        .align_alternatives(&[])
        .gap(0.)
        .width(popup_width)
        .frame(super::popup_frame().corner_radius(8.).inner_margin(0))
        .show(|ui| {
            ui.set_width(popup_width);
            ui.spacing_mut().item_spacing.y = 0.;
            for option in types.into_iter().flatten() {
                let (row, response) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.), Sense::click());
                if response.hovered() {
                    ui.painter().rect_filled(row, 0., color("windowBgOver"));
                }
                scope_icon(ui, app, chat, option, row.min);
                ui.painter().text(
                    row.left_center() + Vec2::new(48., 0.),
                    Align2::LEFT_CENTER,
                    option.label(chat),
                    semibold(13.),
                    color("windowFg"),
                );
                if option == *scope {
                    let check = assets::load_adaptive_mask(
                        ui.ctx(),
                        "search-scope-checked",
                        resource!("player/player_check"),
                    );
                    assets::paint_icon(
                        ui.painter(),
                        &check,
                        Rect::from_center_size(
                            row.right_center() - Vec2::new(17., 0.),
                            Vec2::splat(18.),
                        ),
                        color("mediaPlayerActiveFg"),
                    );
                }
                if response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    *scope = option;
                    ui.close();
                }
            }
        });
    let exit = Rect::from_min_max(egui::pos2(target.right(), row.top()), row.max);
    if icon(
        ui,
        exit,
        "clear-in-chat-search",
        resource!("dialogs/dialogs_cancel_search"),
        Vec2::splat(18.),
    )
    .on_hover_text("Убрать область поиска")
    .clicked()
    {
        if archive {
            app.chat_search.clear();
            app.set_global_search(None);
            app.archive_panel.empty_scope = *scope == SearchIn::All;
            app.archive_panel.search = Some(ArchiveScope::All);
            app.archive_panel.focus_search = true;
        } else {
            cancel_peer(ui, app, chat.id, true);
        }
        return false;
    }
    ui.painter().hline(
        row.x_range(),
        row.bottom() + 0.5,
        egui::Stroke::new(1., color("shadowFg")),
    );
    ui.add_space(1.);
    true
}

fn scope_icon(ui: &mut egui::Ui, app: &RAyugramApp, chat: &Chat, scope: SearchIn, top: egui::Pos2) {
    let rect = Rect::from_min_size(top + Vec2::new(10., 5.), Vec2::splat(28.));
    if scope == SearchIn::Peer && !app.ayu.streamer_mode {
        widgets::avatar(ui, rect, app.avatar_for(chat.id), &chat.title, chat.id);
        app.request_avatar(chat.id);
    } else {
        let (key, files) = match scope {
            SearchIn::Archive => (
                "search-tab-archive",
                channel_tools::resource!("menu/archive"),
            ),
            SearchIn::PublicPosts => ("search-tab-posts", channel_tools::resource!("menu/channel")),
            _ => ("search-tab-chats", channel_tools::resource!("menu/chats")),
        };
        let icon = assets::load_adaptive_mask(ui.ctx(), key, files);
        assets::paint_icon(ui.painter(), &icon, rect.shrink(2.), color("windowBoldFg"));
    }
}

fn icon(
    ui: &egui::Ui,
    bounds: Rect,
    key: &'static str,
    masks: [&[u8]; 3],
    size: Vec2,
) -> egui::Response {
    let response = ui
        .interact(bounds, ui.scope_id().with(key), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let texture = assets::load_adaptive_mask(ui.ctx(), key, masks);
    assets::paint_icon(
        ui.painter(),
        &texture,
        Rect::from_center_size(bounds.center(), size),
        color(if response.hovered() {
            "dialogsMenuIconFgOver"
        } else {
            "dialogsMenuIconFg"
        }),
    );
    response
}

// Ui::CreateLoadingDialogRowWidget receives two ordinary DialogRow entries.
// As in LoadingPeerListItem the grey placeholders use the actual row offsets.
pub(super) fn loading(ui: &mut egui::Ui) {
    let label =
        crate::telegram::settings_security::labels::tr("lng_contacts_loading", "Загрузка...");
    section(ui, label);
    let (all, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 124.), Sense::hover());
    for i in 0..2 {
        let p = all.min + egui::vec2(0., 62. * i as f32);
        let ink = color("windowBgOver");
        ui.painter()
            .circle_filled(p + egui::vec2(33., 31.), 23., ink);
        for (y, w) in [(14., 60.), (38., 100.)] {
            ui.painter().rect_filled(
                Rect::from_min_size(p + egui::vec2(68., y), egui::vec2(w, 14.)),
                7.,
                ink,
            );
        }
    }
    if crate::ui::power::effective(ui.ctx()).interface {
        let phase = ui.input(|i| i.time.rem_euclid(2.)) as f32;
        if phase < 1. {
            let center = all.left() + (3. * phase - 0.5) * all.width();
            for n in 0..32 {
                let a = n as f32 / 32. - 0.5;
                let step = all.width() / 32.;
                let x = center + all.width() * a;
                let rect =
                    Rect::from_min_size(egui::pos2(x, all.top()), egui::vec2(step, all.height()));
                let alpha = (1. - 2. * a.abs()) * 0.62;
                ui.painter_at(all)
                    .rect_filled(rect, 0., color("dialogsBg").gamma_multiply(alpha));
            }
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f32(2. - phase));
        }
    }
}

fn preview_query(value: &str) -> String {
    let mut remaining = 32usize;
    value
        .chars()
        .take_while(|ch| {
            if let Some(left) = remaining.checked_sub(ch.len_utf16()) {
                remaining = left;
                true
            } else {
                false
            }
        })
        .collect()
}

// Dialogs::MakeSearchEmpty and SearchEmpty::setup. The searched bar still
// reserves its height when it has nothing to paint. Longer labels push the
// 100-pixel illustration upwards so all lines remain inside the 220px box.
pub(super) fn empty(ui: &mut egui::Ui, query: Option<&str>) {
    use crate::telegram::settings_security::labels::tr;
    let tag = query.and_then(|q| q.strip_prefix('#'));
    let trimmed = tag.or(query).unwrap_or_default().trim();
    let results = query.is_some() && tag != Some("");
    let title = if results {
        tr("lng_search_tab_no_results", "Нет результатов")
    } else if tag.is_some() {
        tr(
            "lng_search_tab_by_hashtag",
            "Введите хештег для поиска сообщений.",
        )
    } else {
        tr("lng_dlg_search_for_messages", "Поиск по сообщениям")
    };
    let ink = color("membersAboutLimitFg");
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = (ui.available_width() - 20.).max(1.);
    job.halign = egui::Align::Center;
    let fmt = |bold| egui::TextFormat {
        font_id: if bold {
            semibold(14.)
        } else {
            FontId::proportional(14.)
        },
        line_height: Some(22.),
        color: ink,
        ..Default::default()
    };
    job.append(title, 0., fmt(results));
    if results && !trimmed.is_empty() {
        let explanation = tr(
            "lng_search_tab_no_results_text",
            "Сообщения с «{query}» не найдены.",
        )
        .replace("{query}", &preview_query(trimmed));
        job.append("\n", 0., fmt(false));
        job.append(&explanation, 0., fmt(false));
        if tag.is_some() {
            job.append("\n", 0., fmt(false));
            job.append(
                tr(
                    "lng_search_tab_no_results_retry",
                    "Попробуйте другой хештег.",
                ),
                0.,
                fmt(false),
            );
        }
    }
    let label = ui.painter().layout_job(job);
    ui.add_space(28.);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 220.), Sense::hover());
    let dy = 33. - (163. + label.size().y - 220.).max(0.);
    let center = egui::pos2(rect.center().x, rect.top() + dy + 60.);
    let icon = Rect::from_center_size(center, Vec2::splat(100.));
    let bytes = if results {
        include_bytes!("../../assets/icons/dialogs-noresults.tgs").as_slice()
    } else {
        include_bytes!("../../assets/icons/dialogs-search.tgs").as_slice()
    };
    let ctx = ui.ctx();
    let id = ui
        .scope_id()
        .with(("search-empty-start", ctx.viewport_id(), results));
    let time = ui.input(|i| i.time);
    let frame = ctx.cumulative_frame_nr();
    let (start, last) = ctx
        .data(|d| d.get_temp::<(f64, u64)>(id))
        .unwrap_or((time, frame));
    let start = if frame.saturating_sub(last) > 1 {
        time
    } else {
        start
    };
    let ready = crate::ui::dialog_quick::animation::draw_asset(
        ui.painter(),
        bytes,
        icon,
        time - start,
        None,
        egui::Color32::WHITE,
    );
    if ready {
        ctx.data_mut(|d| d.insert_temp(id, (start, frame)));
    }
    ui.painter().galley(
        egui::pos2(rect.center().x, rect.top() + dy + 130.),
        label,
        ink,
    );
}

#[derive(Clone)]
enum EmptyIcon {
    Pending,
    Ready(egui::TextureHandle),
}

pub(super) fn empty_icon(ctx: &egui::Context, results: bool) -> Option<egui::TextureHandle> {
    let size = (100. * ctx.pixels_per_point()).round().clamp(100., 200.) as usize;
    let id = egui::Id::unique(("dialogs-search-empty-art", results, size));
    match ctx.data(|data| data.get_temp::<EmptyIcon>(id)) {
        Some(EmptyIcon::Ready(texture)) => return Some(texture),
        Some(EmptyIcon::Pending) => return None,
        None => {}
    }
    ctx.data_mut(|data| data.insert_temp(id, EmptyIcon::Pending));
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let asset = if results {
            include_bytes!("../../assets/icons/dialogs-noresults.tgs").as_slice()
        } else {
            include_bytes!("../../assets/icons/dialogs-search.tgs").as_slice()
        };
        if let Ok(image) = render_empty(asset, size) {
            let texture =
                ctx.load_texture("dialogs-search-empty", image, egui::TextureOptions::LINEAR);
            ctx.data_mut(|data| data.insert_temp(id, EmptyIcon::Ready(texture)));
            ctx.request_repaint();
        }
    });
    None
}

fn render_empty(asset: &[u8], size: usize) -> anyhow::Result<egui::ColorImage> {
    let mut json = String::new();
    flate2::read::GzDecoder::new(asset).read_to_string(&mut json)?;
    let animation = rasterlottie::Animation::from_json_str(&json)?;
    let renderer = rasterlottie::Renderer::default().prepare(&animation)?;
    let mut config = rasterlottie::RenderConfig::default();
    config.scale = size as f32 / animation.width.max(animation.height) as f32;
    let frame =
        renderer.render_frame((animation.out_point - 2.).max(animation.in_point), config)?;
    Ok(egui::ColorImage::from_rgba_premultiplied(
        [frame.width as usize, frame.height as usize],
        &frame.pixels,
    ))
}

#[test]
fn search_empty_uses_visible_frames_from_both_upstream_assets() {
    for bytes in [
        include_bytes!("../../assets/icons/dialogs-search.tgs").as_slice(),
        include_bytes!("../../assets/icons/dialogs-noresults.tgs").as_slice(),
    ] {
        let image = render_empty(bytes, 100).unwrap();
        assert!(image.size.iter().all(|size| *size <= 100));
        assert!(image.pixels.iter().filter(|pixel| pixel.a() != 0).count() > 500);
    }
}

#[cfg(test)]
mod archive_tests {
    use super::*;
    #[test]
    fn archive_search_clears_query_then_closes_only_the_search_bar() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.show_archive = true;
        archive_preferences::begin_search(&mut app);
        assert_eq!(app.archive_panel.search, Some(ArchiveScope::Archive));
        app.chat_search = "query".into();
        archive_preferences::begin_search(&mut app);
        assert_eq!(app.chat_search, "query");
        archive_preferences::cancel_search(&mut app);
        assert!(app.chat_search.is_empty());
        assert_eq!(app.archive_panel.search, Some(ArchiveScope::Archive));
        archive_preferences::cancel_search(&mut app);
        assert!(app.archive_panel.search.is_none() && app.show_archive);
        assert!(app.global_search.request.is_none());
        assert!(!app.archive_panel.focus_search);
    }
    #[test]
    fn peer_search_keeps_scope_on_first_escape_and_cancels_it_on_close() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let chat = crate::app::test_dialog(42);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.chat_search_active = true;
            app.chat_search = "тест".into();
            let scope_key = input_id(ui.ctx(), &app, chat.id).with("scope");
            ui.ctx()
                .data_mut(|d| d.insert_temp(scope_key, SearchIn::All));
            show(ui, &mut app, &chat, &mut vec![], true);
            assert_eq!(app.global_search.request.as_ref().unwrap().chat, None);
            cancel_peer(ui, &mut app, chat.id, false);
            assert!(app.chat_search.is_empty() && app.chat_search_active);
            assert!(
                ui.ctx()
                    .data(|d| d.get_temp::<SearchIn>(scope_key) == Some(SearchIn::All))
            );
            assert!(app.global_search.request.is_none());
            cancel_peer(ui, &mut app, chat.id, false);
            assert!(!app.chat_search_active);
            assert!(
                ui.ctx()
                    .data(|d| d.get_temp::<SearchIn>(scope_key).is_none())
            );
            app.chat_search_active = true;
            app.chat_search = "тест".into();
            cancel_peer(ui, &mut app, chat.id, true);
            assert!(!app.chat_search_active && app.chat_search.is_empty());
        });
        output.textures_delta.clear();
    }

    #[test]
    fn query_for_archive_is_not_limited_to_a_synthetic_peer() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.show_archive = true;
        app.account.id = 123;
        let chat = crate::app::test_dialog(crate::model::ARCHIVE_ROW_ID);
        let frame = |app: &mut RAyugramApp| {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                show(ui, app, &chat, &mut Vec::new(), true)
            });
            output.textures_delta.clear();
        };
        archive_preferences::begin_search(&mut app);
        app.chat_search = "тест".into();
        frame(&mut app);
        let request = app.global_search.request.as_ref().unwrap();
        assert_eq!(request.scope, Scope::Archive);
        assert_eq!(request.chat, None);
        assert_eq!(request.query, "тест");
        app.archive_panel.search = Some(ArchiveScope::All);
        frame(&mut app);
        let all = app.global_search.request.as_ref().unwrap();
        assert_eq!(all.scope, Scope::Chats);
        assert!(all.include_archived);
        app.chat_search.clear();
        frame(&mut app);
        assert!(app.global_search.request.is_none());
    }

    #[test]
    fn no_results_preview_respects_utf16_limit_without_splitting_emoji() {
        assert_eq!(preview_query(&"🌙".repeat(18)), "🌙".repeat(16));
        assert_eq!(
            preview_query(&format!("{}🌙", "ю".repeat(31))),
            "ю".repeat(31)
        );
    }
}
