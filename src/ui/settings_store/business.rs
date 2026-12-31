use eframe::egui;

use super::super::appearance::{
    divider_text, no_icon_settings_row, section_divider, subsection_title, toggle_row,
};
use super::artwork::{Cover, FeatureIcon, draw_cover, feature_row, masks};
use super::{
    Query, RAyugramApp, Request, field, is_premium, load_or_retry, request,
    show_error,
};
use crate::telegram::store_settings::promo_labels::PromoLabels;

pub enum Editor {
    Address(address::Draft),
    Hours(hours::Draft),
    Quick(quick::Draft),
    Introduction(intro::Draft),
    Links,
    Automation(auto::Draft),
    Bots(bots::Draft),
}

mod address;
mod audience;
mod auto;
mod bots;
pub(crate) mod header;
pub(super) mod hours;
mod intro;
pub(in crate::ui) mod picker;
mod quick;

struct Feature {
    key: &'static str,
    title: &'static str,
    about: &'static str,
    icon: [&'static [u8]; 3],
}

impl Feature {
    fn labels<'a>(&self, labels: Option<&'a PromoLabels>) -> (&'a str, &'a str) {
        let fallback = (self.title, self.about);
        labels.map_or(fallback, |labels| labels.row(self.key, fallback))
    }
}

fn business_title(labels: Option<&PromoLabels>) -> &str {
    labels.map_or("Telegram для бизнеса", |labels| {
        labels.text("lng_business_title", "Telegram для бизнеса")
    })
}

macro_rules! entry {
    ($key:literal, $title:literal, $about:literal, $icon:literal) => {
        Feature {
            key: $key,
            title: $title,
            about: $about,
            icon: masks!($icon),
        }
    };
}

const ENTRIES: &[Feature] = &[
    entry!(
        "greeting_message",
        "Приветствия",
        "Автоматические сообщения для новых клиентов.",
        "settings/premium/status"
    ),
    entry!(
        "away_message",
        "«Нет на месте»",
        "Автоматические ответы в нерабочее время.",
        "settings/premium/business/business_away"
    ),
    entry!(
        "quick_replies",
        "Быстрые ответы",
        "Заготовки ответов с медиафайлами и форматированием.",
        "settings/premium/business/business_quick"
    ),
    entry!(
        "business_hours",
        "Часы работы",
        "График работы по всем дням недели.",
        "settings/premium/business/business_hours"
    ),
    entry!(
        "business_location",
        "Адрес",
        "Геопозиция и адрес бизнеса в Вашем профиле.",
        "settings/premium/business/business_location"
    ),
    entry!(
        "business_links",
        "Ссылки на чат",
        "Ссылки для открытия чата с Вами — с подстановкой текста.",
        "settings/premium/business/business_links"
    ),
    entry!(
        "business_intro",
        "Вид нового чата",
        "Ваше сообщение и стикер на странице пустого чата с Вами.",
        "settings/premium/business/business_intro"
    ),
    entry!(
        "business_bots",
        "Чат-боты",
        "Подключение сторонних ботов для взаимодействия с клиентами.",
        "settings/premium/business/business_chatbots"
    ),
    entry!(
        "folder_tags",
        "Теги для чатов",
        "Названия папок рядом с каждым чатом в списке.",
        "settings/premium/tags"
    ),
];

fn entries(app: &RAyugramApp) -> Vec<&'static Feature> {
    app.store_settings
        .premium
        .as_ref()
        .filter(|data| !data.business_features.is_empty())
        .map(|data| {
            data.business_features
                .iter()
                .filter_map(|key| ENTRIES.iter().find(|entry| entry.key == key))
                .collect()
        })
        .unwrap_or_else(|| ENTRIES.iter().collect())
}

pub(super) fn preview(ui: &egui::Ui, app: &RAyugramApp, url: Option<&str>) -> bool {
    macro_rules! promo {
        ($path:literal) => {
            ($path, FeatureIcon::Png(masks!($path)))
        };
    }
    let entries = entries(app);
    let labels = app.store_settings.premium.as_ref().map(|promo| promo.labels.as_ref());
    super::premium::list_preview(ui, business_title(labels), url, |ui, width| {
        for (index, entry) in entries.iter().enumerate() {
            let (icon_key, source) = match entry.key {
                "business_location" => promo!("settings/premium/promo/business_location"),
                "business_hours" => promo!("settings/premium/promo/business_hours"),
                "quick_replies" => promo!("settings/premium/promo/business_quickreply"),
                "greeting_message" => (
                    "menu/welcome_message",
                    FeatureIcon::Svg(include_bytes!(
                        "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/welcome_message.svg"
                    )),
                ),
                "away_message" => promo!("settings/premium/promo/business_away"),
                "business_links" => promo!("settings/premium/promo/business_chatlink"),
                "business_intro" => promo!("settings/premium/promo/business_intro"),
                "business_bots" => promo!("settings/premium/promo/business_chatbot"),
                _ => (entry.key, FeatureIcon::Png(entry.icon)),
            };
            let (title, about) = entry.labels(labels);
            super::premium::outline_list_item(
                ui,
                width,
                title,
                about,
                icon_key,
                source,
                index as f32 / entries.len().saturating_sub(1).max(1) as f32,
            );
        }
        ui.add_space(8.0);
    })
}

pub(crate) fn check_bots_before_close(app: &mut RAyugramApp, close: bool) -> bool {
    let mut editor = app.store_settings.business_editor.take();
    let defer = match editor.as_mut() {
        Some(Editor::Bots(draft)) => draft.before_close(app, close),
        _ => false,
    };
    app.store_settings.business_editor = editor;
    defer
}

pub(crate) fn audience_overlay(root: &mut egui::Ui, app: &mut RAyugramApp) -> Option<bool> {
    let mut exit = None;
    if let Some(mut editor) = app.store_settings.business_editor.take() {
        match &mut editor {
            Editor::Bots(draft) => exit = draft.overlay(root,app),
            Editor::Automation(draft) => draft.audience_ui.overlay(root,app,&mut draft.audience,false),
            _ => {}
        }
        app.store_settings.business_editor = Some(editor);
    }
    exit
}

pub(crate) fn account_bots(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    app.store_settings.business_editor.get_or_insert_with(|| Editor::Bots(Default::default()));
    business(ui, app);
}

// Settings::Business::showFeature treats chatbots and tags separately.
// Keep a click while the initial account read is pending. Never open an
// editor from default data or let it appear after the user leaves the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Destination {
    Preview,
    Bots,
    Wait,
    Editor,
}

fn destination(key: &str, premium: bool, loaded: bool) -> Destination {
    match key {
        "business_bots" => Destination::Bots,
        "folder_tags" => Destination::Preview,
        _ if !premium => Destination::Preview,
        _ if !loaded => Destination::Wait,
        _ => Destination::Editor,
    }
}

pub(in crate::ui) fn pinned_cover(ui: &mut egui::Ui, app: &RAyugramApp) -> f32 {
    let active = is_premium(app);
    let labels = app.store_settings.premium.as_ref().map(|promo| promo.labels.as_ref());
    let (about_key, about) = if active {
        ("lng_business_unlocked", "Вы получили дополнительные возможности для бизнеса.")
    } else {
        ("lng_business_about", "Превратите свой аккаунт Telegram в бизнес-аккаунт.")
    };
    draw_cover(
        ui,
        Cover::Business,
        business_title(labels),
        labels.map_or(about, |labels| labels.text(about_key, about)),
        &[],
        app.store_settings.premium_feature.is_some(),
    );
    super::cover_height(ui)
}

pub fn business(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    let active = is_premium(app);
    if let Some(mut editor) = app.store_settings.business_editor.take() {
        editor_page(ui, app, &mut editor);
        app.store_settings.business_editor = Some(editor);
        return;
    }
    ui.add_space(16.0);
    if app.store_settings.premium.is_none() && !active {
        load_or_retry(ui, app, Query::Premium, Request::Premium);
    } else if !active {
        super::premium::offers(ui, app, "business");
    } else if app.store_settings.premium.is_none()
        && !app.store_settings.error.contains_key(&Query::Premium)
    {
        request(app, Query::Premium, Request::Premium);
    }
    if active && app.store_settings.business.is_none() {
        load_or_retry(ui, app, Query::Business, Request::Business);
    }
    let order = entries(app);
    let labels = app.store_settings.premium.as_ref().map(|promo| promo.labels.as_ref());
    let mut open = app.store_settings.business_waiting.take();
    for (i, entry) in order.iter().enumerate() {
        let (title, about) = entry.labels(labels);
        let row = feature_row(
            ui,
            title,
            about,
            entry.key,
            FeatureIcon::Png(entry.icon),
            i as f32 / order.len().saturating_sub(1).max(1) as f32,
            None,
        );
        crate::ui::settings_search::highlight(ui, entry.title, row.rect);
        if row.clicked() {
            open = Some(entry.key);
        }
    }
    if let Some(key) = open.filter(|key| order.iter().any(|entry| entry.key == *key)) {
        match destination(key, active, app.store_settings.business.is_some()) {
            Destination::Preview => app.store_settings.premium_feature = Some(key.to_owned()),
            Destination::Bots => {
                app.store_settings.business_editor = Some(Editor::Bots(bots::Draft::default()))
            }
            Destination::Wait => app.store_settings.business_waiting = Some(key),
            Destination::Editor => {
                if let Some(data) = &app.store_settings.business {
                    app.store_settings.business_editor = match key {
                        "business_location" => Some(Editor::Address(address::Draft::new(data))),
                        "business_hours" => Some(Editor::Hours(
                            app.store_settings
                                .unsaved_hours
                                .clone()
                                .unwrap_or_else(|| hours::Draft::new(data.hours.clone())),
                        )),
                        "quick_replies" => Some(Editor::Quick(quick::Draft::new(app))),
                        "business_intro" => {
                            Some(Editor::Introduction(intro::Draft::new(data.intro.clone())))
                        }
                        "business_links" => Some(Editor::Links),
                        "greeting_message" => Some(Editor::Automation(auto::Draft::greeting(data))),
                        "away_message" => Some(Editor::Automation(auto::Draft::away(data))),
                        _ => None,
                    };
                }
            }
        }
    }
    if let Some(key) = app.store_settings.premium_feature.clone()
        && order.iter().any(|entry| entry.key == key)
    {
        let labels = app
            .store_settings
            .premium
            .as_ref()
            .map(|promo| promo.labels.clone());
        let slides: Vec<_> = order
            .iter()
            .map(|entry| {
                let (title, about) = entry.labels(labels.as_deref());
                super::carousel::Slide {
                    key: entry.key.to_owned(),
                    title,
                    about,
                }
            })
            .collect();
        if super::carousel::show(ui, app, &key, &slides, !active) {
            app.store_settings.close_preview();
        }
    }
    if active && let Some(data) = &app.store_settings.business {
        section_divider(ui);
        subsection_title(ui, "Реклама в каналах");
        let mut sponsored = data.sponsored;
        if toggle_row(
            ui,
            "Показывать рекламу",
            &mut sponsored,
            !app.store_settings.pending.contains_key(&Query::Business),
        ) {
            request(
                app,
                Query::Business,
                Request::SaveBusinessSponsored(sponsored),
            );
        }
        ui.add_space(6.0);
        if super::super::appearance::divider_text_with_link(
            ui,
            "Официальная реклама в Telegram не отображается у Premium-пользователей. Вы можете включить её — например, для просмотра своих объявлений, созданных на",
            "Рекламной платформе Telegram ›",
        ) {
            ui.ctx().open_url(egui::OpenUrl::new_tab("https://ads.telegram.org/"));
        }
        show_error(ui, app, Query::Business);
        show_error(ui, app, Query::WorkHours);
        show_error(ui, app, Query::BusinessAutomation);
    }
}

pub fn go_back(app: &mut RAyugramApp) -> bool {
    if let Some(Editor::Quick(draft)) = &mut app.store_settings.business_editor
        && draft.back()
    {
        return true;
    }
    if let Some(Editor::Automation(draft)) = &mut app.store_settings.business_editor
        && draft.back()
    {
        return true;
    }
    close_editor(app)
}

pub fn close_editor(app: &mut RAyugramApp) -> bool {
    app.store_settings.business_waiting = None;
    app.store_settings.business_header = Default::default();
    match app.store_settings.business_editor.take() {
        Some(Editor::Address(draft)) => {
            address::release_picker(app);
            draft.save(app);
            true
        }
        Some(Editor::Hours(draft)) => {
            draft.save(app);
            true
        }
        Some(Editor::Automation(draft)) => {
            draft.save(app);
            true
        }
        Some(Editor::Introduction(draft)) => {
            app.store_settings.intro_sticker = None;
            app.store_settings.intro_requested = None;
            app.store_settings.intro_set = None;
            app.store_settings.pending.retain(|query, _| !matches!(query, Query::BusinessIntroSticker(_) | Query::BusinessIntroSet(_)));
            app.store_settings.error.retain(|query, _| !matches!(query, Query::BusinessIntroSticker(_) | Query::BusinessIntroSet(_)));
            draft.save(app);
            true
        }
        Some(_) => true,
        None => false,
    }
}

fn editor_page(ui: &mut egui::Ui, app: &mut RAyugramApp, editor: &mut Editor) {
    match editor {
        Editor::Address(draft) => address::show(ui, app, draft),
        Editor::Hours(draft) => hours::show(ui, app, draft),
        Editor::Quick(draft) => quick::show(ui, app, draft),
        Editor::Introduction(draft) => intro::show(ui, app, draft),
        Editor::Links => links(ui, app),
        Editor::Automation(draft) => auto::show(ui, app, draft),
        Editor::Bots(draft) => bots::show(ui, app, draft),
    }
}

fn links(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    header::show(ui, &mut app.store_settings.business_header, header::Art::Links,
        "Создавайте ссылки, чтобы клиенты могли начать чат с Вами с готовым сообщением.");
    let Some(links) = &app.store_settings.business_links else {
        load_or_retry(ui, app, Query::BusinessLinks, Request::BusinessLinks);
        return;
    };
    for link in links {
        let title = if link.title.is_empty() {
            &link.url
        } else {
            &link.title
        };
        if no_icon_settings_row(ui, title, Some(&format!("{} просмотров", link.views)), true)
            .clicked()
        {
            ui.ctx().copy_text(link.url.clone());
        }
        if !link.message.is_empty() {
            divider_text(ui, &link.message);
        }
    }
    section_divider(ui);
    subsection_title(ui, "Создать ссылку");
    field(
        ui,
        &mut app.store_settings.business_link_title,
        "Название ссылки",
        32,
        false,
    );
    ui.add_space(6.);
    field(
        ui,
        &mut app.store_settings.business_link_message,
        "Готовое сообщение",
        4096,
        true,
    );
    let enabled = !app
        .store_settings
        .pending
        .contains_key(&Query::BusinessLinks);
    if no_icon_settings_row(ui, "Создать ссылку", None, enabled).clicked() {
        let title = app.store_settings.business_link_title.clone();
        let message = app.store_settings.business_link_message.clone();
        request(
            app,
            Query::BusinessLinks,
            Request::CreateBusinessLink { title, message },
        );
    }
    show_error(ui, app, Query::BusinessLinks);
}

pub fn editor_title(app: &RAyugramApp) -> Option<&'static str> {
    Some(match app.store_settings.business_editor.as_ref()? {
        Editor::Address(_) => "Адрес",
        Editor::Hours(_) => "Часы работы",
        Editor::Quick(_) => "Быстрые ответы",
        Editor::Introduction(_) => "Вид нового чата",
        Editor::Links => "Ссылки на чат",
        Editor::Automation(draft) => draft.title(),
        Editor::Bots(_) => "Автоматизация чатов",
    })
}

#[test]
fn business_tags_always_preview_bots_always_edit_and_other_rows_wait_for_real_data() {
    for active in [false, true] {
        for ready in [false, true] {
            assert_eq!(destination("folder_tags", active, ready), Destination::Preview);
            assert_eq!(destination("business_bots", active, ready), Destination::Bots);
        }
    }
    for entry in ENTRIES.iter().filter(|item| !matches!(item.key, "business_bots" | "folder_tags")) {
        assert_eq!(destination(entry.key, false, true), Destination::Preview);
        assert_eq!(destination(entry.key, true, false), Destination::Wait);
        assert_eq!(destination(entry.key, true, true), Destination::Editor);
    }
}
