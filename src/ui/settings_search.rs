use eframe::egui::{self, Align2, FontId, Id, Rect, Sense, Vec2};

use crate::{app::RAyugramApp, ayu::settings::checks};

use super::{
    SettingsPage, appearance::paint_left_elided, assets::MenuIcon, paint_icon, theme::color,
};

#[derive(Clone, Copy)]
struct Entry {
    title: &'static str,
    path: &'static str,
    keywords: &'static str,
    page: SettingsPage,
    icon: Option<MenuIcon>,
    highlight: bool,
    ayu_id: Option<&'static str>,
    route: Option<&'static str>,
}

const fn section(
    title: &'static str,
    page: SettingsPage,
    icon: MenuIcon,
    keywords: &'static str,
) -> Entry {
    Entry {
        title,
        path: "Настройки",
        keywords,
        page,
        icon: Some(icon),
        highlight: false,
        ayu_id: None,
        route: None,
    }
}

const fn control(
    title: &'static str,
    page: SettingsPage,
    path: &'static str,
    keywords: &'static str,
) -> Entry {
    Entry {
        title,
        path,
        keywords,
        page,
        icon: None,
        highlight: true,
        ayu_id: None,
        route: None,
    }
}

const fn ayu(title: &'static str, page: SettingsPage, key: &'static str) -> Entry {
    let path = match page {
        SettingsPage::AyuGhost => "Настройки > Настройки AyuGram > AyuGram",
        SettingsPage::AyuFilters => "Настройки > Настройки AyuGram > Фильтры",
        SettingsPage::AyuGeneral => "Настройки > Настройки AyuGram > Основные",
        SettingsPage::AyuAppearance => "Настройки > Настройки AyuGram > Оформление",
        SettingsPage::AyuChats => "Настройки > Настройки AyuGram > Чаты",
        SettingsPage::AyuOther => "Настройки > Настройки AyuGram > Другое",
        _ => "Настройки > Настройки AyuGram",
    };
    Entry {
        ayu_id: Some(key),
        ..control(title, page, path, "")
    }
}

const fn ayu_check(page: SettingsPage, check: checks::Check) -> Entry {
    ayu(check.title, page, check.id)
}

const CHAT: &str = "Настройки > Настройки чатов";
const ACCOUNT: &str = "Настройки > Информация";
const FOLDERS: &str = "Настройки > Папки с чатами";
const MEDIA: &str = "Настройки > Звук и камера";
const ADVANCED: &str = "Настройки > Продвинутые настройки";
const NOTIFICATIONS: &str = "Настройки > Уведомления и звуки";
const PRIVATE_NOTIFICATIONS:&str="Настройки > Уведомления и звуки > Личные чаты";
const REACTION_NOTIFICATIONS:&str="Настройки > Уведомления и звуки > Реакции";

const fn notification(title:&'static str,route:&'static str,keywords:&'static str)->Entry{
    linked(route,control(title,SettingsPage::Notifications,NOTIFICATIONS,keywords))
}
// A SettingsControl that belongs to a child page has its own key in the
// search history even when the deep-link router has no SettingsSection.
const fn notify_child(title:&'static str,path:&'static str,route:&'static str,keywords:&'static str)->Entry{
    linked(route,control(title,SettingsPage::Notifications,path,keywords))
}
const fn notify_section(title:&'static str,key:&'static str,icon:MenuIcon)->Entry{
    Entry{highlight:false,route:Some(key),icon:Some(icon),..control(title,SettingsPage::Notifications,NOTIFICATIONS,"")}
}
const PRIVACY: &str = "Настройки > Конфиденциальность";
const AYU: &str = "Настройки > Настройки AyuGram";
const HISTORYTTL: &str = "Настройки > Конфиденциальность > Автоудаление сообщений";
const BLOCKED: &str = "Настройки > Конфиденциальность > Заблокированные пользователи";
const DEVICES: &str = "Настройки > Конфиденциальность > Активные сеансы";
const WEBSITES: &str = "Настройки > Конфиденциальность > Подключённые сайты";

const fn linked(route: &'static str, entry: Entry) -> Entry {
    Entry { route: Some(route), ..entry }
}

const fn nested(title: &'static str, page: SettingsPage, route: &'static str) -> Entry {
    Entry { route: Some(route), highlight: false, ..control(title, page, PRIVACY, "") }
}

// Search results use the registry's SettingsControl path or the section with
// ?highlight=. CodeBlock links would run actions instead of locating the row.
macro_rules! privacy {
    ($label:literal, $id:literal, $keywords:literal) => {
        linked(concat!("privacy?highlight=", $id), control($label, SettingsPage::Privacy, PRIVACY, $keywords))
    };
}
const fn category(title: &'static str, page: SettingsPage) -> Entry {
    Entry {
        highlight: false,
        ..control(title, page, AYU, "")
    }
}

fn category_icon(entry: Entry) -> Option<&'static [u8]> {
    macro_rules! icon {
        ($name:literal) => {
            include_bytes!(concat!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/",
                $name,
                ".png"
            ))
        };
    }
    if entry.path != AYU {
        return match (entry.page, entry.title) {
            (SettingsPage::Chat, "Темы") => Some(icon!("palette")),
            (SettingsPage::Chat, "Настройки темы") => Some(icon!("colors")),
            (SettingsPage::Chat, "Смена темы на ночную") => Some(icon!("night_mode")),
            (SettingsPage::Chat, "Семейство шрифтов") => Some(icon!("fonts")),
            (SettingsPage::Chat, "Обои для чатов") => Some(icon!("image")),
            (SettingsPage::Chat, "Стикеры и эмодзи" | "Редактировать наборы стикеров") => Some(icon!("stickers")),
            (SettingsPage::Chat, "Выбрать набор эмодзи") => Some(icon!("emoji")),
            (SettingsPage::Chat, "Настройки архива") => Some(icon!("archive")),
            (SettingsPage::AyuChats, "Эмодзи и стикеры") => Some(icon!("../ayu/message_field/emoji")),
            (SettingsPage::AyuChats, "Вложение") => Some(icon!("../ayu/message_field/attach")),
            (SettingsPage::AyuChats, "Команды") => Some(icon!("../ayu/message_field/commands")),
            (SettingsPage::AyuChats, "TTL") => Some(icon!("../ayu/message_field/ttl")),
            (SettingsPage::AyuChats, "Запись голосового сообщения") => Some(icon!("../ayu/message_field/voice")),
            (SettingsPage::AyuChats, "Подарок") => Some(icon!("../settings/gift")),
            (SettingsPage::Advanced, "Путь для сохранения") => Some(icon!("show_in_folder")),
            (SettingsPage::Shortcuts, _) => Some(icon!("shortcut")),
            (SettingsPage::Advanced, "Экспериментальные настройки") => Some(icon!("experimental")),
            (SettingsPage::Notifications, "Анимация иконки на панели задач") => Some(icon!("dock_bounce")),
            (SettingsPage::Notifications, "Уведомления на рабочем столе") => Some(icon!("info_notifications")),
            (SettingsPage::Notifications, "Звук") if entry.path==NOTIFICATIONS => Some(icon!("unmute")),
            (SettingsPage::Notifications, "Личные чаты") => Some(icon!("profile")),
            (SettingsPage::Notifications, "Группы") => Some(icon!("groups")),
            (SettingsPage::Notifications, "Каналы") => Some(icon!("channel")),
            (SettingsPage::Notifications, "Реакции") => Some(icon!("group_reactions")),
            (SettingsPage::Notifications, "Контакт присоединился к Telegram") => Some(icon!("invite")),
            (SettingsPage::Notifications, "Закреплённые сообщения") => Some(icon!("pin")),
            (SettingsPage::Notifications, "Приём звонков на этом устройстве") => {
                Some(icon!("calls_receive"))
            }
            (SettingsPage::AyuAppearance, "Звонки") => Some(icon!("phone")),
            (SettingsPage::Privacy, "Облачный пароль") => Some(icon!("2sv_on")),
            (SettingsPage::Privacy, "Автоудаление сообщений") => Some(icon!("auto_delete")),
            (SettingsPage::Privacy, "Код-пароль") => Some(icon!("lock")),
            (SettingsPage::Privacy, "Ключи доступа") => Some(icon!("permissions")),
            (SettingsPage::Privacy, "Почта для входа") => Some(icon!("recovery_email")),
            (SettingsPage::Privacy, "Заблокированные пользователи") => Some(icon!("block")),
            (SettingsPage::Privacy, "Авторизованные сайты") => Some(icon!("ip_address")),
            (SettingsPage::Privacy, "Активные сеансы") => Some(icon!("devices")),
            (SettingsPage::HistoryTtl, "Автоудаление сообщений") if !entry.highlight => Some(icon!("auto_delete")),
            (SettingsPage::Blocked, "Заблокированные пользователи") if !entry.highlight => Some(icon!("block")),
            (SettingsPage::Devices, "Активные сеансы") if !entry.highlight => Some(icon!("devices")),
            (SettingsPage::Websites, "Подключённые сайты") if !entry.highlight => Some(icon!("ip_address")),
            _ => None,
        };
    }
    Some(match entry.page {
        SettingsPage::AyuGhost => icon!("group_reactions"),
        SettingsPage::AyuFilters => icon!("tag_filter"),
        SettingsPage::AyuGeneral => icon!("all_media"),
        SettingsPage::AyuAppearance => icon!("palette"),
        SettingsPage::AyuChats => icon!("chat_bubble"),
        SettingsPage::AyuOther => icon!("favorite"),
        _ => return None,
    })
}
macro_rules! premium_feature {
    ($key:literal, $title:literal) => {
        linked(concat!("premium?highlight=premium/", $key),
            control($title, SettingsPage::Premium, "Настройки > Telegram Premium", ""))
    };
}
const BUSINESS: &str = "Настройки > Telegram для бизнеса";
macro_rules! business_feature {
    ($key:literal, $title:literal) => {
        linked(concat!("business?highlight=business/", $key),
            control($title, SettingsPage::Business, BUSINESS, "business"))
    };
}

const ENTRIES: &[Entry] = &[
    category("AyuGram", SettingsPage::AyuGhost),
    category("Фильтры", SettingsPage::AyuFilters),
    category("Основные", SettingsPage::AyuGeneral),
    category("Оформление", SettingsPage::AyuAppearance),
    category("Чаты", SettingsPage::AyuChats),
    category("Другое", SettingsPage::AyuOther),
    Entry {
        icon: Some(MenuIcon::Profile),
        ..control(
            "Выбрать фотографию",
            SettingsPage::Main,
            "Настройки",
            "photo avatar picture profile",
        )
    },
    section(
        "Настройки AyuGram",
        SettingsPage::Ayu,
        MenuIcon::Premium,
        "ayu",
    ),
    section(
        "Мой аккаунт",
        SettingsPage::Account,
        MenuIcon::Profile,
        "profile edit information",
    ),
    section(
        "Уведомления и звуки",
        SettingsPage::Notifications,
        MenuIcon::Notifications,
        "alerts sounds badge",
    ),
    section(
        "Конфиденциальность",
        SettingsPage::Privacy,
        MenuIcon::Lock,
        "privacy",
    ),
    section(
        "Настройки чатов",
        SettingsPage::Chat,
        MenuIcon::Chat,
        "themes appearance stickers",
    ),
    section(
        "Папки с чатами",
        SettingsPage::Folders,
        MenuIcon::Folder,
        "filters tabs",
    ),
    section(
        "Продвинутые настройки",
        SettingsPage::Advanced,
        MenuIcon::Manage,
        "performance proxy experimental",
    ),
    section(
        "Звук и камера",
        SettingsPage::AudioVideo,
        MenuIcon::AudioVideo,
        "sessions calls",
    ),
    Entry {
        icon: Some(MenuIcon::Power),
        ..linked("?highlight=main/power",
            control(super::power::MENU_TITLE, SettingsPage::Main, "Настройки", "battery animation power saving"))
    },
    section(
        "Язык",
        SettingsPage::Language,
        MenuIcon::Translate,
        "translate localization language",
    ),
    section(
        "Telegram Premium",
        SettingsPage::Premium,
        MenuIcon::Premium,
        "подписка премиум",
    ),
    section(
        "Мои звёзды",
        SettingsPage::Stars,
        MenuIcon::Premium,
        "баланс stars",
    ),
    section(
        "Telegram для бизнеса",
        SettingsPage::Business,
        MenuIcon::Shop,
        "",
    ),
    section(
        "Отправить подарок",
        SettingsPage::Gift,
        MenuIcon::Gift,
        "gift",
    ),
    control(
        "Масштаб по умолчанию",
        SettingsPage::Main,
        "Настройки",
        "интерфейс scale",
    ),
    control("Имя", SettingsPage::Account, ACCOUNT, "name"),
    control("Номер телефона", SettingsPage::Account, ACCOUNT, "phone"),
    control(
        "Имя пользователя",
        SettingsPage::Account,
        ACCOUNT,
        "username",
    ),
    control("Личный канал", SettingsPage::Account, ACCOUNT, "channel"),
    control(
        "Автоматизация чатов",
        SettingsPage::Account,
        ACCOUNT,
        "chat automation bot chatbots",
    ),
    control(
        "Цвет имени",
        SettingsPage::Account,
        ACCOUNT,
        "name color appearance",
    ),
    control("День рождения", SettingsPage::Account, ACCOUNT, "birthday"),
    control(
        "Добавить аккаунт",
        SettingsPage::Account,
        ACCOUNT,
        "account add switch multiple",
    ),
    // BuildThemesSection / BuildThemeSettingsSection in settings_chat.cpp.
    linked("appearance/themes", control("Темы", SettingsPage::Chat, CHAT, "themes appearance dark light")),
    linked("appearance/themes/edit", control("Выберите акцентный цвет", SettingsPage::Chat, CHAT, "accent color customize")),
    linked("appearance?highlight=chat/peer-color", control("Настройки темы", SettingsPage::Chat, CHAT, "color profile name")),
    linked("appearance/auto-night-mode", control("Смена темы на ночную", SettingsPage::Chat, CHAT, "night dark auto system")),
    linked("appearance?highlight=chat/font", control("Семейство шрифтов", SettingsPage::Chat, CHAT, "шрифт font family text")),
    linked("appearance?highlight=chat/cloud-themes", control("Пользовательские темы", SettingsPage::Chat, CHAT, "cloud themes online")),
    Entry {
        highlight: false,
        ..control("Сочетания клавиш", SettingsPage::Shortcuts, CHAT, "горячие клавиши shortcuts hotkeys keyboard")
    },
    linked("folders/create", control("Создать новую папку", SettingsPage::Folders, FOLDERS, "folder filter new add")),
    linked("folders/add-recommended", control("Рекомендованные папки", SettingsPage::Folders, FOLDERS, "suggested recommended")),
    linked("folders/show-tags", control("Теги для чатов", SettingsPage::Folders, FOLDERS, "tags colors premium")),
    premium_feature!("stories", "Истории"),
    premium_feature!("more_upload", "Безлимитное хранилище"),
    premium_feature!("double_limits", "Удвоенные лимиты"),
    premium_feature!("business", "Telegram для бизнеса"),
    premium_feature!("last_seen", "Время захода"),
    premium_feature!("voice_to_text", "Распознавание голоса"),
    premium_feature!("faster_download", "Ускоренная загрузка"),
    premium_feature!("translations", "Перевод в реальном времени"),
    premium_feature!("animated_emoji", "Анимированные эмодзи"),
    premium_feature!("emoji_status", "Эмодзи-статусы"),
    premium_feature!("saved_tags", "Теги в Избранном"),
    premium_feature!("peer_colors", "Цвета имени и профиля"),
    premium_feature!("wallpapers", "Обои для Вас и собеседника"),
    premium_feature!("profile_badge", "Значок подписчика"),
    premium_feature!("message_privacy", "Ограничение сообщений"),
    premium_feature!("advanced_chat_management", "Управление чатами"),
    premium_feature!("no_ads", "Отключение рекламы"),
    premium_feature!("infinite_reactions", "Реакции без границ"),
    premium_feature!("animated_userpics", "Активные видеоаватары"),
    premium_feature!("premium_stickers", "Эксклюзивные стикеры"),
    premium_feature!("effects", "Эффекты в сообщениях"),
    premium_feature!("todo", "Списки задач"),
    premium_feature!("no_forwards", "Запрет пересылки"),
    premium_feature!("ai_compose", "Возможности ИИ"),
    premium_feature!("rich_formatting", "Расширенное форматирование"),
    business_feature!("location", "Адрес"),
    business_feature!("hours", "Часы работы"),
    business_feature!("replies", "Быстрые ответы"),
    business_feature!("greeting", "Приветствия"),
    business_feature!("away", "«Нет на месте»"),
    business_feature!("links", "Ссылки на чат"),
    business_feature!("intro", "Вид нового чата"),
    business_feature!("bots", "Чат-боты"),
    business_feature!("tags", "Теги для чатов"),
    linked("business/do-not-hide-ads", control("Показывать рекламу", SettingsPage::Business, BUSINESS, "ads advertising")),
    linked("folders/tab-view", control("Расположение вкладок", SettingsPage::Folders, FOLDERS, "view layout tabs")),
    // BuildChatBackgroundSection, BuildChatListQuickActionSection and
    // BuildStickersEmojiSection in settings/sections/settings_chat.cpp.
    control("Обои для чатов", SettingsPage::Chat, CHAT, "background wallpaper image"),
    control("Выбрать из галереи", SettingsPage::Chat, CHAT, "gallery wallpaper"),
    control("Выбрать файл", SettingsPage::Chat, CHAT, "file photo upload"),
    linked("appearance?highlight=chat/adaptive-layout",
        control(super::appearance::ADAPTIVE_LABEL, SettingsPage::Chat, CHAT, "adaptive wide layout")),
    linked("appearance?highlight=chat/quick-dialog-action",
        control("Быстрое действие с чатом", SettingsPage::Chat, CHAT, "swipe quick action dialog")),
    linked("appearance/stickers-and-emoji",
        control("Стикеры и эмодзи", SettingsPage::Chat, CHAT, "stickers emoji")),
    control("Крупные эмодзи", SettingsPage::Chat, CHAT, "large emoji big"),
    linked("appearance?highlight=chat/replace-emoji",
        control("Автозамена эмодзи", SettingsPage::Chat, CHAT, "replace emoji convert")),
    linked("appearance?highlight=chat/suggest-emoji",
        control("Подсказка эмодзи", SettingsPage::Chat, CHAT, "suggest emoji autocomplete")),
    control("Подсказывать вместо стикеров", SettingsPage::Chat, CHAT, "animated emoji premium"),
    control("Предлагать популярные стикеры", SettingsPage::Chat, CHAT, "suggest stickers emoji"),
    linked("appearance?highlight=chat/loop-stickers",
        control("Зациклить анимацию", SettingsPage::Chat, CHAT, "loop stickers animated")),
    linked("appearance?highlight=chat/my-stickers",
        control("Редактировать наборы стикеров", SettingsPage::Chat, CHAT, "stickers manage installed")),
    linked("appearance?highlight=chat/emoji-sets",
        control("Выбрать набор эмодзи", SettingsPage::Chat, CHAT, "emoji sets manage")),
    linked("appearance?highlight=chat/messages",
        control("Сообщения", SettingsPage::Chat, CHAT, "messages send enter")),
    linked("appearance?highlight=chat/send-enter",
        control("Отправка по Enter", SettingsPage::Chat, CHAT, "send enter keyboard")),
    control("Реакция по двойному нажатию", SettingsPage::Chat, CHAT, "quick reaction double click"),
    linked("appearance?highlight=chat/corner-reply",
        control("Кнопка ответа в сообщениях", SettingsPage::Chat, CHAT, "corner reply")),
    linked("appearance?highlight=chat/corner-reaction",
        control("Кнопка реакции в сообщениях", SettingsPage::Chat, CHAT, "corner reaction")),
    linked("appearance?highlight=chat/sensitive-content",
        control("Материалы деликатного характера", SettingsPage::Chat, CHAT, "sensitive content nsfw adult")),
    linked("appearance?highlight=chat/archive-settings",
        control("Настройки архива", SettingsPage::Chat, CHAT, "archive settings folder")),
    control("Тип соединения", SettingsPage::Advanced, ADVANCED, "connection proxy прокси сеть"),
    control(
        "Путь для сохранения",
        SettingsPage::Advanced,
        ADVANCED,
        "download folder",
    ),
    control("Управление памятью устройства", SettingsPage::Advanced, ADVANCED, "storage cache local кэш кеш"),
    control("Загрузки",SettingsPage::Advanced,ADVANCED,"downloads files"),
    control(
        "Спрашивать путь для сохранения файла",
        SettingsPage::Advanced,
        ADVANCED,
        "download save",
    ),
    control(
        "Автозагрузка медиа",
        SettingsPage::Advanced,
        ADVANCED,
        "auto download media",
    ),
    control(
        "В личных чатах",
        SettingsPage::Advanced,
        ADVANCED,
        "автозагрузка медиа private",
    ),
    control(
        "В группах",
        SettingsPage::Advanced,
        ADVANCED,
        "автозагрузка медиа groups",
    ),
    control(
        "В каналах",
        SettingsPage::Advanced,
        ADVANCED,
        "автозагрузка медиа channels",
    ),
    control(
        "Системная рамка окна",
        SettingsPage::Advanced,
        ADVANCED,
        "window frame",
    ),
    linked("advanced?highlight=advanced/performance", control("Производительность", SettingsPage::Advanced, ADVANCED, "performance power graphics hardware")),
    linked("advanced?highlight=advanced/power_saving", control(super::power::MENU_TITLE, SettingsPage::Advanced, ADVANCED, "power saving battery animation")),
    control("Экспериментальные настройки",SettingsPage::Advanced,ADVANCED,"experimental beta features"),
    control("Интеграция в систему",SettingsPage::Advanced,ADVANCED,"system tray startup autostart"),
    control("Показывать иконку в трее",SettingsPage::Advanced,ADVANCED,"tray icon system"),
    control("Показывать иконку на панели задач",SettingsPage::Advanced,ADVANCED,"taskbar window"),
    control("Использовать монохромную иконку",SettingsPage::Advanced,ADVANCED,"monochrome icon tray"),
    control("При закрытии сворачивать на панель задач",SettingsPage::Advanced,ADVANCED,"close taskbar minimize"),
    #[cfg(windows)]
    control("Запускать Telegram при запуске системы",SettingsPage::Advanced,ADVANCED,"autostart startup boot автозапуск"),
    #[cfg(windows)]
    control("Запускать в свёрнутом виде",SettingsPage::Advanced,ADVANCED,"minimized startup hidden"),
    #[cfg(windows)]
    control("Восстанавливать последние окна",SettingsPage::Advanced,ADVANCED,"restore windows launch startup reopen session"),
    #[cfg(windows)]
    control("Добавить в меню \"Отправить...\"",SettingsPage::Advanced,ADVANCED,"sendto send menu context"),
    #[cfg(windows)]
    linked("advanced?highlight=advanced/spellchecker", control("Проверка орфографии", SettingsPage::Advanced, ADVANCED, "spellcheck spelling dictionary")),
    #[cfg(windows)]
    linked("advanced?highlight=advanced/spellchecker_toggle", control("Системная проверка орфографии", SettingsPage::Advanced, ADVANCED,"spellcheck spelling dictionary правописание словарь")),
    notification("Показывать уведомления от","notifications?highlight=notifications/multi-account","accounts multiple"),
    notification("Все аккаунты","notifications/accounts","all accounts multiple"),
    notification("Общие настройки","notifications?highlight=notifications/global","global desktop sound"),
    notification("Уведомления на рабочем столе","notifications?highlight=notifications/desktop","desktop popup show"),
    notification("Анимация иконки на панели задач","notifications?highlight=notifications/flash","flash bounce taskbar"),
    notification("Звук","notifications?highlight=notifications/sound","sound audio mute"),
    notification("Уведомления из чатов","notifications?highlight=notifications/types","private groups channels"),
    notification("Личные чаты","notifications?highlight=notifications/private","private chats direct"),
    notification("Группы","notifications?highlight=notifications/groups","groups chats"),
    notification("Каналы","notifications?highlight=notifications/channels","channels broadcast"),
    notification("Реакции","notifications?highlight=notifications/reactions","reactions"),
    notification("События","notifications?highlight=notifications/events","events joined pinned"),
    notification("Контакт присоединился к Telegram","notifications/new-contacts","joined contacts signup"),
    notification("Закреплённые сообщения","notifications/pinned-messages","pinned message"),
    notification("Счётчик непрочитанных сообщений","notifications?highlight=notifications/badge","badge counter unread"),
    notification("Учитывать чаты без звука","notifications/include-muted-chats","muted badge counter"),
    notification("Учитывать чаты без звука в папках","notifications?highlight=notifications/badge/muted_folders","muted folders"),
    notification("Считать сообщения вместо чатов","notifications/count-unread-messages","unread messages count"),
    #[cfg(windows)]
    notification("Взаимодействие с системой","notifications?highlight=notifications/native","native system windows"),
    #[cfg(windows)]
    notification("Использовать уведомления Windows","notifications?highlight=notifications/use-native","native system windows"),
    notify_section("Личные чаты","notifications/type",MenuIcon::Profile),
    notify_child("Включить уведомления",PRIVATE_NOTIFICATIONS,"notifications/type/show","enable notifications mute"),
    notify_child("Звук",PRIVATE_NOTIFICATIONS,"notifications/type/sound","sound audio tone"),
    notify_child("Сигнал уведомлений",PRIVATE_NOTIFICATIONS,"notifications/type/tone","tone ringtone notification"),
    notify_child("Добавить исключение",PRIVATE_NOTIFICATIONS,"notifications/type/add-exception","exception add exclude"),
    notify_child("Удалить все исключения",PRIVATE_NOTIFICATIONS,"notifications/type/delete-exceptions","clear delete exceptions"),
    Entry {highlight:false,..notification("Реакции","notifications/reactions","")},
    notify_child("Оповещать о...",REACTION_NOTIFICATIONS,"notifications/reactions/about",""),
    notify_child("Реакциях на сообщения",REACTION_NOTIFICATIONS,"notifications/reactions/messages","reactions messages"),
    notify_child("Настройки",REACTION_NOTIFICATIONS,"notifications/reactions/settings",""),
    notify_child("Показывать имя отправителя",REACTION_NOTIFICATIONS,"notifications/reactions/preview","sender preview"),
    control(
        "Перейти к системным настройкам звука",
        SettingsPage::AudioVideo,
        MEDIA,
        "sound system",
    ),
    control(
        "Приём звонков на этом устройстве",
        SettingsPage::AudioVideo,
        MEDIA,
        "accept receive incoming",
    ),
    control(
        "Звонки",
        SettingsPage::Notifications,
        NOTIFICATIONS,
        "calls incoming receive",
    ),
    privacy!("Безопасность", "security/section", "security password passcode"),
    privacy!("Облачный пароль", "security/cloud_password", "password 2fa two-factor"),
    privacy!("Автоудаление сообщений", "security/ttl", "ttl auto-delete timer"),
    privacy!("Код-пароль", "security/passcode", "passcode lock pin"),
    privacy!("Ключи доступа", "security/passkeys", "passkeys biometric"),
    privacy!("Почта для входа", "security/login_email", "email login"),
    privacy!("Заблокированные пользователи", "security/blocked", "blocked ban"),
    privacy!("Авторизованные сайты", "security/websites", "websites bots logged"),
    privacy!("Активные сеансы", "security/sessions", "sessions devices active"),
    privacy!("Конфиденциальность", "privacy/section", "privacy visibility"),
    privacy!("Номер телефона", "privacy/phone_number", "phone number"),
    privacy!("Время захода", "privacy/last_seen", "last seen online"),
    privacy!("Фотографии профиля", "privacy/profile_photo", "photo avatar"),
    privacy!("Пересылка сообщений", "privacy/forwards", "forwards link"),
    privacy!("Звонки", "privacy/calls", "calls voice"),
    privacy!("Голосовые сообщения", "privacy/voices", "voice messages"),
    privacy!("Сообщения", "privacy/messages", "messages new unknown"),
    privacy!("День рождения", "privacy/birthday", "birthday age"),
    privacy!("Подарки", "privacy/gifts", "gifts"),
    privacy!("О себе", "privacy/bio", "bio about"),
    privacy!("Сохранённая музыка", "privacy/saved_music", "music saved"),
    privacy!("Приглашения", "privacy/groups", "groups invite"),
    privacy!("Новые чаты с незнакомцами", "privacy/new_unknown", "unknown archive mute"),
    linked("privacy/archive-and-mute", control("В архив и без уведомлений", SettingsPage::Privacy, PRIVACY, "archive mute unknown")),
    privacy!("Боты и сайты", "privacy/bots", "bots payment websites"),
    linked("privacy/data-settings/clear-payment-info", control("Удалить данные о платежах и доставке", SettingsPage::Privacy, PRIVACY, "payment bots clear")),
    privacy!("Подтверждение открытия файлов", "privacy/file_confirmations", "extensions files confirmations файлы подтверждения"),
    privacy!("Список исключений", "privacy/file_confirmations_button", "extensions files confirmations расширения белый список"),
    linked("privacy/data-settings/suggest-contacts", control("Частые контакты", SettingsPage::Privacy, PRIVACY, "suggest contacts frequent")),
    privacy!("Подсказка людей при поиске", "privacy/top_peers_toggle", "suggest contacts"),
    nested("Автоудаление сообщений", SettingsPage::HistoryTtl, "privacy/auto-delete"),
    linked("privacy/auto-delete?highlight=auto-delete/period", control("Удаление по таймеру", SettingsPage::HistoryTtl, HISTORYTTL, "ttl auto-delete timer")),
    linked("privacy/auto-delete?highlight=auto-delete/set-custom", control("Выбрать другой срок", SettingsPage::HistoryTtl, HISTORYTTL, "custom ttl period")),
    nested("Заблокированные пользователи", SettingsPage::Blocked, "privacy/blocked"),
    linked("privacy/blocked/block-user", control("Добавить пользователя", SettingsPage::Blocked, BLOCKED, "block ban add")),
    nested("Активные сеансы", SettingsPage::Devices, "devices"),
    linked("devices?highlight=sessions/current", control("Это устройство", SettingsPage::Devices, DEVICES, "current device session")),
    linked("devices/terminate-sessions", control("Завершить все другие сеансы", SettingsPage::Devices, DEVICES, "terminate logout sign out")),
    linked("devices?highlight=sessions/incomplete", control("Незавершённые попытки входа", SettingsPage::Devices, DEVICES, "incomplete unconfirmed")),
    linked("devices?highlight=sessions/other", control("Активные сеансы", SettingsPage::Devices, DEVICES, "other active sessions")),
    linked("devices/auto-terminate", control("Если сеанс неактивен", SettingsPage::Devices, DEVICES, "auto terminate inactive timeout")),
    nested("Подключённые сайты", SettingsPage::Websites, "privacy/active-websites"),
    linked("privacy/active-websites/disconnect-all", control("Отключить все сайты", SettingsPage::Websites, WEBSITES, "disconnect terminate logout")),
    linked("privacy/active-websites?highlight=websites/list", control("Авторизованные сайты", SettingsPage::Websites, WEBSITES, "websites bots logged")),
    Entry { highlight: false, ..control("Ключи доступа", SettingsPage::Privacy, PRIVACY, "") },
    control(
        "Приём звонков на этом устройстве",
        SettingsPage::Notifications,
        NOTIFICATIONS,
        "calls receive incoming",
    ),
    control(
        "Показывать название чата",
        SettingsPage::Advanced,
        ADVANCED,
        "window title",
    ),
    control(
        "Показывать активный аккаунт",
        SettingsPage::Advanced,
        ADVANCED,
        "window account",
    ),
    control(
        "Счётчик непрочитанных сообщений",
        SettingsPage::Advanced,
        ADVANCED,
        "unread",
    ),
    ayu("Режим призрака", SettingsPage::AyuGhost, "ghostModeToggle"),
    ayu(
        "Отмечать прочитанным при действии",
        SettingsPage::AyuGhost,
        "markReadAfterAction",
    ),
    ayu(
        "Использовать отложенные сообщения",
        SettingsPage::AyuGhost,
        "useScheduledMessages",
    ),
    ayu(
        "Отправлять без звука",
        SettingsPage::AyuGhost,
        "sendWithoutSound",
    ),
    ayu(
        "Предлагать призрака для сторис",
        SettingsPage::AyuGhost,
        "suggestGhostModeBeforeViewingStory",
    ),
    ayu(
        "Сохранять удалённые сообщения",
        SettingsPage::AyuGhost,
        "saveDeletedMessages",
    ),
    ayu(
        "Сохранять историю правок",
        SettingsPage::AyuGhost,
        "saveMessagesHistory",
    ),
    ayu(
        "Сохранять в чатах с ботами",
        SettingsPage::AyuGhost,
        "saveForBots",
    ),
    ayu(
        "Локальный Telegram Premium",
        SettingsPage::AyuGhost,
        "localPremium",
    ),
    ayu("Отключить рекламу", SettingsPage::AyuGhost, "disableAds"),
    ayu(
        "Включить фильтры",
        SettingsPage::AyuFilters,
        "filtersEnabled",
    ),
    ayu(
        "Включить общие фильтры в чатах",
        SettingsPage::AyuFilters,
        "filtersEnabledInChats",
    ),
    ayu(
        "Скрывать от пользователей в ЧС",
        SettingsPage::AyuFilters,
        "hideFromBlocked",
    ),
    ayu("Общие фильтры", SettingsPage::AyuFilters, "sharedFilters"),
    ayu("Теневой бан", SettingsPage::AyuFilters, "shadowBanIds"),
    ayu(
        "Провайдер перевода",
        SettingsPage::AyuGeneral,
        "translationProvider",
    ),
    ayu(
        "Показывать ID диалога",
        SettingsPage::AyuGeneral,
        "showPeerId",
    ),
    ayu(
        "Скрыть сторис",
        SettingsPage::AyuGeneral,
        "disableStories",
    ),
    ayu(
        "Отключить предупреждение при открытии ссылок",
        SettingsPage::AyuGeneral,
        "disableOpenLinkWarning",
    ),
    ayu(
        "Отключить похожие каналы",
        SettingsPage::AyuGeneral,
        "similarChannels",
    ),
    ayu_check(SettingsPage::AyuGeneral, checks::COLLAPSE),
    ayu_check(SettingsPage::AyuGeneral, checks::HIDE_TAB),
    ayu(
        "Отключить задержку уведомлений",
        SettingsPage::AyuGeneral,
        "disableNotificationsDelay",
    ),
    ayu("Фильтр \"Zalgo\"", SettingsPage::AyuGeneral, "filterZalgo"),
    ayu(
        "Улучшить предпросмотр ссылок",
        SettingsPage::AyuGeneral,
        "improveLinkPreviews",
    ),
    ayu("Подтверждения", SettingsPage::AyuGeneral, "confirmations"),
    ayu_check(SettingsPage::AyuGeneral, checks::STICKERS),
    ayu_check(SettingsPage::AyuGeneral, checks::GIF),
    ayu_check(SettingsPage::AyuGeneral, checks::VOICE),
    ayu_check(SettingsPage::AyuGeneral, checks::ROUND),
    ayu(
        "Показывать секунды у сообщений",
        SettingsPage::AyuGeneral,
        "showMessageSeconds",
    ),
    ayu(
        "Подменять платформу как Android",
        SettingsPage::AyuGeneral,
        "spoofWebviewAsAndroid",
    ),
    ayu(
        "Увеличить размер окна",
        SettingsPage::AyuGeneral,
        "biggerWindow",
    ),
    ayu_check(SettingsPage::AyuGeneral, checks::HEIGHT),
    ayu_check(SettingsPage::AyuGeneral, checks::WIDTH),
    ayu("Иконка приложения", SettingsPage::AyuAppearance, "appIcon"),
    ayu(
        "Скрыть счётчик уведомлений на иконке",
        SettingsPage::AyuAppearance,
        "hideNotificationBadge",
    ),
    ayu(
        "Закругление аватарок",
        SettingsPage::AyuAppearance,
        "avatarCorners",
    ),
    ayu(
        "Единое закругление",
        SettingsPage::AyuAppearance,
        "singleCornerRadius",
    ),
    ayu(
        "Переключатели в стиле MD3",
        SettingsPage::AyuAppearance,
        "materialSwitches",
    ),
    ayu(
        "Отключить кастомные фоны",
        SettingsPage::AyuAppearance,
        "disableCustomBackgrounds",
    ),
    ayu(
        "Скрыть премиум статусы",
        SettingsPage::AyuAppearance,
        "hidePremiumStatuses",
    ),
    ayu("Шрифт кода", SettingsPage::AyuAppearance, "monoFont"),
    ayu(
        "Скрыть счётчики уведомлений на папках",
        SettingsPage::AyuAppearance,
        "hideNotificationCounters",
    ),
    ayu(
        "Скрыть \"Все чаты\"",
        SettingsPage::AyuAppearance,
        "hideAllChatsFolder",
    ),
    ayu(
        "Включить режим призрака",
        SettingsPage::AyuAppearance,
        "showGhostToggleInTray",
    ),
    ayu(
        "Включить режим стримера",
        SettingsPage::AyuAppearance,
        "showStreamerToggleInTray",
    ),
    ayu(
        "Мой профиль",
        SettingsPage::AyuAppearance,
        "showMyProfileInDrawer",
    ),
    ayu("Боты", SettingsPage::AyuAppearance, "showBotsInDrawer"),
    ayu(
        "Создать группу",
        SettingsPage::AyuAppearance,
        "showNewGroupInDrawer",
    ),
    ayu(
        "Создать канал",
        SettingsPage::AyuAppearance,
        "showNewChannelInDrawer",
    ),
    ayu(
        "Контакты",
        SettingsPage::AyuAppearance,
        "showContactsInDrawer",
    ),
    ayu("Звонки", SettingsPage::AyuAppearance, "showCallsInDrawer"),
    ayu(
        "Избранное",
        SettingsPage::AyuAppearance,
        "showSavedMessagesInDrawer",
    ),
    ayu(
        "Прочитать всё локально",
        SettingsPage::AyuAppearance,
        "showLReadToggleInDrawer",
    ),
    ayu(
        "Прочитать всё на сервере",
        SettingsPage::AyuAppearance,
        "showSReadToggleInDrawer",
    ),
    ayu(
        "Ночной режим",
        SettingsPage::AyuAppearance,
        "showNightModeToggleInDrawer",
    ),
    ayu(
        "Режим призрака",
        SettingsPage::AyuAppearance,
        "showGhostToggleInDrawer",
    ),
    ayu(
        "Режим стримера",
        SettingsPage::AyuAppearance,
        "showStreamerToggleInDrawer",
    ),
    ayu(
        "Показывать только добавленные стикеры и смайлики",
        SettingsPage::AyuChats,
        "showOnlyAddedEmojisAndStickers",
    ),
    ayu(
        "Бесконечные недавние стикеры",
        SettingsPage::AyuChats,
        "unlimitedRecentStickers",
    ),
    ayu("Скрыть реакции", SettingsPage::AyuChats, "hideReactions"),
    ayu_check(SettingsPage::AyuChats, checks::CHANNELS),
    ayu_check(SettingsPage::AyuChats, checks::GROUPS),
    ayu_check(SettingsPage::AyuChats, checks::PRIVATE),
    ayu(
        "Нижняя кнопка в каналах",
        SettingsPage::AyuChats,
        "channelBottomButton",
    ),
    ayu(
        "Быстрые админ-действия",
        SettingsPage::AyuChats,
        "quickAdminShortcuts",
    ),
    ayu(
        "Отключить приветственный стикер",
        SettingsPage::AyuChats,
        "disableGreetingSticker",
    ),
    ayu(
        "Показывать ф-ию снимка сообщений",
        SettingsPage::AyuChats,
        "showMessageShot",
    ),
    ayu(
        "Заменить иконками",
        SettingsPage::AyuChats,
        "replaceBottomInfoWithIcons",
    ),
    ayu("Метка удалёнок", SettingsPage::AyuChats, "deletedMark"),
    ayu("Метка изменённого", SettingsPage::AyuChats, "editedMark"),
    ayu(
        "Убрать хвост у сообщений",
        SettingsPage::AyuChats,
        "removeMessageTail",
    ),
    ayu(
        "Скрыть боковую кнопку \"Поделиться\"",
        SettingsPage::AyuChats,
        "hideFastShare",
    ),
    ayu(
        "Отключить цветные ответы",
        SettingsPage::AyuChats,
        "simpleQuotesAndReplies",
    ),
    ayu(
        "Полупрозрачные удалёнки",
        SettingsPage::AyuChats,
        "semiTransparentDeletedMessages",
    ),
    ayu(
        "Закругление сообщений",
        SettingsPage::AyuChats,
        "messageBubbleRadius",
    ),
    ayu(
        "Размер сообщений (мультипликатор)",
        SettingsPage::AyuChats,
        "wideMultiplier",
    ),
    ayu(
        "Панель реакций",
        SettingsPage::AyuChats,
        "showReactionsPanelInContextMenu",
    ),
    ayu(
        "Панель просмотров",
        SettingsPage::AyuChats,
        "showViewsPanelInContextMenu",
    ),
    ayu(
        "Скрыть",
        SettingsPage::AyuChats,
        "showHideMessageInContextMenu",
    ),
    ayu(
        "Сообщения пользователя",
        SettingsPage::AyuChats,
        "showUserMessagesInContextMenu",
    ),
    ayu(
        "Детали",
        SettingsPage::AyuChats,
        "showMessageDetailsInContextMenu",
    ),
    ayu(
        "Повторить сообщение",
        SettingsPage::AyuChats,
        "showRepeatMessageInContextMenu",
    ),
    ayu(
        "Быстрое добавление Regex-фильтра",
        SettingsPage::AyuChats,
        "showAddFilterInContextMenu",
    ),
    ayu(
        "Вложение",
        SettingsPage::AyuChats,
        "showAttachButtonInMessageField",
    ),
    ayu(
        "Команды",
        SettingsPage::AyuChats,
        "showCommandsButtonInMessageField",
    ),
    ayu(
        "Эмодзи и стикеры",
        SettingsPage::AyuChats,
        "showEmojiButtonInMessageField",
    ),
    ayu(
        "Запись голосового сообщения",
        SettingsPage::AyuChats,
        "showMicrophoneButtonInMessageField",
    ),
    ayu(
        "Подарок",
        SettingsPage::AyuChats,
        "showGiftButtonInMessageField",
    ),
    ayu(
        "ИИ-редактор",
        SettingsPage::AyuChats,
        "showAiEditorButtonInMessageField",
    ),
    ayu("TTL", SettingsPage::AyuChats, "showAutoDeleteButtonInMessageField"),
    ayu("Вложение", SettingsPage::AyuChats, "showAttachPopup"),
    ayu("Эмодзи и стикеры", SettingsPage::AyuChats, "showEmojiPopup"),
    ayu("Поддержка", SettingsPage::AyuOther, "donate"),
    ayu(
        "Отчёты об ошибках",
        SettingsPage::AyuOther,
        "crashReporting",
    ),
    #[cfg(windows)]
    ayu("Ассоциировать ссылки с RAyugram",SettingsPage::AyuOther,"registerUrlScheme"),
    ayu(
        "Сбросить настройки",
        SettingsPage::AyuOther,
        "resetSettings",
    ),
];

const KEY: &str = "settings-search-input";

pub(super) fn request_focus(ctx: &egui::Context) {
    ctx.memory_mut(|memory| memory.request_focus(Id::unique(KEY)));
    ctx.data_mut(|data| data.remove::<usize>(selection_id()));
}

fn selection_id() -> Id {
    Id::unique("settings-search-selection")
}

fn highlight_id() -> Id {
    Id::unique("settings-search-highlight")
}

fn navigation_id() -> Id {
    Id::unique("settings-search-navigation")
}

pub(super) fn input(ui: &mut egui::Ui, query: &mut String) -> f32 {
    let popup = egui::Popup::is_any_open(ui.ctx());
    let navigation = ui.input_mut(|input| {
        if popup {
            return (0i32, false);
        }
        let plain = egui::Modifiers::NONE;
        let step = if input.consume_key(plain, egui::Key::ArrowUp) {
            -1
        } else if input.consume_key(plain, egui::Key::ArrowDown) {
            1
        } else if input.consume_key(plain, egui::Key::PageUp) {
            -5
        } else if input.consume_key(plain, egui::Key::PageDown) {
            5
        } else {
            0
        };
        (step, input.consume_key(plain, egui::Key::Enter))
    });
    ui.ctx()
        .data_mut(|data| data.insert_temp(navigation_id(), navigation));
    search_field(ui, query, Id::unique(KEY))
}

pub(super) fn search_field(ui: &mut egui::Ui, query: &mut String, id: Id) -> f32 {
    // CreateSectionSearchRow uses infoLayerMediaSearch, including for
    // shortcuts and experimental options. The input must not advance
    // the parent cursor a second time after this pinned row.
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 46.0), Sense::hover());
    let mut inner=ui.new_child(egui::UiBuilder::new().max_rect(row));
    let ui=&mut inner;
    for y in [row.top(), row.bottom() - 1.0] {
        ui.painter()
            .hline(row.x_range(), y, egui::Stroke::new(1.0, color("shadowFg")));
    }
    let clear = Rect::from_center_size(
        row.right_center() - egui::vec2(25.0, 0.0),
        Vec2::new(50.,46.),
    );
    // SearchFieldController::createRowView and defaultMultiSelectSearchField.
    // The placeholder has a further two-pixel inset beyond the text margin.
    let field = Rect::from_min_size(
        row.left_top() + egui::vec2(8. + 34., 6.),
        Vec2::new((row.width() - 34. - 46.).max(0.), 32.),
    );
    let input = ui.place(
        field.translate(egui::vec2(2., -3.)),
        egui::TextEdit::singleline(query)
            .id(id)
            .frame(egui::Frame::NONE)
            .desired_width(field.width())
            .min_size(field.size())
            .margin(egui::Margin::symmetric(2, 0))
            .align(Align2::LEFT_CENTER)
            .text_color(color("windowFg"))
            .font(FontId::proportional(13.)),
    );
    if query.is_empty() {
        ui.painter().text(
            field.left_center() + egui::vec2(4., 0.),
            Align2::LEFT_CENTER,
            "Поиск",
            FontId::proportional(13.),
            color(if input.has_focus() { "placeholderFgActive" } else { "placeholderFg" }),
        );
    }
    let edited = super::appearance::input_menu::show(&input, query, usize::MAX);
    if (input.changed() || edited) && id == Id::unique(KEY) {
        ui.ctx()
            .data_mut(|data| data.remove::<usize>(selection_id()));
    }
    let icon = super::assets::load_adaptive_mask(
        ui.ctx(),
        "settings-filter-search",
        [
            include_bytes!("../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_search.png"),
            include_bytes!("../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_search@2x.png"),
            include_bytes!("../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_search@3x.png"),
        ],
    );
    // "box_search-flip_horizontal", padding (8,6) + offset (9,9)
    ui.painter().image(
        icon.id(),
        Rect::from_min_size(row.min + egui::vec2(17.,15.), Vec2::splat(16.)),
        Rect::from_min_max(egui::pos2(1.,0.),egui::pos2(0.,1.)),
        color("menuIconFg"),
    );
    if !query.is_empty() {
        let response = ui.interact(clear, id.with("clear"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let ink=color(if response.hovered() { "menuIconFgOver" } else { "menuIconFg" });
        let center=clear.min+Vec2::new(22.,23.);
        for slope in [-1.,1.] {
            let d=Vec2::new(7.,7.*slope);
            ui.painter().line_segment([center-d,center+d],(1.5,ink));
        }
        if response.clicked() {
            query.clear();
            if id == Id::unique(KEY) {
                request_focus(ui.ctx());
            } else {
                ui.memory_mut(|memory| memory.request_focus(id));
            }
        }
    }
    row.height()
}

pub(super) fn words(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

pub(super) struct SearchIndex {
    terms: Vec<Vec<String>>,
    first_letter: std::collections::HashMap<char, Vec<usize>>,
    titles: Vec<String>,
}

impl SearchIndex {
    // Settings::Search indexes every word's first letter. Rebuild once after
    // Telegram supplies the actual promo titles for the active session.
    pub(super) fn new(promo: Option<&crate::telegram::store_settings::Premium>) -> Self {
        use std::collections::HashMap;
        let titles: Vec<_> = ENTRIES.iter().map(|entry| entry.promo_title(promo).to_owned()).collect();
        let mut first_letter = HashMap::<char, Vec<usize>>::new();
        let terms = ENTRIES
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let value = format!("{} {}", titles[i], e.keywords)
                    .to_lowercase()
                    .replace('ё', "е");
                words(&value)
                    .map(|word| {
                        let bucket = first_letter
                            .entry(word.chars().next().unwrap())
                            .or_default();
                        if bucket.last() != Some(&i) {
                            bucket.push(i);
                        }
                        word.to_owned()
                    })
                    .collect()
            })
            .collect();
        Self {
            titles,
            terms,
            first_letter,
        }
    }
}

fn default_index() -> &'static SearchIndex {
    static INDEX: std::sync::LazyLock<SearchIndex> = std::sync::LazyLock::new(|| SearchIndex::new(None));
    &INDEX
}

#[cfg(test)]
fn matches(query: &str) -> Vec<usize> {
    matches_with(default_index(), query)
}

fn matches_with(search: &SearchIndex, query: &str) -> Vec<usize> {
    let query = query.to_lowercase().replace('ё', "е");
    let terms: Vec<_> = words(&query).collect();
    let mut candidates: Option<&Vec<usize>> = None;
    for term in &terms {
        let Some(bucket) = search.first_letter.get(&term.chars().next().unwrap()) else {
            return Vec::new();
        };
        if candidates.is_none_or(|prev| bucket.len() < prev.len()) {
            candidates = Some(bucket);
        }
    }
    let Some(candidates) = candidates else {
        return Vec::new();
    };
    let mut results = Vec::with_capacity(candidates.len());
    for &index in candidates {
        let entry = ENTRIES[index];
        let score = terms
            .iter()
            .filter(|term| {
                search.terms[index]
                    .iter()
                    .any(|word| word.starts_with(**term))
            })
            .count();
        if score > 0 {
            // Section hits show their parent's breadcrumb, but are sorted
            // by the depth of the actual section (Settings::CalculateDepth).
            let depth = entry.path.matches(" > ").count()
                + usize::from(!entry.highlight);
            results.push((std::cmp::Reverse(score), depth, search.titles[index].as_str(), index));
        }
    }
    results.sort_unstable();
    results.into_iter().map(|(_, _, _, index)| index).collect()
}

impl Entry {
    fn promo_id(self) -> Option<&'static str> {
        let route = self.route?;
        if let Some(id) = route.strip_prefix("premium?highlight=premium/") {
            return Some(id);
        }
        Some(match route.strip_prefix("business?highlight=business/")? {
            "location" => "business_location",
            "hours" => "business_hours",
            "replies" => "quick_replies",
            "greeting" => "greeting_message",
            "away" => "away_message",
            "links" => "business_links",
            "intro" => "business_intro",
            "bots" => "business_bots",
            "tags" => "folder_tags",
            _ => return None,
        })
    }

    fn promo_title(self, promo: Option<&crate::telegram::store_settings::Premium>) -> &str {
        match (self.promo_id(), promo) {
            (Some(id), Some(data)) => data.labels.row(id, (self.title, "")).0,
            _ => self.title,
        }
    }

    // Core::DeepLinks::SettingsDeepLink uses a direct path when the router
    // exposes one, otherwise the section path and the original control id.
    fn telegram_path(self) -> Option<&'static str> {
        if self.ayu_id.is_some() {
            return None;
        }
        if self.route.is_some_and(|path|path.starts_with("notifications/type")||path.starts_with("notifications/reactions")) {
            return None;
        }
        if self.route.is_some() {
            return self.route;
        }
        Some(match self.title {
            "Выбрать фотографию" => "profile-photo",
            "Выбрать из галереи" => "appearance/wallpapers/set",
            "Выбрать файл" => "appearance/wallpapers/choose-photo",
            "Мой аккаунт" => "edit",
            "Папки с чатами" => "folders",
            "Уведомления и звуки" => "notifications",
            "Конфиденциальность" => "privacy",
            "Настройки чатов" => "appearance",
            "Продвинутые настройки" => "advanced",
            "Звук и камера" => "calls",
            "Звонки" => "notifications?highlight=notifications/calls",
            "Приём звонков на этом устройстве" if self.page == SettingsPage::Notifications => {
                "notifications?highlight=notifications/calls/accept"
            }
            "Приём звонков на этом устройстве" => "calls?highlight=calls/accept",
            "Перейти к системным настройкам звука" => "calls?highlight=calls/system-prefs",
            "Масштаб по умолчанию" => "appearance/text-size",
            "Личный канал" => "edit/channel",
            "Добавить аккаунт" => "edit/add-account",
            "Сочетания клавиш" => "appearance/shortcuts",
            "Экспериментальные настройки" => "experimental",
            "Обои для чатов" => "appearance/wallpapers",
            "Крупные эмодзи" => "appearance/stickers-and-emoji/emoji/large",
            "Подсказывать вместо стикеров" => "appearance/stickers-and-emoji/emoji/suggest",
            "Предлагать популярные стикеры" => "appearance/stickers-and-emoji/suggest-by-emoji",
            "Реакция по двойному нажатию" => {
                "appearance/stickers-and-emoji/emoji/quick-reaction"
            }
            "Тип соединения" => "advanced?highlight=advanced/connection_type",
            "Путь для сохранения" => "advanced?highlight=advanced/download_path",
            "Управление памятью устройства" => "advanced?highlight=advanced/storage",
            "Загрузки" => "advanced?highlight=advanced/downloads",
            "Спрашивать путь для сохранения файла" => {
                "advanced?highlight=advanced/ask_download"
            }
            "Автозагрузка медиа" => "advanced?highlight=advanced/auto_download",
            "В личных чатах" => "advanced?highlight=advanced/auto_download_private",
            "В группах" => "advanced?highlight=advanced/auto_download_groups",
            "В каналах" => "advanced?highlight=advanced/auto_download_channels",
            "Показывать название чата" => {
                "advanced?highlight=advanced/title_chat_name"
            }
            "Показывать активный аккаунт" => {
                "advanced?highlight=advanced/title_account_name"
            }
            "Счётчик непрочитанных сообщений" => {
                "advanced?highlight=advanced/title_total_unread"
            }
            "Системная рамка окна" => "advanced?highlight=advanced/native_frame",
            "Интеграция в систему"=>"advanced?highlight=advanced/system_integration",
            "Показывать иконку в трее"=>"advanced?highlight=advanced/tray",
            "Показывать иконку на панели задач"=>"advanced?highlight=advanced/taskbar",
            "Использовать монохромную иконку"=>"advanced?highlight=advanced/monochrome_icon",
            "При закрытии сворачивать на панель задач"=>"advanced?highlight=advanced/close_to_taskbar",
            "Запускать Telegram при запуске системы"=>"advanced?highlight=advanced/autostart",
            "Запускать в свёрнутом виде"=>"advanced?highlight=advanced/start_minimized",
            "Восстанавливать последние окна"=>"advanced?highlight=advanced/restore_windows",
            "Добавить в меню \"Отправить...\""=>"advanced?highlight=advanced/sendto",
            "Telegram Premium" => "premium",
            "Мои звёзды" => "stars",
            "Telegram для бизнеса" => "business",
            _ => return None,
        })
    }

    fn key(self) -> &'static str {
        self.ayu_id
            .or(self.route)
            .or_else(|| self.telegram_path())
            .unwrap_or(self.title)
    }

    fn link(self) -> Option<String> {
        self.ayu_id
            .and_then(crate::ayu::links::settings_link)
            .or_else(|| {
                self.telegram_path()
                    .map(|path| if path.starts_with('?') {
                        format!("tg://settings{path}")
                    } else {
                        format!("tg://settings/{path}")
                    })
            })
    }
}

// These are CodeBlock routes in core/deep_links/deep_links_settings.cpp,
// not SettingsControl paths. Opening one locates a setting, never writes it.
macro_rules! notification_routes {
    ($category:literal) => {[
        concat!("notifications/",$category),
        concat!("notifications/",$category,"/edit"),
        concat!("notifications/",$category,"/show"),
        concat!("notifications/",$category,"/sound"),
        concat!("notifications/",$category,"/add-exception"),
        concat!("notifications/",$category,"/delete-exceptions"),
    ]};
}
const NOTIFY_ROUTES:[[&str;6];3]=[
    notification_routes!("private-chats"),
    notification_routes!("groups"),
    notification_routes!("channels"),
];
fn notification_route(key:&str)->Option<Entry>{
    let (index,route)=NOTIFY_ROUTES.iter().flat_map(|row|row.iter().copied().enumerate()).find(|(_,url)|*url==key)?;
    let title=match index {
        2=>"Включить уведомления",
        3=>"Звук",
        4=>"Добавить исключение",
        5=>"Удалить все исключения",
        _=>"",
    };
    Some(Entry{highlight:!title.is_empty(),..notification(title,route,"")})
}

pub(super) fn telegram_target(url: &str) -> Option<&'static str> {
    let suffix = url.strip_prefix("tg://settings")?;
    let path = if suffix.starts_with('?') { suffix } else { suffix.strip_prefix('/')? };
    if let Some(route) = super::power::route(path) {
        return Some(route);
    }
    if let Some(id) = path.strip_prefix("experimental/") { return super::experimental::resolve(id); }
    if path=="experimental" {return Some("experimental");}
    if let Some(entry)=notification_route(path){return entry.route;}
    ENTRIES
        .iter()
        .find(|e| e.telegram_path() == Some(path))
        .map(|e| e.key())
}

// These are passive CheckViews in Settings::Search. The entire row,
// including its checkmark, navigates without toggling the preference.
fn search_check(app: &RAyugramApp, entry: Entry) -> Option<bool> {
    let view = &app.appearance;
    if let Some(check) = entry.ayu_id.and_then(checks::find) {
        return Some((check.read)(&app.ayu));
    }
    Some(match entry.ayu_id {
        _ if entry.page == SettingsPage::Chat => match entry.title {
            super::appearance::ADAPTIVE_LABEL => view.adaptive_for_wide,
            "Крупные эмодзи" => view.large_emoji,
            "Автозамена эмодзи" => view.emoji_input.replace,
            "Подсказка эмодзи" => view.emoji_input.suggest,
            "Подсказывать вместо стикеров" => view.emoji_input.animated,
            "Предлагать популярные стикеры" => view.emoji_input.by_emoji,
            "Зациклить анимацию" => view.loop_animated_stickers,
            "Кнопка ответа в сообщениях" => view.corner_reply,
            "Кнопка реакции в сообщениях" => view.corner_reaction,
            _ => return None,
        },
        _ => return None,
    })
}

fn available(app: &RAyugramApp, entry: Entry) -> bool {
    if let Some(key) = entry.promo_id() {
        let business = entry.page == SettingsPage::Business;
        let order = app.store_settings.premium.as_ref().map(|promo| {
            if business { &promo.business_features } else { &promo.features }
        });
        if let Some(ids) = order.filter(|ids| !ids.is_empty()) {
            return ids.iter().any(|id| id == key || (key == "infinite_reactions" && id == "unique_reactions"));
        }
        return business || super::settings_store::PREMIUM_FALLBACK.contains(&key);
    }
    match entry.ayu_id {
        Some("deletedMark" | "editedMark") => !app.ayu.replace_bottom_info_with_icons,
        Some("showAddFilterInContextMenu") => app.ayu.filters_enabled,
        Some("showBotsInDrawer") => app.extras.has_drawer_bots(),
        Some(
            "hideNotificationBadge" | "showStreamerToggleInTray" | "showStreamerToggleInDrawer",
        ) => cfg!(any(target_os = "windows", target_os = "macos")),
        _ if entry.route.is_some_and(|r|r.starts_with("privacy?highlight=privacy/file_confirmations")) =>
            super::settings_privacy::extensions::available(&app.settings.downloads),
        _ if entry.title=="Использовать монохромную иконку"=>cfg!(windows)&&app.settings.desktop.mode.tray(),
        _ if entry.title=="Запускать в свёрнутом виде"=>cfg!(windows)&&app.settings.desktop.autostart,
        _ if entry.title=="При закрытии сворачивать на панель задач"=>cfg!(windows)&&!app.settings.desktop.mode.tray(),
        _ if entry.title == "Путь для сохранения" => !app.settings.downloads.ask,
        _ if entry.route == Some("appearance?highlight=chat/sensitive-content") => app.themes.content_visible(&app.ayu),
        _ if entry.title == "Подсказывать вместо стикеров" => app.appearance.emoji_input.suggest && super::settings_store::is_premium(app),
        _ if entry.title == "Добавить аккаунт" => app.accounts.can_add(),
        _ if entry.title == "Выбрать фотографию" => !app.ayu.streamer_mode,
        _ if matches!(entry.title,"Показывать активный аккаунт"|"Показывать уведомления от"|"Все аккаунты") => {
            app.accounts.rows.len() > 1
        }
        _ => true,
    }
}

fn navigate(app: &mut RAyugramApp, entry: Entry) {
    if entry.highlight {
        locate(&app.context, highlight_key(entry));
    } else {
        app.context.data_mut(|data| data.remove::<Highlight>(highlight_id()));
    }
    if entry.page == SettingsPage::AyuFilters {
        app.ayu_filter_ui.reset();
    }
    if entry.page == SettingsPage::Shortcuts {
        super::shortcuts::open(&app.context.clone(), app);
        return;
    }
    app.open_settings(entry.page);
    if entry.page == SettingsPage::Notifications {
        app.notification_settings.open_search(entry.key());
    }
    if entry.page == SettingsPage::Privacy && !entry.highlight && entry.path == PRIVACY {
        app.privacy_overview.open_keys_from_search();
    }
}

pub(super) fn open_link(app: &mut RAyugramApp, key: Option<&str>) {
    if key.is_some_and(|key| super::power::open_link(app, key)) {
        return;
    }
    if let Some(key) = key && (key=="experimental" || super::experimental::resolve(key).is_some()) {
        app.open_settings(SettingsPage::Experimental);
        if let Some(id)=super::experimental::resolve(key){
            locate(&app.context, id);
        }
        return;
    }
    let key=match key{
        Some("crashlytics")=>Some("crashReporting"),
        other=>other,
    };
    if let Some(entry) = key.and_then(notification_route).or_else(||ENTRIES
        .iter()
        .copied()
        .find(|e| key == Some(e.key()) && available(app, *e)))
    {
        navigate(app, entry);
    } else {
        app.open_settings(SettingsPage::Ayu);
    }
}

enum MenuChoice {
    Copied,
    Remove,
}

// Settings::Search uses popupMenuWithIcons. The whole menu takes the
// natural width of its widest action, including the conditional second row.
fn result_menu(response: &egui::Response, entry: Entry, recent: bool) -> Option<MenuChoice> {
    use crate::telegram::store_settings::bot_payments::label;

    let mut choice = None;
    egui::Popup::context_menu(response)
        .frame(super::chats::popup_frame().inner_margin(egui::Margin::symmetric(0, 5)))
        .show(|ui| {
            let link = entry.link();
            let copy = link.as_ref().map(|_| label("lng_context_copy_link", 0, "Копировать ссылку", &[]));
            let remove = recent.then(|| label("lng_recent_remove", 0, "Убрать из недавних", &[]));
            let labels = [copy.as_deref(), remove.as_deref()].into_iter().flatten().collect::<Vec<_>>();
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.set_width(super::peer_info::menu_width(ui, 156., &labels).min(300.));
            let mut action = |image: &'static [u8], title: &str| {
                let icon = super::appearance::source_texture(ui, image);
                super::chats::menu_row(ui, Some(&icon), title, color("windowFg")).clicked()
            };
            if let (Some(url), Some(text)) = (link, copy)
                && action(include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/link.png"), &text)
            {
                ui.ctx().copy_text(url);
                choice = Some(MenuChoice::Copied);
            } else if let Some(text) = remove
                && action(include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/delete.png"), &text)
            {
                choice = Some(MenuChoice::Remove);
            }
            if choice.is_some() {
                ui.close();
            }
        });
    choice
}

fn localized_title(entry:Entry)->&'static str{
    match entry.route{
        Some("privacy?highlight=privacy/file_confirmations")=>super::settings_privacy::extensions::title(),
        Some("privacy?highlight=privacy/file_confirmations_button")=>super::settings_privacy::extensions::label(),
        Some("appearance?highlight=chat/adaptive-layout") => super::appearance::adaptive_label(),
        Some("appearance?highlight=chat/my-stickers") => super::emoji_panel::packs::label(),
        Some("appearance?highlight=chat/emoji-sets") => super::emoji_panel::emoji::sets::title(),
        _=>entry.title,
    }
}

fn highlight_key(entry: Entry) -> &'static str {
    match entry.ayu_id {
        Some(key @ ("showAttachPopup" | "showEmojiPopup")) => key,
        // A nested check has a search result but no highlight widget of
        // its own. Never match an unrelated row that shares the label.
        Some(key) if key.contains('/') => key,
        _ if entry.route == Some("appearance?highlight=chat/quick-dialog-action") => "chat/quick-dialog-action",
        _ => localized_title(entry),
    }
}

// Settings::SetupCopyLinkMenus attaches links to the control in its section.
// The compose button and its hover popup share a label but have distinct IDs.
fn section_id(ui: &egui::Ui) -> Id {
    ui.scope_id().with("settings-row-section")
}

pub(super) fn begin_rows(ui: &egui::Ui, page: SettingsPage) {
    ui.data_mut(|d| d.insert_temp(section_id(ui), (page, false)));
}

pub(super) fn popup_rows(ui: &egui::Ui) {
    ui.data_mut(|d| d.insert_temp(section_id(ui), (SettingsPage::AyuChats, true)));
}

fn copy_id() -> Id {
    Id::unique("settings-control-link-copied")
}

pub(super) fn take_copy(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(copy_id()).unwrap_or(false))
}

pub(super) fn row(ui: &mut egui::Ui, title: &str, response: &egui::Response) {
    let scope = ui.data(|d| d.get_temp::<(SettingsPage, bool)>(section_id(ui)));
    let key = match (scope, title) {
        (Some((SettingsPage::AyuChats, true)), "Вложение") => "showAttachPopup",
        (Some((SettingsPage::AyuChats, true)), "Эмодзи и стикеры") => "showEmojiPopup",
        _ => title,
    };
    highlight(ui, key, response.rect);
    let Some((page, _)) = scope else { return };
    if !response.secondary_clicked() && !egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(response)) {
        return;
    }
    // Ayu's SetupCopyLinkMenus only attaches to controls with an ayu/ id.
    // Standard Telegram settings expose their links in search results only.
    if let Some(entry) = ENTRIES.iter().copied()
        .find(|e| e.ayu_id.is_some() && e.page == page && highlight_key(*e) == key)
        && matches!(result_menu(response, entry, false), Some(MenuChoice::Copied))
    {
        ui.data_mut(|d| d.insert_temp(copy_id(), true));
    }
}

fn recent_indices(app: &RAyugramApp) -> Vec<usize> {
    app.settings
        .recent_settings
        .get(&app.account.id.to_string())
        .into_iter()
        .flatten()
        .take(32)
        .filter_map(|key| ENTRIES.iter().position(|entry| entry.key() == key)
            // Older builds saved the title before these rows had links.
            .or_else(|| ENTRIES.iter().position(|entry| entry.title == key)))
        .collect()
}

fn update_recent(app: &mut RAyugramApp, entry: Entry, add: bool) {
    // Search::bumpRecentEntry ignores section buttons without a control id.
    if app.account.id <= 0 || (add && !entry.highlight && entry.ayu_id.is_none() && entry.route.is_none()) {
        return;
    }
    let list = app
        .settings
        .recent_settings
        .entry(app.account.id.to_string())
        .or_default();
    list.retain(|key| key != entry.key() && key != entry.title);
    if add {
        list.insert(0, entry.key().to_string());
    }
    list.truncate(32);
    app.settings_save_after =
        Some(std::time::Instant::now() + std::time::Duration::from_millis(500));
}

pub(super) fn results(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    super::settings_store::prefetch_promo(app);
    let recent = app.settings_search.trim().is_empty();
    let seen = recent_indices(app);
    let mut hits = if recent {
        seen.clone()
    } else {
        matches_with(app.store_settings.promo_index.as_ref().unwrap_or_else(|| default_index()), &app.settings_search)
    };
    hits.retain(|&index| available(app, ENTRIES[index]));
    if hits.is_empty() {
        if !recent {
            ui.add_space(22.0);
            super::appearance::setting_title_row(ui, "Нет результатов");
            ui.add_space(22.0);
        }
        return;
    }
    if recent {
        super::appearance::subsection_title(ui, "Недавние");
    }
    let navigation = ui
        .ctx()
        .data(|data| data.get_temp::<(i32, bool)>(navigation_id()))
        .unwrap_or_default();
    let mut selected = ui.ctx().data(|data| data.get_temp::<usize>(selection_id()));
    let hover_id = Id::unique("settings-search-hover");
    if navigation.0 != 0 {
        let start = selected.or_else(|| ui.ctx().data(|data| data.get_temp::<usize>(hover_id)));
        selected = match start {
            None | Some(0) if navigation.0 < 0 => None,
            None => Some(0),
            Some(i) => Some(
                i.saturating_add_signed(navigation.0 as isize)
                    .min(hits.len() - 1),
            ),
        };
        ui.ctx().data_mut(|data| {
            data.remove::<usize>(selection_id());
            if let Some(i) = selected {
                data.insert_temp(selection_id(), i);
            }
        });
    }
    let mut activated = navigation
        .1
        .then(|| hits[selected.unwrap_or(0).min(hits.len() - 1)]);
    let mut hovered = None;
    for (visible, index) in hits.into_iter().enumerate() {
        let entry = ENTRIES[index];
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), Sense::click());
        let keyboard_active = selected == Some(visible);
        if keyboard_active && navigation.0 != 0 {
            response.scroll_to_me(None);
        }
        if response.hovered() {
            hovered = Some(visible);
            if navigation.0 == 0 && ui.input(|i| i.pointer.is_moving()) {
                selected = None;
                ui.ctx()
                    .data_mut(|data| data.remove::<usize>(selection_id()));
            }
        }
        if (response.hovered() && selected.is_none()) || keyboard_active {
            ui.painter().rect_filled(rect, 0.0, color("windowBgOver"));
        }
        let category =
            category_icon(entry).map(|bytes| super::appearance::source_texture(ui, bytes));
        let icon = category
            .as_ref()
            .or_else(|| entry.icon.map(|icon| &app.assets.menu[&icon]));
        let check = search_check(app, entry);
        let inset = if icon.is_some() || check.is_some() { 60.0 } else { 22.0 };
        if let Some(icon) = icon {
            paint_icon(
                ui.painter(),
                icon,
                Rect::from_center_size(
                    rect.left_center() + egui::vec2(32.0, 0.0),
                    Vec2::splat(24.0),
                ),
                color("windowBoldFg"),
            );
        } else if let Some(checked) = check {
            let mark = Rect::from_center_size(rect.left_center() + egui::vec2(31., 0.), Vec2::splat(22.));
            super::controls::check_with_id(ui, ui.scope_id().with(("search-check", entry.key())), mark, checked, false);
            ui.painter().rect_filled(mark, 0., color("boxBg").gamma_multiply(0.5));
        }
        let label = if entry.promo_id().is_some() {
            entry.promo_title(app.store_settings.premium.as_ref())
        } else {
            localized_title(entry)
        };
        for (value, y, font, ink) in [
            (
                label,
                14.0,
                FontId::proportional(14.0),
                "windowBoldFg",
            ),
            (
                entry.path,
                35.0,
                FontId::proportional(13.0),
                "windowSubTextFg",
            ),
        ] {
            paint_left_elided(
                ui,
                rect.translate(egui::vec2(0.0, y - 24.0)),
                value,
                font,
                color(ink),
                rect.left() + inset,
                rect.right() - 22.0,
            );
        }
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        if response.clicked() {
            activated = Some(index);
        }
        let in_recent = seen.contains(&index);
        if entry.ayu_id.is_some() || entry.telegram_path().is_some() || in_recent {
            match result_menu(&response, entry, in_recent) {
                Some(MenuChoice::Copied) => app.suggestion.link_copied(),
                Some(MenuChoice::Remove) => {
                    update_recent(app, entry, false);
                    ui.ctx().data_mut(|data| data.remove::<usize>(selection_id()));
                }
                None => {}
            }
        }
    }
    ui.ctx().data_mut(|data| {
        data.remove::<usize>(hover_id);
        if let Some(i) = hovered {
            data.insert_temp(hover_id, i);
        }
    });
    if let Some(index) = activated {
        let entry = ENTRIES[index];
        update_recent(app, entry, true);
        let query = app.settings_search.clone();
        navigate(app, entry);
        if !app.settings_search_active && app.show_settings {
            app.settings_search_return.push((app.settings_page, query));
        }
    }
}

#[derive(Clone, Copy)]
struct Highlight {
    target: &'static str,
    started: f64,
    // Content coordinates remain stable on a normal scroll, but change
    // when a late cloud-theme / folder response inserts preceding rows.
    target_y: Option<f32>,
    manual: bool,
}

pub(super) fn locate(ctx: &egui::Context, target: &'static str) {
    let started = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(highlight_id(), Highlight { target, started, target_y: None, manual: false }));
    ctx.request_repaint();
}

// Settings::HighlightOverlay uses windowBgActive at 40% opacity, a 400 ms
// delay, 600 ms cubic fades and a 400 ms hold. Only the fades are animations.
fn progress(elapsed: f64, animate: bool) -> f32 {
    if elapsed < 0.4 || elapsed >= 2.0 {
        0.
    } else if !animate {
        if elapsed < 0.8 { 1. } else { 0. }
    } else if elapsed < 1. {
        1. - ((1. - elapsed) / 0.6).powi(3) as f32
    } else if elapsed < 1.4 {
        1.
    } else {
        1. - ((elapsed - 1.4) / 0.6).powi(3) as f32
    }
}

// HighlightOverlay is raised above the control, including text and icons.
// Row helpers may still be painting the control when its bounds are known.
#[derive(Clone, Copy)]
struct Overlay {
    rect: Rect,
    clip: Rect,
    radius: f32,
    fill: egui::Color32,
}

pub(super) fn finish_rows(ui: &egui::Ui) {
    if let Some(overlay) = ui.data_mut(|data| {
        let item = data.get_temp::<Overlay>(highlight_id())?;
        data.remove::<Overlay>(highlight_id());
        Some(item)
    }) {
        ui.painter()
            .with_clip_rect(overlay.clip)
            .rect_filled(overlay.rect, overlay.radius, overlay.fill);
    }
}

fn show_highlight(ui: &egui::Ui, title: &str, rect: Rect, radius: f32) {
    let Some(mut state) = ui.data(|d| d.get_temp::<Highlight>(highlight_id())) else {
        return;
    };
    if title != state.target {
        return;
    }
    let elapsed = ui.input(|i| i.time) - state.started;
    if elapsed >= 2. {
        ui.data_mut(|d| d.remove::<Highlight>(highlight_id()));
        return;
    }
    let y = rect.center().y - ui.max_rect().top();
    let moved = state.target_y.is_none_or(|last| (last - y).abs() >= 1.);
    let manual = !state.manual && state.target_y.is_some() && ui.input(|i| {
        i.pointer.any_pressed() || i.smooth_scroll_delta.y != 0.
            || i.events.iter().any(|e| matches!(e, egui::Event::MouseWheel { .. }
                | egui::Event::Key { pressed: true, .. }))
    });
    if manual || moved {
        state.manual |= manual;
        if !state.manual {
            // Premium starts with a pinned, expanded cover in the reference.
            // The egui scroll area also contains the collapsible part, so
            // center only inside the space left below the original cover.
            let premium = ui.data(|d| matches!(
                d.get_temp::<(SettingsPage, bool)>(section_id(ui)),
                Some((SettingsPage::Premium, _))
            ));
            let target = if premium {
                rect.translate(egui::vec2(0., -0.5 * super::settings_store::cover_height(ui)))
            } else {
                rect
            };
            ui.scroll_to_rect_animation(target, Some(egui::Align::Center), egui::style::ScrollAnimation::none());
        }
        state.target_y = Some(y);
        ui.data_mut(|d| d.insert_temp(highlight_id(), state));
    }
    if !rect.is_positive() {
        return; // No recommendations to draw. Still scroll to the insertion point.
    }
    if elapsed < 0.4 {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(0.4 - elapsed));
        return;
    }
    let animated = super::power::effective(ui.ctx()).interface;
    let alpha = progress(elapsed, animated) * 0.4;
    if alpha > 0. {
        let fill = color("windowBgActive").gamma_multiply(alpha);
        if ui.layer_id().id == super::ayu_settings::panel_id() {
            let overlay = Overlay { rect, clip: ui.clip_rect(), radius, fill };
            ui.data_mut(|data| data.insert_temp(highlight_id(), overlay));
        } else {
            // Standalone power-saving groups have already painted their contents.
            ui.painter().rect_filled(rect, radius, fill);
        }
    }
    if animated {
        ui.ctx().request_repaint();
    } else if elapsed < 0.8 {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(0.8 - elapsed));
    }
}

pub(super) fn highlight(ui: &egui::Ui, title: &str, rect: Rect) {
    show_highlight(ui, title, rect, 0.);
}

pub(super) fn highlight_label(ui: &egui::Ui, title: &str, text: Rect) {
    show_highlight(ui, title, text.expand2(egui::vec2(3., 0.)), 3.);
}

pub(super) fn highlight_choice(ui: &egui::Ui, title: &str, rect: Rect) {
    show_highlight(ui, title, rect, 6.);
}

pub(super) fn highlight_round(ui: &egui::Ui, title: &str, rect: Rect) {
    show_highlight(ui, title, rect, rect.width() / 2.);
}

#[test]
fn ayu_search_targets_use_original_unique_keys_and_round_trip() {
    use crate::ayu::links::{AyuLink, parse_ayu_link, settings_link};
    let mut keys = std::collections::HashSet::new();
    for entry in ENTRIES {
        assert!(keys.insert(entry.key()), "duplicate key {}", entry.key());
        if entry.telegram_path().is_some() {
            assert_eq!(telegram_target(&entry.link().unwrap()), Some(entry.key()));
        }
        let Some(key) = entry.ayu_id else { continue };
        let link = settings_link(key).unwrap();
        assert_eq!(
            parse_ayu_link(&link),
            Some(AyuLink::Settings {
                setting: Some(key.into())
            })
        );
        assert!(
            matches(entry.title)
                .iter()
                .any(|&i| ENTRIES[i].ayu_id == Some(key))
        );
    }
    assert_eq!(
        ENTRIES[matches("закруг ават")[0]].ayu_id,
        Some("avatarCorners")
    );
}

#[test]
fn privacy_search_keeps_distinct_row_section_and_child_destinations() {
    let keys = |q| matches(q).into_iter().map(|i| ENTRIES[i].key()).collect::<Vec<_>>();
    assert_eq!(keys("парол"), ["privacy?highlight=security/passcode", "privacy?highlight=security/cloud_password"]);
    assert_eq!(keys("сеанс"), [
        "privacy?highlight=security/sessions", "devices", "devices?highlight=sessions/other",
        "devices/auto-terminate", "devices/terminate-sessions"
    ]);
    assert_eq!(keys("автоуд"), ["privacy?highlight=security/ttl", "privacy/auto-delete"]);
    assert_eq!(keys("таймеру"), ["privacy/auto-delete?highlight=auto-delete/period"]);
    assert_eq!(keys("подсказка людей")[0], "privacy?highlight=privacy/top_peers_toggle");
    assert_eq!(keys("платежах")[0], "privacy/data-settings/clear-payment-info");
    assert!(matches("сеанс").iter().map(|&i| category_icon(ENTRIES[i]).is_some())
        .eq([true, true, false, false, false]));
}

#[test]
fn calls_search_distinguishes_all_five_sections_and_their_icons() {
    let rows: Vec<_> = matches("звон").into_iter()
        .map(|i| (ENTRIES[i].key(), category_icon(ENTRIES[i]).is_some())).collect();
    assert_eq!(rows, [
        ("notifications?highlight=notifications/calls", false),
        ("privacy?highlight=privacy/calls", false),
        ("calls?highlight=calls/accept", false),
        ("notifications?highlight=notifications/calls/accept", true),
        ("showCallsInDrawer", true),
    ]);
}

#[test]
fn setting_search_matches_prefixes_and_ranks_full_matches_first() {
    let hits = matches("ЗВУК");
    assert_eq!(hits.iter().map(|&i|ENTRIES[i].title).collect::<Vec<_>>(),[
        "Звук","Звук и камера","Перейти к системным настройкам звука","Уведомления и звуки",
        "Учитывать чаты без звука","Учитывать чаты без звука в папках","Звук","Отправлять без звука",
    ]);
    assert!(
        hits.iter()
            .any(|&index| ENTRIES[index].title == "Перейти к системным настройкам звука")
    );
    assert_eq!(ENTRIES[matches("КРУП ЭМОД")[0]].title, "Крупные эмодзи");
    assert_eq!(ENTRIES[matches("звезды")[0]].page, SettingsPage::Stars);
    assert!(matches("...").is_empty());
}

#[test]
fn russian_search_orders_results_by_match_count_depth_and_title() {
    let mut app=RAyugramApp::isolated(&egui::Context::default());
    app.ayu.filters_enabled=false;
    let rows:Vec<_>=matches("ф").into_iter()
        .filter(|&i|available(&app,ENTRIES[i]))
        .map(|i|ENTRIES[i].title).collect();
    assert_eq!(
        rows,
        [
            "Выбрать фотографию",
            "Выбрать файл",
            "Расширенное форматирование",
            "Спрашивать путь для сохранения файла",
            "Фотографии профиля",
            "Включить общие фильтры в чатах",
            "Включить фильтры",
            "Общие фильтры",
            "Отключить кастомные фоны",
            "Показывать ф-ию снимка сообщений",
            "Фильтр \"Zalgo\"",
            "Фильтры"
        ]
    );
}

#[test]
fn file_search_tracks_presence_of_persisted_exceptions() {
    let mut app=RAyugramApp::isolated(&egui::Context::default());
    let hits=|app:&RAyugramApp|matches("extensions").into_iter().filter(|&i|available(app,ENTRIES[i]))
        .filter_map(|i|ENTRIES[i].telegram_path()).filter(|r|r.contains("privacy/file_confirmations")).count();
    assert_eq!(hits(&app),0);
    app.settings.downloads.no_warning_extensions.insert("apk".into());
    assert_eq!(hits(&app),2);
    app.settings.downloads.no_warning_extensions.clear();
    app.settings.downloads.skip_ip_warning=true;
    assert_eq!(hits(&app),2);
    app.settings.downloads.skip_ip_warning=false;
    assert_eq!(hits(&app),0);
    assert!(matches("загрузки").iter().any(|&i|ENTRIES[i].telegram_path()==Some("advanced?highlight=advanced/downloads")));
}

#[test]
fn notification_search_keeps_parent_and_child_distinct_and_in_desktop_order(){
    let mut app=RAyugramApp::isolated(&egui::Context::default());
    let rows:Vec<_>=matches("уведом").into_iter().map(|i|ENTRIES[i]).filter(|e|available(&app,*e)).collect();
    #[cfg(windows)]
    assert_eq!(rows.iter().map(|e|e.title).collect::<Vec<_>>(),[
        "В архив и без уведомлений","Использовать уведомления Windows","Уведомления и звуки","Уведомления из чатов",
        "Уведомления на рабочем столе","Включить уведомления","Отключить задержку уведомлений","Сигнал уведомлений",
        "Скрыть счётчик уведомлений на иконке","Скрыть счётчики уведомлений на папках"
    ]);
    let row=*rows.iter().find(|e|e.title=="Сигнал уведомлений").unwrap();
    assert_eq!(row.path,PRIVATE_NOTIFICATIONS);
    assert!(row.link().is_none()&&category_icon(row).is_none());
    navigate(&mut app,row);
    assert_eq!(app.notification_settings.title(),Some("Личные чаты"));
    assert!(!app.notification_settings.back());
    let hits:Vec<_>=matches("реакц").into_iter().map(|i|ENTRIES[i]).filter(|e|e.title=="Реакции").collect();
    assert_eq!(hits.len(),2);
    assert!(hits.iter().all(|e|category_icon(*e).is_some()));
    navigate(&mut app,hits[0]);
    assert!(app.notification_settings.title().is_none()&&hits[0].link().is_some());
    navigate(&mut app,hits[1]);
    assert_eq!(app.notification_settings.title(),Some("Уведомления о реакциях"));
}

#[test]
fn notification_code_links_locate_but_never_reset_exceptions(){
    let mut app=RAyugramApp::isolated(&egui::Context::default());
    for (routes,title) in NOTIFY_ROUTES.iter().zip(["Личные чаты","Группы","Каналы"]){
        for path in routes{
            let target=telegram_target(&format!("tg://settings/{path}"));
            assert_eq!(target,Some(*path));
            open_link(&mut app,target);
            assert_eq!(app.notification_settings.title(),Some(title));
            assert!(!app.notification_settings.back());
        }
    }
    assert!(telegram_target("tg://settings/notifications/groups/not-a-command").is_none());
}

#[test]
fn chat_settings_search_follows_desktop_order_and_resolves_control_links() {
    let labels = |word| matches(word).iter().map(|&i| ENTRIES[i].title).collect::<Vec<_>>();
    assert_eq!(labels("темы"), [
        "Настройки темы", "Пользовательские темы", "Смена темы на ночную", "Темы",
    ]);
    assert_eq!(labels("папк"), [
        "Папки с чатами", "Рекомендованные папки", "Создать новую папку",
        "Учитывать чаты без звука в папках", "Скрыть счётчики уведомлений на папках",
    ]);
    assert_eq!(labels("цвет"), [
        "Выберите акцентный цвет", "Цвет имени", "Цвета имени и профиля", "Отключить цветные ответы",
    ]);
    assert_eq!(labels("заряд"), [super::power::MENU_TITLE; 2]);
    for term in ["темы", "папк", "заряд", "сочетан", "акцент", "орфогр"] {
        for i in matches(term) {
            let row = ENTRIES[i];
            if row.ayu_id.is_none() {
                let url = row.link().unwrap_or_else(|| panic!("{}", row.title));
                assert_eq!(telegram_target(&url), Some(row.key()), "{url}");
            }
        }
    }
    assert_eq!(telegram_target("tg://settings?highlight=main/power"), Some("?highlight=main/power"));
    assert_eq!(telegram_target("tg://settingsx?highlight=main/power"), None);
}

#[test]
fn control_highlight_is_delayed_and_respects_disabled_animations() {
    assert_eq!(progress(0.39, true), 0.);
    assert_eq!(progress(0.7, true), 0.875);
    assert_eq!(progress(1.2, true), 1.);
    assert_eq!(progress(1.7, true), 0.875);
    assert_eq!(progress(2., true), 0.);
    assert_eq!(progress(0.39, false), 0.);
    assert_eq!(progress(0.41, false), 1.);
    assert_eq!(progress(0.8, false), 0.);
}

#[test]
fn chat_search_matches_ayu_rows_and_order() {
    let rows = |q| matches(q).iter().map(|&i| ENTRIES[i].title).collect::<Vec<_>>();
    assert_eq!(rows("широк"), [super::appearance::ADAPTIVE_LABEL]);
    assert_eq!(rows("эмодзи"), [
        "Автозамена эмодзи", "Анимированные эмодзи", "Выбрать набор эмодзи", "Крупные эмодзи",
        "Подсказка эмодзи", "Стикеры и эмодзи", "Эмодзи-статусы", "Эмодзи и стикеры", "Эмодзи и стикеры",
    ]);
    assert_eq!(rows("стикер"), [
        "Подсказывать вместо стикеров", "Предлагать популярные стикеры", "Редактировать наборы стикеров",
        "Стикеры и эмодзи", "Эксклюзивные стикеры", "Бесконечные недавние стикеры", "Для стикеров",
        "Отключить приветственный стикер", "Показывать только добавленные стикеры и смайлики",
        "Эмодзи и стикеры", "Эмодзи и стикеры",
    ]);
    assert_eq!(rows("архив"), ["В архив и без уведомлений", "Настройки архива"]);
    assert_eq!(rows("отправка"), ["Отправка по Enter"]);
    assert_eq!(rows("смайлики"), ["Показывать только добавленные стикеры и смайлики"]);
    for e in ENTRIES.iter().filter(|e| e.page == SettingsPage::Chat && e.highlight) {
        let link = e.link().unwrap_or_else(|| panic!("missing link for {}", e.title));
        assert_eq!(telegram_target(&link), Some(e.key()), "{link}");
    }
}

#[test]
fn passive_search_checks_read_the_current_preferences() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let checks = |app: &RAyugramApp, query: &str| matches(query).into_iter()
        .filter_map(|i| search_check(app, ENTRIES[i])).collect::<Vec<_>>();
    app.appearance.emoji_input.replace = false;
    app.appearance.emoji_input.suggest = true;
    app.appearance.large_emoji = false;
    assert_eq!(checks(&app, "эмодзи"), [false, false, true]);
    assert_eq!(checks(&app, "широк"), [true]);
    app.appearance.adaptive_for_wide = false;
    assert_eq!(checks(&app, "широк"), [false]);
    app.ayu.sticker_confirmation = true;
    assert!(checks(&app, "для стикеров")[0]);
    app.ayu.sticker_confirmation = false;
    assert!(!checks(&app, "для стикеров")[0]);
}

#[test]
fn nested_settings_match_the_translated_labels_and_only_accept_the_known_paths() {
    use crate::ayu::links::{AyuLink, parse_ayu_link};
    let labels = |q| matches(q).into_iter().map(|i| ENTRIES[i].title).collect::<Vec<_>>();
    assert_eq!(labels("увеличить"), ["Увеличить высоту", "Увеличить размер окна", "Увеличить ширину"]);
    assert_eq!(labels("похож"), [
        "Отключить похожие каналы", "Сворачивать похожие каналы при входе",
        "Скрыть вкладку с похожими каналами",
    ]);
    let mut app = RAyugramApp::isolated(&egui::Context::default());
    let mut seen = 0;
    for entry in ENTRIES.iter().copied() {
        let Some(c) = entry.ayu_id.and_then(checks::find) else { continue };
        seen += 1;
        assert_eq!(highlight_key(entry), c.id);
        let mut encoded = entry.link().unwrap().replace(' ', "%20");
        let link = AyuLink::Settings { setting: Some(c.id.to_string()) };
        assert_eq!(parse_ayu_link(&encoded), Some(link));
        encoded.push_str("/other");
        assert!(parse_ayu_link(&encoded).is_none());
        for checked in [true, false] {
            (c.write)(&mut app.ayu, checked);
            assert_eq!(search_check(&app, entry), Some(checked));
        }
    }
    assert_eq!(seen, 11);
}

#[test]
fn promo_results_match_native_search_and_distinguish_the_two_folder_tags_links() {
    let mut app = RAyugramApp::isolated(&egui::Context::default());
    app.account.id = 77;
    let titles = |query| matches(query).into_iter().map(|i| ENTRIES[i].title).collect::<Vec<_>>();
    assert_eq!(titles("business"), [
        "«Нет на месте»", "Адрес", "Быстрые ответы", "Вид нового чата", "Приветствия",
        "Ссылки на чат", "Теги для чатов", "Часы работы", "Чат-боты",
    ]);
    assert_eq!(titles("реклам"), ["Отключение рекламы", "Показывать рекламу", "Отключить рекламу"]);
    assert_eq!(titles("реакции"), [
        "Кнопка реакции в сообщениях", "Реакции", "Реакции без границ", "Реакции", "Скрыть реакции",
    ]);
    let mut selected = Vec::new();
    for (path, page) in [
        ("folders/show-tags", SettingsPage::Folders),
        ("business?highlight=business/tags", SettingsPage::Business),
    ] {
        let key = telegram_target(&format!("tg://settings/{path}")).unwrap();
        let i = ENTRIES.iter().position(|entry| entry.key() == key).unwrap();
        assert_eq!(ENTRIES[i].title, "Теги для чатов");
        open_link(&mut app, Some(key));
        assert_eq!(app.settings_page, page);
        update_recent(&mut app, ENTRIES[i], true);
        selected.insert(0, i);
    }
    assert_eq!(recent_indices(&app), selected);
    update_recent(&mut app, ENTRIES[selected[0]], false);
    assert_eq!(recent_indices(&app), &selected[1..]);
}

#[test]
fn promo_search_filters_server_order_and_uses_the_same_fallback_as_the_page() {
    let mut app = RAyugramApp::isolated(&egui::Context::default());
    let keys = |app: &RAyugramApp| ENTRIES.iter().filter(|e| available(app, **e))
        .filter_map(|e| e.promo_id()).collect::<Vec<_>>();
    let fallback = keys(&app);
    assert_eq!(fallback.len(), super::settings_store::PREMIUM_FALLBACK.len() + 9);
    assert!(fallback.contains(&"infinite_reactions") && !fallback.contains(&"peer_colors"));
    app.store_settings.premium = Some(crate::telegram::store_settings::Premium {
        active: true,
        status: String::new(),
        offers: Vec::new(),
        features: vec!["unique_reactions".into(), "peer_colors".into(), "unknown".into()],
        business_features: vec!["folder_tags".into()],
        labels: Default::default(),
        videos: Default::default(),
        limits: Default::default(),
        status_links: Vec::new(),
        bot: None,
        purchase_blocked: false,
    });
    assert_eq!(keys(&app), ["peer_colors", "infinite_reactions", "folder_tags"]);
}
