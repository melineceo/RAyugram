//! Isolated selector for the userpic builder. Only returns choices to the
//! editor: picking a sticker here never queues a message in the composer.
use super::*;
use std::collections::HashSet;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Results {
    keys: HashSet<u32>,
    local: Vec<Item>,
    revision: Option<(u64, usize, usize, bool)>,
    pub(super) loading: Option<Instant>,
    shortcuts: Vec<IconPack>,
    transition: Option<(Option<Shelf>, Instant)>,
}

fn search_keys(terms:&[String],words:&Words,recent:&[u32],exact:bool)->(HashSet<u32>,String){
    let result=emoji::keywords::search(terms,words,recent,exact);
    let emoticon=result.emoticon();
    (result.keys,emoticon)
}

fn shelf(pack: &IconPack) -> Shelf {
    Shelf::Set(pack.set.id, pack.set.access_hash)
}

pub(super) fn matching_pack(pack: &IconPack, query: &str) -> bool {
    let title = format!("{} {}", pack.set.title, pack.set.short_name).to_lowercase();
    let split = |c: char| !c.is_alphanumeric();
    let q = query.to_lowercase();
    let mut terms = q.split(split).filter(|word| !word.is_empty()).peekable();
    terms.peek().is_some()
        && terms.all(|part| title.split(split).any(|word| word.starts_with(part)))
}

pub(super) fn ordered_items<'a>(
    keys: &HashSet<u32>,
    local: impl Iterator<Item = &'a Item>,
    cloud: &'a [Item],
    local_limit: usize,
) -> Vec<Item> {
    let mut seen = HashSet::new();
    let mut items: Vec<_> = local
        .filter(|item| emoji::find(&item.emoji).is_some_and(|e| keys.contains(&e.index)))
        .filter(|item| seen.insert(item.doc.id()))
        .take(local_limit)
        .cloned()
        .collect();
    items.extend(
        cloud
            .iter()
            .filter(|item| seen.insert(item.doc.id()))
            .cloned(),
    );
    items
}

pub(super) fn update_avatar_search(
    ui: &egui::Ui,
    search: &mut EmojiSearch,
    words: &Words,
    groups: &[IconGroup],
    packs: &[IconPack],
    media: &mut Library,
    changed: bool,
    statuses: Option<&[(crate::telegram::emoji_status::Choice, Item)]>,
) {
    if search.stickers {
        update_search(ui, search, words, groups, media, true, changed);
        return;
    }
    if changed {
        *search = EmojiSearch {
            query: std::mem::take(&mut search.query),
            group: search.group,
            ..Default::default()
        };
    }
    if search.group.is_none() && search.query.trim().is_empty() {
        return;
    }
    let terms = search
        .group
        .and_then(|i| groups.get(i))
        .map(|g| g.emoticons.as_slice());
    let typed = [search.query.trim().to_owned()];
    let terms = terms.unwrap_or(&typed);
    if search.avatar.is_none() {
        let recent = recent(ui);
        let (keys, _) = search_keys(terms, words, &recent, false);
        search.avatar = Some(Results {
            keys,
            ..Default::default()
        });
        search.search_after = Some(Instant::now() + Duration::from_millis(400));
    }
    if let Some(due) = search.search_after {
        let now = Instant::now();
        if now < due {
            ui.ctx().request_repaint_after(due - now);
        } else {
            search.search_after = None;
            let query = IconQuery {
                stickers: false,
                text: terms.join(" "),
                emoticon: search_keys(terms, words, &recent(ui), true).1,
                offset: 0,
            };
            if !search
                .requested
                .as_ref()
                .is_some_and(|old| old.text == query.text && old.emoticon == query.emoticon)
            {
                search.search.clear();
                search.search_next = None;
                search.search_error = None;
                search.avatar.as_mut().unwrap().loading = Some(now);
                search.requested = Some(query.clone());
                media.commands.push(Command::SearchComposerEmoji { query });
            }
        }
    }
    let results = search.avatar.as_mut().unwrap();
    if !results.keys.is_empty() && !media.only_added {
        media.request(Shelf::FeaturedEmoji);
    }
    let featured = media.featured_emoji.clone().filter(|_| !media.only_added);
    let order = || {
        packs
            .iter()
            .map(shelf)
            .chain(featured.iter().flat_map(|s| s.iter().copied()))
    };
    let revision = (
        media.page_revision,
        search.search.len(),
        search.search_packs.len(),
        media.only_added,
    );
    if results.revision != Some(revision) {
        let local = statuses.into_iter().flatten().map(|(_,item)|item).chain(
            statuses.is_none().then_some(media.avatar_shelf.unwrap_or(Shelf::GroupPhoto)).into_iter()
                .chain(order()).filter_map(|key|media.items(key)).flatten(),
        );
        results.local = ordered_items(&results.keys, local, &search.search, 256);
        let mut seen = HashSet::new();
        results.shortcuts = packs
            .iter()
            .filter(|p| search.group.is_none() && matching_pack(p, search.query.trim()))
            .chain(&search.search_packs)
            .filter(|p| {
                !media.only_added || packs.iter().any(|installed| installed.set.id == p.set.id)
            })
            .filter(|p| seen.insert(p.set.id))
            .cloned()
            .collect();
        results.revision = Some(revision);
    }
    if !results.keys.is_empty() {
        media.request_search_sets(order());
    }
}

impl EmojiPanelState {
    pub(crate) fn close_avatar_picker(&mut self) {
        self.avatar_search = None;
        self.media.avatar_picker_visible(false);
        self.media.avatar_shelf=None;
    }

    pub(crate) fn avatar_picker(
        &mut self,
        ui: &mut egui::Ui,
        mut body: Rect,
    ) -> Option<EmojiChoice> {
        self.request_catalog(true);
        self.media.avatar_picker_visible(true);
        let mut bar = Rect::from_min_size(
            body.min + egui::vec2(0., 5.),
            egui::vec2(body.width(), REACTION_PACK_BAR),
        );
        body.min.y = bar.bottom() + 2.;
        let search = self.avatar_search.get_or_insert_with(Default::default);
        let swap =
            Rect::from_center_size(bar.left_center() + egui::vec2(23., 0.), Vec2::splat(30.));
        let resp = ui
            .interact(swap, ui.scope_id().with("avatar-tab"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let (key, bytes) = if search.stickers {
            (
                "userpic-emoji",
                crate::ui::channel_tools::resource!("emoji/emoji_smile"),
            )
        } else {
            (
                "userpic-stickers",
                crate::ui::channel_tools::resource!("menu/stickers"),
            )
        };
        let icon = crate::ui::assets::load_adaptive_mask(ui.ctx(), key, bytes);
        crate::ui::paint_icon(
            ui.painter(),
            &icon,
            swap.shrink(3.),
            palette_color(if resp.hovered() {
                "windowFg"
            } else {
                "emojiIconFg"
            }),
        );
        if resp.clicked() {
            *search = EmojiSearch {
                stickers: !search.stickers,
                ..Default::default()
            };
        }
        bar.min.x += 35.;
        let mut sets = Vec::new();
        if search.stickers {
            self.media.request(Shelf::Installed);
            self.media.request(Shelf::Favorites);
            self.media.request(Shelf::Recent);
            sets = self.media.editor_sets().to_vec();
            let tabs = sets.iter().map(|p| (p.key, p.title.as_str(), None));
            pack_tabs(ui, search, tabs, &mut self.media, bar, false);
        } else {
            pack_bar(ui, search, &self.packs, &mut self.media, bar, false);
        }
        let groups = self.media.photo_groups.clone().unwrap_or_default();
        let mut picked = None;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
        child.shrink_clip_rect(body);
        child.spacing_mut().item_spacing = Vec2::ZERO;
        let mut more = false;
        let tab = search
            .pack
            .filter(|_| search.query.is_empty() && search.group.is_none());
        egui::ScrollArea::vertical()
            .id_salt(("avatar-grid", search.stickers, tab))
            .max_height(body.height())
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                let (header, _) =
                    ui.allocate_exact_size(egui::vec2(body.width(), 46.), Sense::hover());
                let mut field = ui.new_child(egui::UiBuilder::new().max_rect(header));
                let mut bounds = header;
                let changed =
                    photo_search(&mut field, search, &groups, &mut self.media, &mut bounds);
                if changed {
                    ui.scroll_to_rect(header, Some(egui::Align::Min));
                }
                update_avatar_search(
                    ui,
                    search,
                    &self.words,
                    &groups,
                    &self.packs,
                    &mut self.media,
                    changed,
                    None,
                );
                let mut grid = Grid {
                    ui,
                    media: &mut self.media,
                    width: body.width(),
                    stickers: search.stickers,
                    selected: &mut picked,
                    status: None,
                };
                if let Some(key) = search.pack.filter(|_| search.avatar.is_none()) {
                    grid.section(key, None);
                } else if search.active() {
                    if search.stickers {
                        grid.items(&search.search, "search");
                    } else {
                        grid.results(search);
                    }
                    if search.search.is_empty()
                        && let Some(err) = &search.search_error
                    {
                        grid.ui.label(err);
                    }
                    more = search.pack.is_none()
                        && grid.ui.next_widget_position().y <= body.bottom() + 80.;
                } else if search.stickers {
                    grid.section(Shelf::Favorites, None);
                    grid.section(Shelf::Recent, Some("Недавние"));
                    for set in &sets {
                        grid.section(set.key, Some(&set.title));
                    }
                } else {
                    grid.section(grid.media.avatar_shelf.unwrap_or(Shelf::GroupPhoto), None);
                    for pack in &self.packs {
                        grid.section(
                            Shelf::Set(pack.set.id, pack.set.access_hash),
                            Some(&pack.set.title),
                        );
                    }
                }
            });
        if more
            && let (Some(offset), Some(query)) =
                (search.search_next.take(), search.requested.as_mut())
        {
            query.offset = offset;
            if let Some(results) = &mut search.avatar {
                results.loading = Some(Instant::now());
            }
            self.media.commands.push(Command::SearchComposerEmoji {
                query: query.clone(),
            });
        }
        picked
    }
}

// defaultTabbedSearchCancel and CrossAnimation. During a request the
// four arms retract into a 1 s arc and unfold in reverse order.
fn paint_cancel(ui: &egui::Ui, rect: Rect, shown: f32, loading: Option<Instant>) {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};
    let color = palette_color("menuIconFg").gamma_multiply(shown);
    let center = rect.center() - egui::vec2(2., 0.);
    let radius = (5.5 * std::f32::consts::SQRT_2 - 0.5) * (0.3 + 0.7 * shown);
    let angle = (1. - shown) * FRAC_PI_2 + FRAC_PI_4;
    let phase = loading.map_or(0., |start| {
        if crate::ui::power::interface_duration(ui.ctx(), 1.) == 0. {
            return 0.5;
        }
        ui.ctx().request_repaint();
        start.elapsed().as_secs_f32().fract()
    });
    let stroke = egui::Stroke::new(1., color);
    for i in 0..4 {
        let scale = if phase < 0.5 {
            1. + i as f32 - phase * 8.
        } else {
            (phase - 0.5) * 8. - ((i + 1) % 4) as f32
        };
        if scale > 0. {
            let arm = Vec2::angled(angle + i as f32 * FRAC_PI_2) * radius * scale.min(1.);
            ui.painter().line_segment([center, center + arm], stroke);
        }
    }
    if phase > 0. {
        let sweep = if phase < 0.5 { phase } else { phase - 1. } * TAU * 2.;
        let path = (0..=36)
            .map(|i| center + Vec2::angled(angle - FRAC_PI_2 + sweep * i as f32 / 36.) * radius)
            .collect();
        ui.painter().add(egui::Shape::line(path, stroke));
    }
}

// SearchWithGroups keeps the categories visible after a selection. The
// leading button then becomes the back arrow rather than a text clear button.
pub(super) fn photo_search(
    ui: &mut egui::Ui,
    state: &mut EmojiSearch,
    groups: &[IconGroup],
    media: &mut Library,
    body: &mut Rect,
) -> bool {
    search_field(ui,state,groups,media,body,"avatar-query",egui::vec2(8.,9.))
}

pub(super) fn search_field(
    ui:&mut egui::Ui, state:&mut EmojiSearch, groups:&[IconGroup], media:&mut Library,
    body:&mut Rect, query_key:&str, inset:Vec2,
)->bool{
    let search=Rect::from_min_size(body.min+inset,egui::vec2((body.width()-inset.x*2.).max(0.),33.));
    body.min.y = search.bottom() + 4.;
    ui.painter()
        .rect_filled(search, 16., palette_color("windowBgOver"));
    let old_group = state.group;
    let button = Rect::from_min_size(search.min, Vec2::splat(33.));
    // The composer moves its field out of the scrolling category list
    // while a query is active. Keep keyboard focus through this reparenting.
    let query_id = if query_key=="emoji-main-query" { super::query_id(ui) }
        else { ui.scope_id().with(query_key) };
    let fade = crate::ui::power::interface_duration(ui.ctx(), 0.200);
    let back = ui
        .ctx()
        .animate_bool_with_time(query_id.with("arrow"), old_group.is_some(), fade);
    for (alpha, name, bytes, color) in [
        (
            back,
            "userpic-search-back",
            crate::ui::channel_tools::resource!("emoji/emoji_back"),
            "menuIconFg",
        ),
        (
            1. - back,
            "emoji-search",
            crate::ui::channel_tools::resource!("emoji/emoji_search_input"),
            "emojiIconFg",
        ),
    ] {
        if alpha > 0. {
            let symbol = crate::ui::assets::load_adaptive_mask(ui.ctx(), name, bytes);
            crate::ui::paint_icon(
                ui.painter(),
                &symbol,
                Rect::from_center_size(
                    button.center() + egui::vec2(2., 0.),
                    Vec2::splat(24. * alpha),
                ),
                palette_color(color).gamma_multiply(alpha),
            );
        }
    }
    if ui
        .interact(button, query_id.with("back"), Sense::click())
        .clicked()
        && state.group.take().is_none()
    {
        ui.memory_mut(|mem| mem.request_focus(query_id));
    }

    let typing = !state.query.is_empty();
    let groups_opacity = ui
        .ctx()
        .animate_bool_with_time(query_id.with("groups"), !typing, fade);
    let count = groups.len();
    // GroupsStrip starts at iconPosition.x + icon.width + defaultFieldWidth.
    let field_and_icon = if query_key == "send-effects-filter" { 119. } else { 134. };
    let width = (count as f32 * 30.).min((search.width() - field_and_icon).max(0.));
    let reserved = if typing { 33. } else { width };
    let field = Rect::from_min_max(
        search.min + egui::vec2(35., 6.),
        search.max - egui::vec2(reserved + 8., 5.),
    );
    // The parent owns the full search row. A manual field must not also move
    // the scroll cursor, or GIFs and sticker results start a second row lower.
    let mut changed = ui
        .place(
            field,
            egui::TextEdit::singleline(&mut state.query)
                .id(query_id)
                .frame(egui::Frame::NONE)
                .hint_text("Поиск"),
        )
        .changed();
    let cancel = Rect::from_min_size(search.right_top() - egui::vec2(33., 0.), Vec2::splat(33.));
    let shown = ui.ctx().animate_bool_with_time(
        query_id.with("cancel"),
        typing,
        crate::ui::power::interface_duration(ui.ctx(), 0.150),
    );
    if shown > 0. {
        paint_cancel(
            ui,
            cancel,
            shown,
            state.loading.or_else(||state.avatar.as_ref().and_then(|r| r.loading)),
        );
    }
    if typing
        && ui
            .interact(cancel, query_id.with("clear"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    {
        state.query.clear();
        changed = true;
        ui.memory_mut(|mem| mem.request_focus(query_id));
    }
    if changed {
        state.group = None;
    }
    if width > 0. && groups_opacity > 0. {
        let strip = Rect::from_min_size(
            search.right_top() - egui::vec2(width, 0.),
            egui::vec2(width, 33.),
        );
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(strip));
        row.shrink_clip_rect(strip);
        row.multiply_opacity(groups_opacity);
        if typing {
            row.disable();
        }
        row.spacing_mut().item_spacing = Vec2::ZERO;
        egui::ScrollArea::horizontal()
            .id_salt("photo-emoji-groups")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .auto_shrink([false, true])
            .show(&mut row, |ui| {
                let start = ui.next_widget_position();
                ui.allocate_space(egui::vec2(30. * groups.len() as f32, 33.));
                for (index, group) in groups.iter().enumerate() {
                    let rect = Rect::from_min_size(
                        start + egui::vec2(index as f32 * 30., 0.),
                        egui::vec2(30., 32.),
                    );
                    let option = ui
                        .interact(rect, query_id.with(group.id), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let selected = state.group == Some(index);
                    if selected {
                        ui.painter().circle_filled(
                            rect.center(),
                            13.,
                            palette_color("windowBgRipple"),
                        );
                    }
                    let art = Rect::from_center_size(rect.center(), Vec2::splat(22.));
                    let tint = palette_color(if selected {
                        "emojiSubIconFgActive"
                    } else {
                        "emojiIconFg"
                    });
                    let drawn = group
                        .icon
                        .as_ref()
                        .is_some_and(|item| media.paint_photo_group(ui, item, art, tint));
                    if !drawn
                        && (group.icon.is_none() || media.preview_failed(group.id))
                        && let Some(index) = group
                            .emoticons
                            .iter()
                            .find_map(|s| emoji::find(s).map(|e| e.index))
                    {
                        emoji::paint_emoji(ui.painter(), index, art.shrink(2.), Color32::WHITE);
                    }
                    if option.clicked() || option.secondary_clicked() {
                        state.group = Some(index);
                        state.query.clear();
                        option.scroll_to_me(None);
                    }
                }
            });
    }
    changed || old_group != state.group
}

#[cfg(test)]
#[test]
fn avatar_search_normalizes_alts_and_keeps_document_order() {
    let (keys, _) = search_keys(
        &["🕊️".into(), "🏳".into(), "🏴‍☠️".into(), "👍🏽".into()],
        &Words::default(),
        &[],
        false,
    );
    let entry = |id, alt: &str| {
        let mut item = crate::telegram::stickers::test_item(id);
        item.emoji = alt.into();
        item
    };
    let recent = [entry(7, "🕊")];
    let installed = [
        entry(7, "🕊️"),
        entry(1, "🐸"),
        entry(4, "🏳️"),
        entry(2, "🏴‍☠"),
        entry(12, "👍"),
        entry(11, "👍🏽"),
    ];
    let cloud = [entry(4, "🏳️"), entry(9, "🏴"), entry(9, "🏴")];
    let rows = ordered_items(&keys, recent.iter().chain(&installed), &cloud, 256);
    assert_eq!(
        rows.iter().map(|item| item.doc.id()).collect::<Vec<_>>(),
        [7, 4, 2, 12, 11, 9]
    );
}

#[cfg(test)]
#[test]
fn avatar_query_separates_prefix_keys_from_exact_cloud_terms() {
    let words=Words::from([
        ("котик".into(), vec!["🐈".into()]),
        ("скот".into(), vec!["🐄".into()]),
        ("кот".into(), vec!["🐱".into(), "😺".into(), "🐱".into()]),
    ]);
    let recent = [emoji::index_of("😺").unwrap()];
    let query = ["КОТ".to_owned()];
    assert_eq!(search_keys(&query, &words, &recent, false).1, "😺🐱🐈");
    assert_eq!(search_keys(&query, &words, &recent, true).1, "😺🐱");
    let terms = (0..48)
        .map(|id| emoji::text(id).unwrap().to_owned())
        .collect::<Vec<_>>();
    let exact = search_keys(&terms, &Words::default(), &[], true).1;
    assert_eq!(exact, terms[..32].concat());
}

#[cfg(test)]
#[test]
fn avatar_search_rebuilds_after_catalog_and_earlier_sets_arrive() {
    use crate::telegram::stickers::Page;
    let ctx = egui::Context::default();
    let mut panel = EmojiPanelState::default();
    panel.avatar_search = Some(EmojiSearch {
        query: "кот".into(),
        ..Default::default()
    });
    let draw = |panel: &mut EmojiPanelState| {
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let search = panel.avatar_search.as_mut().unwrap();
            update_avatar_search(ui, search, &panel.words, &[], &[], &mut panel.media, false,None);
        });
        output.textures_delta.clear();
        panel
            .avatar_search
            .as_ref()
            .unwrap()
            .avatar
            .as_ref()
            .unwrap()
            .local
            .iter()
            .map(|item| item.doc.id())
            .collect::<Vec<_>>()
    };
    assert!(draw(&mut panel).is_empty());
    let mut cat = crate::telegram::stickers::test_item(4);
    cat.emoji = "🐈".into();
    panel
        .media
        .page(Shelf::GroupPhoto, Ok(Page::Items(vec![cat.clone()])));
    assert!(draw(&mut panel).is_empty());
    panel.set_catalog(Words::from([("котик".into(), vec!["🐈".into()])]), vec![], vec![]);
    assert_eq!(draw(&mut panel), [4]);
    panel.avatar_search.as_mut().unwrap().search =
        vec![crate::telegram::stickers::test_item(7), cat];
    assert_eq!(draw(&mut panel), [4, 7]);
    panel.media.invalidate(Shelf::GroupPhoto);
    assert_eq!(draw(&mut panel), [7, 4]);
    let featured = Shelf::Set(42, 0);
    let mut item = crate::telegram::stickers::test_item(12);
    item.emoji = "🐈".into();
    panel.media.page(
        Shelf::FeaturedEmoji,
        Ok(Page::FeaturedEmoji(vec![featured])),
    );
    panel.media.page(featured, Ok(Page::Items(vec![item])));
    assert_eq!(draw(&mut panel), [12, 7, 4]);
    panel.media.only_added = true;
    assert_eq!(draw(&mut panel), [7, 4]);
}

#[cfg(test)]
#[test]
fn photo_groups_stay_selectable_and_back_clears_the_filter() {
    use egui::{Event, Modifiers, PointerButton};
    let ctx = egui::Context::default();
    crate::ui::theme::install_theme(&ctx);
    let groups = [1, 2, 3, 4].map(|id| IconGroup {
        id,
        title: String::new(),
        icon: None,
        emoticons: vec!["🐈".into()],
    });
    let mut state = EmojiSearch::default();
    let mut media = Library::default();
    let mut draw = |events| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(802., 656.))),
                events,
                ..Default::default()
            },
            |ui| {
                let mut body = Rect::from_min_size(egui::pos2(228., 398.), egui::vec2(346., 162.));
                photo_search(ui, &mut state, &groups, &mut media, &mut body);
            },
        );
        out.textures_delta.clear();
        state.group
    };
    draw(vec![]);
    draw(vec![]);
    for (x, button, expected) in [
        (491., PointerButton::Primary, Some(1)),
        (521., PointerButton::Secondary, Some(2)),
        (252., PointerButton::Primary, None),
    ] {
        let pos = egui::pos2(x, 423.);
        for pressed in [true, false] {
            let actual = draw(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
            if !pressed {
                assert_eq!(actual, expected);
            }
        }
    }
}

pub(super) fn search_shortcuts(
    ui:&mut egui::Ui, media:&mut Library, width:f32,
    packs:&[IconPack], selected:Option<Shelf>, main:bool,
)->Option<Option<Shelf>> {
    Grid {ui,media,width,stickers:false,selected:&mut None,status:None}.shortcut_bar(packs,selected,main)
}

pub(super) fn sticker_shortcuts(ui:&mut egui::Ui,media:&mut Library,width:f32,packs:&[IconPack],selected:Option<Shelf>,chat:Option<i64>)->Option<Option<Shelf>>{
    let toggle=Grid{ui,media,width,stickers:true,selected:&mut None,status:None}.shortcut_bar(packs,selected,true);
    if let Some(pack)=selected.and_then(|key|packs.iter().find(|p|shelf(p)==key)){
        let bottom=ui.next_widget_position().y;
        let r=Rect::from_min_size(egui::pos2(ui.next_widget_position().x,bottom-33.),egui::vec2(width,33.));
        if let Some(chat) = chat { super::packs::search_title(ui,r,pack,chat); }
        else { super::grid::header(ui,r,&pack.set.title); }
    }
    toggle
}
pub(super) fn status_results(ui:&mut egui::Ui, media:&mut Library, width:f32, 
    selection:&mut status::Selection, search:&mut EmojiSearch){
    let mut grid=Grid{ui,media,width,stickers:false,selected:&mut None,status:Some(selection)};
    grid.results(search);
}

struct Grid<'a> {
    ui: &'a mut egui::Ui,
    media: &'a mut Library,
    width: f32,
    stickers: bool,
    selected: &'a mut Option<EmojiChoice>,
    status: Option<&'a mut status::Selection>,
}
impl Grid<'_> {
    fn results(&mut self, state: &mut EmojiSearch) {
        let Some(results) = &mut state.avatar else {
            return;
        };
        if let Some(key) = state.pack {
            self.media.request(key);
        }
        let duration = crate::ui::power::interface_duration(self.ui.ctx(), 0.100);
        let t = results.transition.and_then(|(old, start)| {
            let progress = start.elapsed().as_secs_f32() / duration;
            (duration > 0. && progress < 1.)
                .then(|| (old, 0.5 - 0.5 * (std::f32::consts::PI * progress).cos()))
        });
        let start = self.ui.next_widget_position();
        let clip = Rect::from_min_size(
            start,
            egui::vec2(
                self.width,
                self.ui.clip_rect().height().max(1.)
                    + (self.ui.clip_rect().top() - start.y).max(0.),
            ),
        );
        let mut draw = |pack: Option<Shelf>, offset: f32, alpha: f32, enabled: bool| {
            let mut child = self.ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("avatar-results", pack))
                    .max_rect(clip.translate(egui::vec2(0., offset))),
            );
            child.shrink_clip_rect(clip);
            child.multiply_opacity(alpha);
            if !enabled {
                child.disable();
            }
            let mut grid = Grid {
                ui: &mut child,
                width: self.width,
                media: self.media,
                stickers: false,
                selected: self.selected,
                status: self.status.as_deref_mut(),
            };
            let toggle = grid.shortcuts(&results.shortcuts, pack);
            if let Some(key) = pack {
                grid.section(key, None);
            } else {
                grid.items(&results.local, "search");
            }
            (toggle, child.min_rect().height())
        };
        let (toggle, height) = if let Some((before, progress)) = t {
            let shift = if state.pack.is_none() { -36. } else { 36. };
            draw(before, shift * progress, 1. - progress, false);
            let (_, height) = draw(state.pack, shift * (progress - 1.), progress, false);
            self.ui.ctx().request_repaint();
            (None, height)
        } else {
            results.transition = None;
            draw(state.pack, 0., 1., true)
        };
        self.ui.allocate_space(egui::vec2(self.width, height));
        if let Some(next) = toggle {
            results.transition = Some((state.pack, Instant::now()));
            state.pack = next;
            self.ui.ctx().request_repaint();
        }
    }

    fn shortcuts(&mut self,packs:&[IconPack],selected:Option<Shelf>)->Option<Option<Shelf>>{
        self.shortcut_bar(packs,selected,false)
    }

    fn shortcut_bar(&mut self, packs: &[IconPack], selected: Option<Shelf>, main:bool) -> Option<Option<Shelf>> {
        if packs.is_empty() {
            return None;
        }
        let mut toggle = None;
        let font = egui::FontId::proportional(13.);
        let heading = palette_color("emojiPanHeaderFg");
        if selected.is_some() {
            let (r, response) = self
                .ui
                .allocate_exact_size(egui::vec2(self.width, 36.), Sense::click());
            let back = crate::ui::assets::load_adaptive_mask(
                self.ui.ctx(),
                "userpic-search-back",
                crate::ui::channel_tools::resource!("emoji/emoji_back"),
            );
            crate::ui::paint_icon(
                self.ui.painter(),
                &back,
                Rect::from_min_size(r.min + egui::vec2(11., 6.), Vec2::splat(24.)),
                palette_color(if response.hovered() {
                    "windowFg"
                } else {
                    "menuIconFg"
                }),
            );
            self.ui.painter().text(
                r.left_center() + egui::vec2(46., 0.),
                egui::Align2::LEFT_CENTER,
                crate::telegram::settings_security::labels::tr("lng_search_back_to_results","Назад к поиску"),
                font.clone(),
                heading,
            );
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                toggle = Some(None);
            }
        }
        let left = if self.status.is_some() { 15. } else if main {14.} else { 13. };
        let (row, _) = self
            .ui
            .allocate_exact_size(egui::vec2(self.width, 78.), Sense::hover());
        let mut strip = self.ui.new_child(egui::UiBuilder::new().max_rect(row));
        strip.shrink_clip_rect(row);
        egui::ScrollArea::horizontal()
            .id_salt("avatar-shortcuts")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(&mut strip, |ui| {
                let start = ui.next_widget_position();
                ui.allocate_space(egui::vec2(20. + 76. * packs.len() as f32, 78.));
                for (i, pack) in packs.iter().enumerate() {
                    let key = shelf(pack);
                    let r = Rect::from_min_size(
                        start + egui::vec2(left + i as f32 * 76., 0.),
                        egui::vec2(70., 78.),
                    );
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let resp = ui
                        .interact(r, ui.scope_id().with(key), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if main{super::packs::shortcut(ui,&resp,pack);}
                    if selected==Some(key)||resp.hovered(){
                        ui.painter().rect_filled(r,8.,palette_color("windowBgOver"));
                    }
                    if resp.clicked() {
                        toggle = Some((selected != Some(key)).then_some(key));
                    }
                    let first = self
                        .media
                        .items(key)
                        .and_then(|items| items.first())
                        .cloned();
                    if let Some(item) = first.as_ref().or(pack.cover.as_ref()) {
                        self.media.paint_preview(
                            ui,
                            item,
                            Rect::from_min_size(r.min + egui::vec2(14., 8.), Vec2::splat(42.)),
                            false,
                            palette_color("windowFg"),
                        );
                    } else {
                        self.media.request(key);
                    }
                    let title = crate::ui::chats::ellipsize(ui, &pack.set.title, font.clone(), 60.);
                    ui.painter().text(
                        r.center_top() + egui::vec2(0., 55.),
                        egui::Align2::CENTER_TOP,
                        title,
                        font.clone(),
                        palette_color("windowFg"),
                    );
                }
            });
        let caption = selected
            .and_then(|key| packs.iter().find(|p| shelf(p) == key))
            .map_or_else(
                || "Результаты поиска".to_owned(),
                |p| if self.stickers{
                    crate::telegram::settings_security::labels::counted("lng_stickers_count",p.set.count.max(0) as usize,["{count} стикер","{count} стикера","{count} стикеров"])
                }else{format!("{} эмодзи", p.set.count)},
            );
        let (r, _) = self.ui.allocate_exact_size(
            egui::vec2(self.width, if selected.is_some() { 33. }else if main&&self.stickers {24.} else { 20. }),
            Sense::hover(),
        );
        self.ui.painter().text(
            r.left_top() + egui::vec2(left, if selected.is_some() { 10. } else { 3. }),
            egui::Align2::LEFT_TOP,
            caption,
            if self.status.is_some() || main { crate::ui::theme::semibold(13.) } else { font },
            heading,
        );
        toggle
    }
    fn section(&mut self, key: Shelf, title: Option<&str>) {
        if let Some(title) = title {
            let (r, _) = self
                .ui
                .allocate_exact_size(egui::vec2(self.width, 32.), Sense::hover());
            if self.ui.is_rect_visible(r) {
                self.ui.painter().text(
                    r.left_center() + egui::vec2(12., 0.),
                    egui::Align2::LEFT_CENTER,
                    title,
                    egui::FontId::proportional(13.),
                    palette_color("emojiPanHeaderFg"),
                );
            }
        }
        let count = self.media.items(key).map(|items| items.len());
        let cell = self.cell();
        let columns = self.columns();
        for row in 0..count.map_or(1, |n| n.div_ceil(columns)) {
            let (r, _) = self
                .ui
                .allocate_exact_size(egui::vec2(self.width, cell.y), Sense::hover());
            if !self.ui.is_rect_visible(r) {
                continue;
            }
            let Some(items) = self.media.items(key) else {
                self.media.request(key);
                continue;
            };
            let start = row * columns;
            let visible = items[start..items.len().min(start + columns)].to_vec();
            self.row(&visible, r, (key, row));
        }
    }
    fn columns(&self) -> usize {
        if self.status.is_some(){return status::columns(self.width);}
        ((self.width - 14.) / if self.stickers { 65. } else { REACTION_CELL })
            .floor()
            .max(1.) as usize
    }
    fn cell(&self) -> Vec2 {
        if self.status.is_some(){return status::size(self.width);}
        let width = (self.width - 14.) / self.columns() as f32;
        Vec2::splat(if self.stickers { width } else { width.floor() })
    }
    fn items(&mut self, items: &[Item], kind: &str) {
        for (j, row) in items.chunks(self.columns()).enumerate() {
            let (r, _) = self
                .ui
                .allocate_exact_size(egui::vec2(self.width, self.cell().y), Sense::hover());
            if self.ui.is_rect_visible(r) {
                self.row(row, r, (kind, j));
            }
        }
    }
    fn row(&mut self, items: &[Item], r: Rect, key: impl std::hash::Hash + std::fmt::Debug) {
        let cell = self.cell();
        let id = self.ui.scope_id().with(key);
        if let Some(selection)=self.status.as_deref_mut(){
            for (i,item) in items.iter().enumerate(){
                status::tile(self.ui,self.media,r,id.with(i),i,Some((crate::telegram::emoji_status::Choice::document(item.doc.id()), item)),selection);
            }
            return;
        }
        for (i, item) in items.iter().enumerate() {
            let left = ((self.width - self.columns() as f32 * cell.x) / 2.).floor()
                + if self.stickers { 0. } else { 1. };
            let tile = Rect::from_min_size(r.min + egui::vec2(left + i as f32 * cell.x, 0.), cell);
            let id = id.with(item.doc.id());
            let clicked = if self.stickers {
                let resp = self
                    .ui
                    .interact(tile, id.with(i), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.hovered() {
                    self.ui
                        .painter()
                        .rect_filled(tile, 8., palette_color("windowBgOver"));
                }
                self.media.paint_preview(
                    self.ui,
                    item,
                    tile.shrink(3.),
                    crate::ui::power::effective(self.ui.ctx()).panel_stickers,
                    Color32::WHITE,
                );
                resp.clicked()
            } else {
                let response = self
                    .ui
                    .interact(tile, id.with(i), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                self.media.paint_preview(
                    self.ui,
                    item,
                    Rect::from_center_size(tile.center(), Vec2::splat(EMOJI_SIZE_LARGE)),
                    false,
                    palette_color("windowFg"),
                );
                response.clicked()
            };
            if clicked {
                *self.selected = Some(EmojiChoice::Custom(item.clone()));
            }
        }
    }
}
