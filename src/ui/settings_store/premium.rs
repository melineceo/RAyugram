use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2};

use super::super::theme::{color, semibold};
use super::artwork::{
    Cover, FeatureIcon, draw_cover, feature_row, layout_description, masks, pill,
};
use super::{Query, RAyugramApp, Request, SettingsPage, carousel, is_premium, load_or_retry, price};
use crate::telegram::store_settings::promo_labels::NEW_BADGE;

struct Feature {
    title: &'static str,
    about: &'static str,
    icon: FeatureIcon,
    icon_key: &'static str,
}

macro_rules! feature {
    ($title:literal, $about:literal, $icon:literal) => {
        Feature {
            title: $title,
            about: $about,
            icon: FeatureIcon::Png(masks!($icon)),
            icon_key: $icon,
        }
    };
}

macro_rules! svg_icon {
    ($icon:literal) => {
        include_bytes!(concat!(
            "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/", $icon, ".svg"
        ))
        .as_slice()
    };
}

macro_rules! svg_feature {
    ($title:literal, $about:literal, $icon:literal) => {
        Feature {
            title: $title,
            about: $about,
            icon: FeatureIcon::Svg(svg_icon!($icon)),
            icon_key: $icon,
        }
    };
}

fn feature(id: &str) -> Option<Feature> {
    Some(match id {
        "stories" => feature!(
            "Истории",
            "Публикация без лимитов, приоритетный показ, режим инкогнито, сохранение истории просмотров и многое другое.",
            "settings/stories"
        ),
        "more_upload" => feature!(
            "Безлимитное хранилище",
            "Загрузка файлов размером до 4 ГБ, объём облачного хранилища не ограничен.",
            "settings/premium/files"
        ),
        "double_limits" => feature!(
            "Удвоенные лимиты",
            "До 1000 каналов, 30 папок, 10 закреплённых чатов, 20 публичных ссылок, 4 аккаунтов и многое другое.",
            "settings/premium/double"
        ),
        "business" => feature!(
            "Telegram для бизнеса",
            "Дополнительные возможности для владельцев бизнеса, включая адрес, часы работы и быстрые ответы.",
            "settings/premium/market"
        ),
        "last_seen" => feature!(
            "Время захода",
            "Просмотр времени захода и прочтения при скрытии своих.",
            "settings/premium/lastseen"
        ),
        "voice_to_text" => feature!(
            "Распознавание голоса",
            "Мгновенная расшифровка входящих голосовых сообщений.",
            "settings/premium/voice"
        ),
        "faster_download" => feature!(
            "Ускоренная загрузка",
            "Скачивание фото, видео и других файлов без ограничения скорости.",
            "settings/premium/speed"
        ),
        "translations" => feature!(
            "Перевод в реальном времени",
            "Динамический перевод сообщений на иностранных языках в чатах и каналах.",
            "settings/premium/translations"
        ),
        "animated_emoji" => feature!(
            "Анимированные эмодзи",
            "Отправка анимированных эмодзи из разных наборов в любые чаты.",
            "settings/emoji"
        ),
        "emoji_status" => feature!(
            "Эмодзи-статусы",
            "Возможность установить рядом с именем один из тысяч эмодзи в качестве статуса.",
            "settings/premium/status"
        ),
        "saved_tags" => feature!(
            "Теги в Избранном",
            "Добавление тегов к сообщениям в Избранном для быстрого поиска.",
            "settings/premium/tags"
        ),
        "peer_colors" => Feature {
            title: "Цвета имени и профиля",
            about: "Выбор цвета и фонового эмодзи для Вашего профиля и ответов на Ваши сообщения.",
            icon: FeatureIcon::Svg(include_bytes!(
                "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/settings/premium/peer_colors.svg"
            )),
            icon_key: "settings/premium/peer_colors",
        },
        "wallpapers" => feature!(
            "Обои для Вас и собеседника",
            "Возможность установить обои в личном чате для себя и собеседника.",
            "settings/photo"
        ),
        "profile_badge" => feature!(
            "Значок подписчика",
            "Эксклюзивный значок Premium-подписчика рядом с именем.",
            "settings/premium/star"
        ),
        "message_privacy" => feature!(
            "Ограничение сообщений",
            "Возможность ограничить входящие сообщения или сделать их платными.",
            "settings/premium/privacy"
        ),
        "advanced_chat_management" => feature!(
            "Управление чатами",
            "Папка по умолчанию. Автоархивирование и скрытие новых чатов с неконтактами.",
            "settings/chat"
        ),
        "no_ads" => feature!(
            "Отключение рекламы",
            "Скрытие рекламы в публичных каналах, размещённой через платформу Telegram.",
            "settings/premium/channels_off"
        ),
        "infinite_reactions" | "unique_reactions" => feature!(
            "Реакции без границ",
            "Несколько реакций на сообщение и неограниченный выбор эмодзи.",
            "settings/premium/like"
        ),
        "animated_userpics" => feature!(
            "Активные видеоаватары",
            "Видеоаватары как способ самовыражения. Проигрываются в чатах и списке чатов.",
            "settings/premium/play"
        ),
        "premium_stickers" => feature!(
            "Эксклюзивные стикеры",
            "Большие стикеры с уникальной анимацией. Коллекция регулярно пополняется.",
            "settings/stickers"
        ),
        "effects" => feature!(
            "Эффекты в сообщениях",
            "Более 500 анимированных эффектов для личных сообщений.",
            "settings/premium/effects"
        ),
        "todo" => svg_feature!(
            "Списки задач",
            "Быстрый и эффективный способ планировать и отслеживать задачи.",
            "settings/premium/checklist"
        ),
        "no_forwards" => svg_feature!(
            "Запрет пересылки",
            "Управляйте возможностью пересылать сообщения из личных чатов.",
            "menu/share_off"
        ),
        "ai_compose" => Feature {
            title: "Возможности ИИ",
            about: "Перевод и изменение стилистики Ваших сообщений и целых чатов.",
            icon: FeatureIcon::SvgLayers([
                svg_icon!("chat/ai_letters"),
                svg_icon!("chat/ai_star1"),
                svg_icon!("chat/ai_star2"),
            ]),
            icon_key: "settings/premium/ai_compose",
        },
        "rich_formatting" => svg_feature!(
            "Расширенное форматирование",
            "Заголовки, таблицы, ИИ-тексты и вставка медиафайлов в сообщениях.",
            "settings/premium/rich"
        ),
        _ => return None,
    })
}

pub(super) const ORDER: &[&str] = &[
    "stories",
    "more_upload",
    "double_limits",
    "last_seen",
    "voice_to_text",
    "faster_download",
    "translations",
    "animated_emoji",
    "emoji_status",
    "saved_tags",
    "wallpapers",
    "profile_badge",
    "message_privacy",
    "advanced_chat_management",
    "no_ads",
    "infinite_reactions",
    "animated_userpics",
    "premium_stickers",
    "business",
    "effects",
    "ai_compose",
    "rich_formatting",
];

pub fn premium(ui: &mut egui::Ui, app: &mut RAyugramApp, top: f32) {
    let active = is_premium(app);
    let data = app.store_settings.premium.as_ref();
    let (about, links) = if app.ayu.local_premium && !active {
        ("Telegram Premium включён локально в AyuGram.", &[][..])
    } else if active {
        let text = data.map_or("", |data| &data.status);
        (
            if text.is_empty() {
                "Ваша подписка активна."
            } else {
                text
            },
            data.map_or(&[][..], |data| data.status_links.as_slice()),
        )
    } else {
        (
            "Поддержите Telegram и откройте дополнительные возможности.",
            &[][..],
        )
    };
    draw_cover(
        ui,
        Cover::Premium { top },
        "Telegram Premium",
        about,
        links,
        app.store_settings.premium_feature.is_some(),
    );
    if app.store_settings.premium.is_none() {
        load_or_retry(ui, app, Query::Premium, Request::Premium);
        return;
    }
    if !active {
        offers(ui, app, "settings");
    }
    // TopTransitionSkip() * 2 in SetupSubscriptionOptions.
    ui.add_space(14.0);
    let data = app
        .store_settings
        .premium
        .as_ref()
        .expect("premium data after the loading branch");
    let keys: Vec<_> = if data.features.is_empty() {
        ORDER.to_vec()
    } else {
        data.features.iter().map(String::as_str).collect()
    };
    let features: Vec<_> = keys
        .into_iter()
        .filter_map(|key| feature(key).map(|feature| (key, feature)))
        .collect();
    let mut open = None;
    for (index, (key, feature)) in features.iter().enumerate() {
        let (title, about) = data.labels.row(key, (feature.title, feature.about));
        let new = matches!(*key, "ai_compose" | "rich_formatting")
            .then(|| data.labels.text(NEW_BADGE, "НОВОЕ"));
        let row = feature_row(
            ui,
            title,
            about,
            feature.icon_key,
            feature.icon,
            index as f32 / features.len().saturating_sub(1).max(1) as f32,
            new,
        );
        crate::ui::settings_search::highlight(ui, feature.title, row.rect);
        if row.clicked() {
            open = Some((*key).to_owned());
        }
    }
    ui.add_space(6.); // settingsPremiumRowAboutPadding.bottom
    if let Some(key) = open {
        app.store_settings.premium_feature = Some(key);
    }
    if let Some(key) = app.store_settings.premium_feature.clone() {
        let labels = data.labels.clone();
        let slides: Vec<_> = features.into_iter()
            .filter(|(key, _)| !matches!(*key, "stories" | "double_limits" | "business"))
            .map(|(key, feature)| {
                let (title, about) = labels.row(key, (feature.title, feature.about));
                carousel::Slide { key: key.to_owned(), title, about }
            })
            .collect();
        let close = match key.as_str() {
            "stories" | "double_limits" | "business" => list_for_feature(ui, app, &key),
            _ if slides.iter().any(|slide| slide.key == key) => {
                carousel::show(ui, app, &key, &slides, !active)
            }
            _ => true,
        };
        if close {
            app.store_settings.close_preview();
        }
    }
}

fn list_for_feature(ui: &egui::Ui, app: &RAyugramApp, key: &str) -> bool {
    let url = (!is_premium(app))
        .then(|| {
            app.store_settings
                .premium
                .as_ref()
                .filter(|data| !data.purchase_blocked)
                .and_then(|data| data.subscribe_url(None, key))
        })
        .flatten();
    match key {
        "stories" => stories_preview(ui, url.as_deref()),
        "double_limits" => limits_preview(ui, app.store_settings.premium.as_ref(), url.as_deref()),
        "business" => super::business::preview(ui, app, url.as_deref()),
        _ => true,
    }
}

const STORY_FEATURES: &[Feature] = &[
    feature!(
        "Приоритетный показ",
        "Больше просмотров за счёт показа Ваших историй в начале списка.",
        "settings/premium/stories_order"
    ),
    feature!(
        "Режим инкогнито",
        "Возможность просматривать истории анонимно.",
        "menu/stealth"
    ),
    feature!(
        "Сохранение истории просмотров",
        "Доступ к списку просмотревших — даже если история истекла.",
        "menu/show_in_chat"
    ),
    feature!(
        "Выбор срока показа*",
        "Возможность изменить срок показа истории — например, на 6 или 48 часов.",
        "settings/premium/timer"
    ),
    feature!(
        "Сохранение историй",
        "Возможность скачивать истории, не защищённые от копирования.",
        "menu/download"
    ),
    feature!(
        "Более длинные подписи*",
        "В 10 раз больше знаков в подписях к историям — до 2048.",
        "settings/premium/stories_caption"
    ),
    feature!(
        "Ссылки и форматирование*",
        "Ссылки и форматирование текста в подписях к историям.",
        "menu/links_profile"
    ),
];

fn stories_preview(ui: &egui::Ui, subscribe_url: Option<&str>) -> bool {
    list_preview(ui, "Истории", subscribe_url, |ui, width| {
        for (index, feature) in STORY_FEATURES.iter().enumerate() {
            outline_list_item(
                ui,
                width,
                feature.title,
                feature.about,
                feature.icon_key,
                feature.icon,
                index as f32 / (STORY_FEATURES.len() - 1) as f32,
            );
        }
        ui.add_space(8.0);
        super::super::appearance::divider_text(
            ui,
            "* Доступно при публикации историй в Telegram для iOS и Android.",
        );
    })
}

pub(super) fn outline_list_item(
    ui: &mut egui::Ui,
    width: f32,
    title: &str,
    description: &str,
    name: &'static str,
    source: FeatureIcon,
    progress: f32,
) {
    let about = layout_description(ui, description, 86.0);
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, 32.0 + about.size().y), Sense::hover());
    if !ui.is_rect_visible(row) {
        return;
    }
    ui.painter().text(
        row.left_top() + egui::vec2(62.0, 13.0),
        Align2::LEFT_TOP,
        title,
        semibold(13.0),
        color("windowBoldFg"),
    );
    ui.painter().galley(
        row.left_top() + egui::vec2(62.0, 32.0),
        about,
        egui::Color32::PLACEHOLDER,
    );
    let icon = source.texture(ui, name);
    let tint = [
        color("premiumButtonBg1"),
        color("premiumButtonBg2"),
        color("premiumButtonBg3"),
        color("premiumIconBg1"),
    ];
    let stage = progress * 3.0;
    let from = stage.floor() as usize;
    let ink = tint[from].lerp_to_gamma(tint[(from + 1).min(3)], stage.fract());
    super::super::paint_icon(
        ui.painter(),
        &icon,
        Rect::from_min_size(row.left_top() + egui::vec2(20.0, 20.0), Vec2::splat(24.0)),
        ink,
    );
}

pub(super) fn list_preview(
    ui: &egui::Ui,
    title: &str,
    subscribe_url: Option<&str>,
    content: impl FnOnce(&mut egui::Ui, f32),
) -> bool {
    let screen = ui.ctx().content_rect();
    let width = (screen.width() - 16.0).min(364.0);
    let mut close = false;
    let modal = egui::Modal::new(egui::Id::unique(("premium-list-preview", title)))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6))
        .show(ui.ctx(), |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            let (header, _) = ui.allocate_exact_size(Vec2::new(width, 48.0), Sense::hover());
            ui.painter().text(
                header.left_center() + egui::vec2(24.0, 0.0),
                Align2::LEFT_CENTER,
                title,
                semibold(17.0),
                color("windowBoldFg"),
            );
            let close_rect = Rect::from_center_size(
                header.right_center() - egui::vec2(24.0, 0.0),
                Vec2::splat(40.0),
            );
            let button = ui
                .interact(close_rect, ui.scope_id().with("close"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let icon = super::super::assets::load_adaptive_mask(
                ui.ctx(),
                "premium-box-close",
                masks!("info/info_close"),
            );
            super::super::paint_icon(
                ui.painter(),
                &icon,
                Rect::from_center_size(close_rect.center(), Vec2::splat(24.0)),
                color(if button.hovered() {
                    "menuIconFgOver"
                } else {
                    "menuIconFg"
                }),
            );
            if button.clicked() {
                close = true;
            }
            let footer = if subscribe_url.is_some() { 110.0 } else { 54.0 };
            let scroll = super::super::scroll::vertical(ui, ("premium-list-scroll", title), false)
                .max_height((screen.height() - 48.0 - footer - 20.0).max(100.0))
                .auto_shrink([false, true])
                .show(ui, |ui| content(ui, width));
            super::super::scroll::overlay(ui, &scroll, super::super::scroll::Kind::Dialogs);
            if let Some(url) = subscribe_url {
                ui.add_space(8.0);
                ui.vertical_centered(|ui| {
                    if pill(
                        ui,
                        "Подключить Telegram Premium",
                        width - 32.0,
                        44.0,
                        true,
                        true,
                    )
                    .clicked()
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                });
                ui.add_space(4.0);
            }
            let (footer, _) = ui.allocate_exact_size(Vec2::new(width, 54.0), Sense::hover());
            let rect = Rect::from_center_size(
                footer.right_center() - egui::vec2(55.0, 0.0),
                Vec2::new(86.0, 40.0),
            );
            let button = ui
                .interact(rect, ui.scope_id().with("footer-close"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if button.hovered() {
                ui.painter().rect_filled(rect, 4, color("windowBgOver"));
            }
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Закрыть",
                semibold(14.0),
                color("windowActiveTextFg"),
            );
            close |= button.clicked();
        });
    close || modal.should_close()
}

fn limits_preview(
    ui: &egui::Ui,
    data: Option<&crate::telegram::store_settings::Premium>,
    url: Option<&str>,
) -> bool {
    // data_premium_limits.cpp and DoubledLimitsPreviewBox.
    let entries = [
        (
            "channels_limit",
            500,
            1000,
            "Группы и каналы",
            "До {} каналов и больших групп",
        ),
        (
            "dialogs_pinned_limit",
            5,
            10,
            "Закреплённые чаты",
            "Закрепление до {} чатов в основном списке",
        ),
        (
            "channels_public_limit",
            10,
            20,
            "Публичные ссылки",
            "Использование до {} ссылок вида t.me/username",
        ),
        (
            "saved_gifs_limit",
            200,
            400,
            "Сохранённые GIF",
            "Сохранение в избранных до {} GIF",
        ),
        (
            "stickers_faved_limit",
            5,
            10,
            "Избранные стикеры",
            "Сохранение в избранных до {} стикеров",
        ),
        (
            "about_length_limit",
            70,
            140,
            "Раздел «О себе»",
            "Больше знаков и использование любых ссылок",
        ),
        (
            "caption_length_limit",
            1024,
            2048,
            "Подписи",
            "Больше знаков в подписях к фото и видео",
        ),
        (
            "dialog_filters_limit",
            10,
            30,
            "Папки с чатами",
            "До {} папок для сортировки чатов",
        ),
        (
            "dialog_filters_chats_limit",
            100,
            200,
            "Вместимость папок с чатами",
            "До {} чатов в каждой папке",
        ),
        ("", 100, 200, "Аккаунты", "Подключение до {} аккаунтов"),
        (
            "recommended_channels_limit",
            10,
            100,
            "Похожие каналы",
            "Просмотр до {} похожих каналов",
        ),
    ];
    list_preview(ui, "Удвоенные лимиты", url, |ui, width| {
        for (index, (key, basic, premium, title, about)) in entries.into_iter().enumerate() {
            let value = |suffix, fallback| {
                data.and_then(|v| v.limits.get(&format!("{key}_{suffix}")))
                    .copied()
                    .unwrap_or(fallback)
            };
            let basic = value("default", basic);
            let premium = value("premium", premium);
            let about = layout_description(ui, &about.replace("{}", &premium.to_string()), 48.0);
            let (row, _) =
                ui.allocate_exact_size(Vec2::new(width, 81.0 + about.size().y), Sense::hover());
            if !ui.is_rect_visible(row) {
                continue;
            }
            ui.painter().text(
                row.left_top() + egui::vec2(24.0, 13.0),
                Align2::LEFT_TOP,
                title,
                semibold(13.0),
                color("windowBoldFg"),
            );
            ui.painter().galley(
                row.left_top() + egui::vec2(24.0, 33.0),
                about,
                egui::Color32::PLACEHOLDER,
            );
            let bar = Rect::from_min_size(
                egui::pos2(row.left() + 18.0, row.bottom() - 38.0),
                Vec2::new(width - 36.0, 28.0),
            );
            ui.painter().rect_filled(bar, 5, color("windowBgOver"));
            let premium_bar =
                Rect::from_min_max(egui::pos2(bar.center().x, bar.top()), bar.right_bottom());
            ui.painter().rect_filled(
                premium_bar,
                egui::CornerRadius {
                    nw: 0,
                    sw: 0,
                    ne: 5,
                    se: 5,
                },
                super::artwork::feature_gradient(1.0 - index as f32 / (entries.len() - 1) as f32),
            );
            for (section, label, value) in [
                (
                    Rect::from_min_max(bar.min, egui::pos2(bar.center().x, bar.bottom())),
                    "Бесплатно",
                    basic,
                ),
                (premium_bar, "С Premium", premium),
            ] {
                ui.painter().text(
                    section.left_center() + egui::vec2(11.0, 0.0),
                    Align2::LEFT_CENTER,
                    label,
                    semibold(13.0),
                    color("windowBoldFg"),
                );
                ui.painter().text(
                    section.right_center() - egui::vec2(11.0, 0.0),
                    Align2::RIGHT_CENTER,
                    value,
                    semibold(13.0),
                    color("windowBoldFg"),
                );
            }
        }
    })
}

pub fn offers(ui: &mut egui::Ui, app: &mut RAyugramApp, reference: &str) {
    let Some(data) = &app.store_settings.premium else {
        return;
    };
    if data.purchase_blocked || data.offers.is_empty() {
        return;
    }
    ui.add_space(9.);
    let mut selected = app.store_settings.subscription.min(data.offers.len() - 1);
    let monthly = data
        .offers
        .iter()
        .find(|offer| offer.months == 1 && offer.amount > 0);
    for (index, offer) in data.offers.iter().enumerate() {
        let title = offer_title(offer.months);
        let enabled = !offer.current && data.subscribe_url(Some(offer), reference).is_some();
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), 50.),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        if enabled && response.hovered() {
            ui.painter().rect_filled(rect, 0, color("windowBgOver"));
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() {
            selected = index;
        }
        let center = rect.left_center() + egui::vec2(33., 0.);
        let selected_color = color(if selected == index {
            "windowActiveTextFg"
        } else {
            "windowSubTextFg"
        });
        ui.painter()
            .circle_stroke(center, 8.5, egui::Stroke::new(1.5, selected_color));
        if selected == index {
            ui.painter().circle_filled(center, 4.8, selected_color);
        }
        let foreground = color(if enabled {
            "windowBoldFg"
        } else {
            "windowSubTextFg"
        });
        ui.painter().text(
            rect.left_top() + egui::vec2(59., 6.),
            Align2::LEFT_TOP,
            title,
            semibold(14.),
            foreground,
        );
        let cost = price(&offer.currency, offer.amount);
        let total = if offer.months > 1 {
            format!("{cost} всего")
        } else {
            cost.clone()
        };
        ui.painter().text(
            rect.left_top() + egui::vec2(59., 26.),
            Align2::LEFT_TOP,
            total,
            FontId::proportional(12.),
            color("windowSubTextFg"),
        );
        let per_month = format!(
            "{} / мес.",
            price(
                &offer.currency,
                offer.amount / i64::from(offer.months.max(1))
            )
        );
        ui.painter().text(
            rect.right_center() - egui::vec2(20., 0.),
            Align2::RIGHT_CENTER,
            per_month,
            semibold(13.),
            foreground,
        );
        if let Some(monthly) =
            monthly.filter(|monthly| monthly.currency == offer.currency && offer.months > 1)
        {
            let base = i128::from(monthly.amount) * i128::from(offer.months);
            let percent = ((base - i128::from(offer.amount)) * 100 / base).clamp(0, 99);
            if percent > 0 && rect.width() > 340. {
                ui.painter().text(
                    rect.center_top() + egui::vec2(-24., 7.),
                    Align2::CENTER_TOP,
                    format!("−{percent}%"),
                    semibold(11.),
                    color("premiumButtonBg2"),
                );
            }
        }
    }
    app.store_settings.subscription = selected;
    ui.add_space(8.);
}

fn offer_title(months: i32) -> String {
    match months {
        1 => "На месяц".into(),
        12 => "На год".into(),
        24 => "На два года".into(),
        months => format!("На {months} мес."),
    }
}

pub fn footer_height(app: &RAyugramApp, page: SettingsPage) -> f32 {
    if matches!(page, SettingsPage::Premium | SettingsPage::Business)
        && !is_premium(app)
        && app.store_settings.premium.as_ref().is_some_and(|data| {
            !data.purchase_blocked
                && data
                    .subscribe_url(data.offers.get(app.store_settings.subscription), "settings")
                    .is_some()
        })
    {
        58.
    } else {
        0.
    }
}

pub fn subscription_footer(ui: &mut egui::Ui, app: &mut RAyugramApp, page: SettingsPage) {
    if footer_height(app, page) <= 0. {
        return;
    }
    let Some(data) = &app.store_settings.premium else {
        return;
    };
    let option = data.offers.get(app.store_settings.subscription);
    let reference = if page == SettingsPage::Business {
        "business"
    } else {
        "settings"
    };
    let Some(url) = data.subscribe_url(option, reference) else {
        return;
    };
    let label = option.map_or_else(
        || "Подключить Telegram Premium".to_owned(),
        |offer| {
            let monthly = offer.amount / i64::from(offer.months.max(1));
            format!("Подключить за {} в месяц", price(&offer.currency, monthly))
        },
    );
    ui.add_space(11.);
    ui.vertical_centered(|ui| {
        if pill(
            ui,
            &label,
            (ui.available_width() - 22.).max(80.),
            44.,
            true,
            true,
        )
        .clicked()
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
    });
    ui.add_space(3.);
}
