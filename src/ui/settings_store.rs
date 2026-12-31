use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use eframe::egui::{self, Rect, Vec2};

use super::{
    SettingsPage,
    appearance::{
        divider_text, no_icon_settings_row, section_divider, settings_row, settings_row_response,
    },
    assets::MenuIcon,
};
use crate::{
    app::RAyugramApp,
    telegram::{
        Command,
        store_settings::{
            Business, BusinessBot, BusinessLink, Flow, Gift, GiftForm, History, Premium,
            PremiumGiftOffer, Quote, Recipient, Reply, Request, Subscription, Subscriptions, Venue,
        },
    },
};

pub(super) mod artwork;

pub(super) fn premium_star(ui:&egui::Ui,rect:egui::Rect,white:bool){
    let fill=if white{artwork::StarFill::White}else{artwork::StarFill::Premium};
    artwork::draw_source_star(ui,rect,if white{"premium-category-icon"}else{"settings-premium-icon"},fill);
}

pub(in crate::ui) fn affiliate_star(ui: &egui::Ui, rect: egui::Rect) {
    artwork::draw_source_star(ui, rect, "bot-program-income", artwork::StarFill::Credits);
}

pub(super) fn rewards_programs_button(ui: &mut egui::Ui) -> bool {
    use crate::telegram::settings_security::labels::tr;
    artwork::feature_row(ui, tr("lng_credits_summary_earn_title","Заработать звёзды"),
        tr("lng_credits_summary_earn_about","Делитесь ссылками на мини-приложения и получайте долю от их дохода в звёздах."),
        "earn-starref", artwork::FeatureIcon::Png(crate::ui::channel_tools::resource!("settings/premium/business/earn_stars")), 1., None).clicked()
}

pub(super) fn existing_programs_button(ui: &mut egui::Ui) -> bool {
    use crate::telegram::settings_security::labels::tr;
    artwork::feature_row(ui, tr("lng_star_ref_existing_title","Существующие программы"),
        tr("lng_star_ref_existing_about","Программы других мини-приложений."),
        "bot-starref-existing", artwork::FeatureIcon::Png(crate::ui::channel_tools::resource!("settings/premium/business/earn_stars")), 1., None).clicked()
}
pub(crate) mod business;
mod carousel;
mod gifts;

pub(super) use gifts::gift_to;
mod premium;
mod stars;
pub(super) use stars::{prize_table, prize_value, receipt_ok};

pub(super) fn clear_receipt_toast(app: &mut RAyugramApp) {
    app.store_settings.receipt_copied_at = None;
}
pub(super) use stars::{begin_reaction_topup, credits_terms, show_reaction_topup, date_text as operation_date};
pub(super) use stars::{open_channel_programs, program_cover, program_duration, program_row, revenue_row, receipt_details, program_list, program_dialog};
pub(super) use stars::{open_invoice, show_invoice};
#[cfg(windows)]
pub(super) use stars::{invoice_viewport, open_mini_invoice};

pub(super) use business::business;
pub(super) use gifts::gift;
pub(super) use premium::{footer_height, premium, subscription_footer};
pub(super) const PREMIUM_FALLBACK: &[&str] = premium::ORDER;
pub(super) use stars::{stars, topup};

pub(super) fn stars_cover(app: &RAyugramApp) -> bool {
    stars::uses_cover(app)
}

pub(super) fn cover_height(ui: &egui::Ui) -> f32 {
    ui.data(|data| data.get_temp(egui::Id::unique(artwork::COVER_HEIGHT))).unwrap_or(202.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Query {
    Balance,
    Premium,
    PromoVideo(i64),
    History,
    Topup,
    StarsGiftRecipients,
    StarsGiftOptions,
    BotInvoice,
    ReceiptArtwork(egui::Id),
    StarsPayment,
    StarsPaymentArtwork,
    SubmitStarsPayment,
    StarsRevenue,
    StarsPrograms,
    StarsJoined,
    JoinStarsProgram,
    Subscriptions,
    SubscriptionChange,
    Business,
    BusinessTimezones,
    WorkHours,
    QuickReplies,
    QuickReplyMessages(i32),
    QuickReplyChange,
    BusinessIntroSticker(Option<i64>),
    BusinessIntroSets,
    BusinessIntroSet(i64),
    BusinessMap,
    PickerMap(u64),
    BusinessVenues(u64),
    BusinessMapAddress(i64),
    BusinessAutomation,
    BusinessBots,
    FindBusinessBot,
    SaveBusinessBot,
    BusinessRecipients,
    BusinessLinks,
    GiftRecipients,
    PremiumGifts,
    Gifts,
    GiftArtwork(i64),
    GiftForm,
    Send,
}

struct ReceiptImage {
    key: egui::Id,
    pixels: std::sync::Arc<image::RgbaImage>,
    texture: std::sync::OnceLock<egui::TextureHandle>,
}

#[derive(Default)]
pub struct State {
    pending: HashMap<Query, u64>,
    error: HashMap<Query, String>,
    desktop_error: bool,
    balance: Option<String>,
    balance_checked: Option<Instant>,
    pub(super) premium: Option<Premium>,
    pub(super) promo_index: Option<super::settings_search::SearchIndex>,
    history: Option<History>,
    filter: Flow,
    topup: Option<Vec<Quote>>,
    verify_gift: Option<String>,
    subscription: usize,
    premium_feature: Option<String>,
    carousel: carousel::State,
    #[cfg(windows)]
    pub(super) window: Option<isize>,
    expanded_topup: bool,
    stars_actions: stars::Actions,
    bot_invoice: stars::BotInvoice,
    receipt_covers: std::collections::VecDeque<ReceiptImage>,
    receipt_copied_at: Option<Instant>,
    trusted_payments: std::collections::HashSet<i64>,
    subscriptions: Option<Subscriptions>,
    open_subscription: Option<Subscription>,
    transaction: Option<crate::telegram::store_settings::Transaction>,
    business: Option<Business>,
    business_map: Option<(crate::media::presentation::geo::GeoPoint, std::sync::Arc<image::RgbaImage>)>,
    business_map_requested: Option<crate::media::presentation::geo::GeoPoint>,
    picker_map: Option<(u64, std::sync::Arc<image::RgbaImage>)>,
    business_venues: Option<(u64, Vec<Venue>)>,
    business_map_address: Option<(i64, String)>,
    business_bots: Option<Vec<BusinessBot>>,
    business_bot_search: Option<(String, Vec<Recipient>, bool)>,
    business_recipients: Option<(String, Vec<Recipient>)>,
    business_editor: Option<business::Editor>,
    business_waiting: Option<&'static str>,
    business_header: business::header::State,
    business_zones: Option<Vec<grammers_tl_types::types::Timezone>>,
    unsaved_hours: Option<business::hours::Draft>,
    quick_replies: Option<Vec<crate::telegram::store_settings::QuickReply>>,
    quick_messages: Option<(i32, Vec<crate::telegram::store_settings::QuickMessage>)>,
    quick_revision: u64,
    intro_sticker: Option<std::sync::Arc<crate::media::DecodedMedia>>,
    intro_requested: Option<Option<i64>>,
    intro_sets: Option<Vec<grammers_tl_types::types::StickerSet>>,
    intro_set: Option<(i64, Vec<grammers_tl_types::enums::Document>)>,
    business_links: Option<Vec<BusinessLink>>,
    business_link_title: String,
    business_link_message: String,
    recipients: Option<(String, Vec<Recipient>)>,
    recipient_requested: Option<(String, Instant)>,
    premium_gifts: Option<Vec<PremiumGiftOffer>>,
    gift_category: gifts::Category,
    gift_for: Option<gifts::Target>,
    gifts: Option<Vec<Gift>>,
    gift_images: HashMap<i64, std::sync::Arc<image::RgbaImage>>,
    recipient_search: String,
    gift: Option<gifts::Selection>,
    include_upgrade: bool,
    pub(super) required_stars: Option<i64>,
    message: String,
    private: bool,
    gift_form: Option<GiftForm>,
    uncertain_gift: bool,
    sent: bool,
}

impl State {
    pub(super) fn stars_available(&self)->Option<i64>{
        self.balance.as_deref()?.split(',').next()?.replace([' ', '\u{00a0}', '\u{202f}'],"").parse().ok()
    }
    pub(in crate::ui) fn voice_preview(&mut self) {
        self.premium_feature = Some("voice_to_text".into());
    }
    pub(in crate::ui) fn animated_emoji_preview(&mut self) {
        self.premium_feature = Some("animated_emoji".into());
    }
    pub(in crate::ui) fn stories_preview(&mut self) {
        self.premium_feature = Some("stories".into());
    }
    pub(in crate::ui) fn emoji_status_preview(&mut self){
        self.premium_feature=Some("emoji_status".into());
    }
    fn close_preview(&mut self) {
        self.premium_feature = None;
        self.carousel = Default::default();
        self.error.retain(|query, _| !matches!(query, Query::PromoVideo(_)));
    }

    pub(crate) fn update_preview_window(&mut self, frame: &eframe::Frame, visible: bool) {
        if !visible && self.premium_feature.is_some() {
            self.close_preview();
        }
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};

            self.window = frame.window_handle().ok().and_then(|handle| {
                match handle.as_raw() {
                    RawWindowHandle::Win32(window) => Some(window.hwnd.get()),
                    _ => None,
                }
            });
        }
        #[cfg(not(windows))]
        let _ = frame;
    }

    pub fn receive(&mut self, query: Query, token: u64, result: Result<Reply, String>) {
        if self.pending.get(&query) != Some(&token) {
            return;
        }
        self.pending.remove(&query);
        match result {
            Err(error) => {
                if matches!(query, Query::PromoVideo(_)) && self.premium_feature.is_none() {
                    return;
                }
                if query == Query::Send {
                    self.gift_form = None;
                    self.uncertain_gift = false;
                    self.balance_checked = None;
                    self.history = None;
                }
                self.error.insert(query, error);
            }
            Ok(response) => match response {
                Reply::Balance(balance) => self.balance = Some(balance),
                Reply::Premium(promo) => {
                    self.promo_index = Some(super::settings_search::SearchIndex::new(Some(&promo)));
                    self.premium = Some(promo);
                }
                Reply::PromoVideo { id, file } => {
                    if self.premium_feature.is_some() {
                        self.carousel.store_video(id, file);
                    }
                }
                Reply::History(history) => {
                    self.balance = Some(history.balance.clone());
                    if let Some(current) = &mut self.history {
                        let seen: std::collections::HashSet<_> =
                            current.rows.iter().map(|row| row.id.clone()).collect();
                        current.rows.extend(
                            history
                                .rows
                                .into_iter()
                                .filter(|row| !seen.contains(&row.id)),
                        );
                        current.next = history.next;
                        current.balance = history.balance;
                    } else {
                        self.history = Some(history);
                    }
                }
                Reply::Topup(options) => self.topup = Some(options),
                Reply::StarsGiftOptions(options) => self.stars_actions.gift_options = Some(options),
                Reply::ReceiptArtwork(image) => {
                    if let Query::ReceiptArtwork(key) = query {
                        self.receipt_covers.push_front(ReceiptImage {
                            key,
                            pixels: image,
                            texture: Default::default(),
                        });
                        self.receipt_covers.truncate(32);
                    }
                }
                Reply::BotReceipt(receipt) => self.bot_invoice.receipt = Some(receipt),
                Reply::StarsPayment(form) => self.stars_actions.checkout.open(*form),
                Reply::StarsPaymentArtwork { id, image } => {
                    self.stars_actions.checkout.set_artwork(id, image);
                }
                Reply::StarsPaymentResult(result) => {
                    self.balance_checked = None;
                    self.history = None;
                    self.subscriptions = None;
                    self.stars_actions.checkout.set_result(result);
                }
                Reply::StarsRevenue(data) => self.stars_actions.revenue = Some(data),
                Reply::StarsPrograms(data) => self.stars_actions.add_programs(data),
                Reply::StarsJoined(data) => self.stars_actions.add_joined(data),
                Reply::StarsProgramJoined(row) => self.stars_actions.program_joined(row),
                Reply::GiftVerification(url) => {
                    self.gift_form = None;
                    self.uncertain_gift = false;
                    self.verify_gift = Some(url);
                    self.gift = None;
                    self.balance_checked = None;
                    self.history = None;
                }
                Reply::Subscriptions(mut subscriptions) => {
                    if query == Query::Subscriptions
                        && let Some(current) = self.subscriptions.take()
                    {
                        let seen: std::collections::HashSet<_> =
                            current.rows.iter().map(|row| row.id.clone()).collect();
                        let mut rows = current.rows;
                        rows.extend(
                            subscriptions
                                .rows
                                .into_iter()
                                .filter(|row| !seen.contains(&row.id)),
                        );
                        subscriptions.rows = rows;
                    }
                    if let Some(open) = &self.open_subscription {
                        self.open_subscription = subscriptions
                            .rows
                            .iter()
                            .find(|row| row.id == open.id)
                            .cloned();
                    }
                    self.subscriptions = Some(subscriptions);
                }
                Reply::Business(data) => {
                    self.business = Some(data);
                    self.business_editor = None;
                }
                Reply::BusinessTimezones(zones) => self.business_zones = Some(zones),
                Reply::WorkHours(hours) => {
                    if let Some(business) = &mut self.business {
                        business.hours = hours;
                    }
                    self.unsaved_hours = None;
                }
                Reply::QuickReplies(replies) => self.quick_replies = Some(replies),
                Reply::QuickReplyMessages(id, messages) => self.quick_messages = Some((id, messages)),
                Reply::QuickReplyChanged => {
                    self.quick_revision = self.quick_revision.wrapping_add(1);
                    self.quick_replies = None;
                    self.quick_messages = None;
                    self.pending.retain(|key, _| !matches!(key, Query::QuickReplies | Query::QuickReplyMessages(_)));
                    self.error.retain(|key, _| !matches!(key, Query::QuickReplies | Query::QuickReplyMessages(_)));
                }
                Reply::BusinessIntroSticker(sticker) => {
                    if let Query::BusinessIntroSticker(id) = query && self.intro_requested == Some(id) {
                        self.intro_sticker = Some(sticker);
                    }
                }
                Reply::BusinessIntroSets(sets) => self.intro_sets = Some(sets),
                Reply::BusinessIntroSet(id, items) => self.intro_set = Some((id, items)),
                Reply::BusinessMap { point, image } => self.business_map = Some((point, image)),
                Reply::PickerMap(image) => {
                    if let Query::PickerMap(key) = query {
                        self.picker_map = Some((key, image));
                    }
                }
                Reply::BusinessVenues(places) => {
                    if let Query::BusinessVenues(key) = query {
                        self.business_venues = Some((key, places));
                    }
                }
                Reply::BusinessMapAddress(address) => {
                    if let Query::BusinessMapAddress(key) = query {
                        self.business_map_address = Some((key, address));
                    }
                }
                Reply::AutomationSaved(change) => {
                    if let Some(data) = &mut self.business {
                        change.apply(data);
                    }
                }
                Reply::BusinessBots(bots) => self.business_bots = Some(bots),
                Reply::FoundBusinessBot { search, peers, unsupported } => self.business_bot_search = Some((search, peers, unsupported)),
                Reply::BusinessBotSaved { bot, disconnect } => {
                    let bots = self.business_bots.get_or_insert_with(Vec::new);
                    bots.retain(|current| current.peer.id != bot.peer.id);
                    if !disconnect {
                        bots.push(bot);
                    }
                }
                Reply::BusinessLinks(links) => {
                    self.business_links = Some(links);
                    self.business_link_title.clear();
                    self.business_link_message.clear();
                }
                Reply::GiftRecipients { search, peers } => {
                    if query == Query::BusinessRecipients {
                        self.business_recipients = Some((search, peers));
                    } else if query == Query::StarsGiftRecipients {
                        self.stars_actions.recipients = Some((search, peers));
                    } else {
                        self.recipients = Some((search, peers));
                    }
                }
                Reply::PremiumGifts(offers) => self.premium_gifts = Some(offers),
                Reply::Gifts(gifts) => self.gifts = Some(gifts),
                Reply::GiftArtwork { id, image } => {
                    self.gift_images.insert(id, image);
                }
                Reply::GiftForm(form) => self.gift_form = Some(form),
                Reply::GiftUncertain => self.uncertain_gift = true,
                Reply::GiftSent => {
                    self.uncertain_gift = false;
                    self.sent = true;
                    self.gift_form = None;
                    self.gift = None;
                    self.message.clear();
                    self.balance_checked = None;
                    self.history = None;
                }
            },
        }
    }
}

fn request(app: &mut RAyugramApp, query: Query, action: Request) {
    if app.store_settings.pending.contains_key(&query) {
        return;
    }
    if app.worker.is_none() || app.account.id == 0 {
        app.store_settings
            .error
            .insert(query, "Нет подключения к аккаунту Telegram".into());
        return;
    }
    let token = app.next_request_id();
    app.store_settings.error.remove(&query);
    app.store_settings.pending.insert(query, token);
    app.send(Command::StoreSettings {
        account: app.account.id,
        generation: app.auth_generation,
        token,
        query,
        action,
    });
}

pub(super) fn refresh_after_gift(app:&mut RAyugramApp) {
    app.store_settings.balance_checked=None;
    app.store_settings.history=None;
    balance(app);
}

/// The settings search and the two detail pages use the same account-specific
/// feature order and language strings. Request only metadata, once per session.
pub(super) fn prefetch_promo(app: &mut RAyugramApp) {
    if app.worker.is_some() && app.account.id > 0
        && app.store_settings.premium.is_none()
        && !app.store_settings.error.contains_key(&Query::Premium)
    {
        request(app, Query::Premium, Request::Premium);
    }
}

pub(super) fn balance(app: &mut RAyugramApp) {
    let check = Instant::now();
    if app.account.id != 0
        && app
            .store_settings
            .balance_checked
            .is_none_or(|when| check.duration_since(when) >= Duration::from_secs(30))
    {
        app.store_settings.balance_checked = Some(check);
        request(app, Query::Balance, Request::Balance);
    }
}

const STAR: &[u8] =
    include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/premium/star.svg");

pub(super) fn rows(ui: &mut egui::Ui, app: &mut RAyugramApp, search: &str) -> bool {
    let entries = [
        ("Telegram Premium", SettingsPage::Premium),
        ("Мои звёзды", SettingsPage::Stars),
        ("Telegram для бизнеса", SettingsPage::Business),
        ("Отправить подарок", SettingsPage::Gift),
    ];
    let mut found = false;
    for (title, page) in entries {
        if !title.to_lowercase().contains(search) {
            continue;
        }
        found = true;
        let clicked = match page {
            SettingsPage::Premium | SettingsPage::Stars => {
                if page == SettingsPage::Stars {
                    balance(app);
                }
                let value = (page == SettingsPage::Stars)
                    .then(|| app.store_settings.balance.as_deref().filter(|v| *v != "0"))
                    .flatten();
                let row = settings_row_response(ui, 60., title, value, true, true);
                let (name, fill) = if page == SettingsPage::Stars {
                    ("settings-credits-icon", artwork::StarFill::Credits)
                } else {
                    ("settings-premium-icon", artwork::StarFill::Premium)
                };
                artwork::draw_source_star(
                    ui,
                    Rect::from_center_size(
                        row.rect.left_center() + egui::vec2(32., 0.),
                        Vec2::splat(15.),
                    ),
                    name,
                    fill,
                );
                row.clicked()
            }
            SettingsPage::Business => {
                settings_row(ui, &app.assets, MenuIcon::Shop, title, None, true).clicked()
            }
            SettingsPage::Gift => {
                settings_row(ui, &app.assets, MenuIcon::Gift, title, None, true).clicked()
            }
            _ => false,
        };
        if clicked {
            app.open_settings(page);
        }
    }
    if found && search.is_empty() {
        section_divider(ui);
    }
    found
}

pub(super) fn bot_label(app: &mut RAyugramApp) -> Option<String> {
    if app.store_settings.business_bots.is_none() && !app.store_settings.error.contains_key(&Query::BusinessBots) {
        request(app, Query::BusinessBots, Request::BusinessBots);
    }
    let bots = app.store_settings.business_bots.as_ref()?;
    Some(bots.first().map_or_else(|| "Выкл.".into(), |bot| {
        bot.peer.username.as_deref().filter(|s| !s.is_empty())
            .map(|s| format!("@{}", s.trim_start_matches('@'))).unwrap_or_else(|| bot.peer.title.clone())
    }))
}

fn load_or_retry(ui: &mut egui::Ui, app: &mut RAyugramApp, query: Query, command: Request) {
    if let Some(error) = app.store_settings.error.get(&query) {
        divider_text(ui, error);
        if !no_icon_settings_row(ui, "Повторить", None, true).clicked() {
            return;
        }
    }
    request(app, query, command);
    ui.add_space(8.);
    ui.vertical_centered(|ui| {
        ui.spinner();
    });
}

use crate::telegram::store_settings::bot_payments::price;

pub(super) fn is_premium(app: &RAyugramApp) -> bool {
    app.profile.as_ref().map_or_else(
        || {
            app.account.premium
                || app
                    .store_settings
                    .premium
                    .as_ref()
                    .is_some_and(|value| value.active)
        },
        |profile| profile.premium,
    )
}

fn field(
    ui: &mut egui::Ui,
    value: &mut String,
    hint: &str,
    limit: usize,
    multiline: bool,
) -> egui::Response {
    let editor = if multiline {
        egui::TextEdit::multiline(value).desired_rows(3)
    } else {
        egui::TextEdit::singleline(value)
    };
    let width = (ui.available_width() - 44.).max(50.);
    ui.horizontal(|ui| {
        ui.add_space(22.);
        ui.add_sized(
            [width, if multiline { 68. } else { 36. }],
            editor.hint_text(hint).char_limit(limit),
        )
    })
    .inner
}

fn show_error(ui: &mut egui::Ui, app: &RAyugramApp, query: Query) {
    if let Some(error) = app.store_settings.error.get(&query) {
        divider_text(ui, error);
    }
}

pub(super) fn navigate_back(app: &mut RAyugramApp, page: SettingsPage) -> bool {
    match page {
        SettingsPage::Business => business::go_back(app),
        SettingsPage::Gift => gifts::go_back(app),
        SettingsPage::Stars => stars::go_back(app),
        SettingsPage::Topup => {
            let from_gift = app.store_settings.required_stars.take().is_some()
                && app.store_settings.gift.is_some();
            stars::close(app);
            app.store_settings.expanded_topup = false;
            if from_gift {
                app.open_settings(SettingsPage::Gift);
            }
            from_gift
        }
        _ => false,
    }
}

pub(crate) fn close(app: &mut RAyugramApp, page: SettingsPage) {
    if matches!(page, SettingsPage::Business | SettingsPage::AccountBots) {
        business::close_editor(app);
    }
    if matches!(page, SettingsPage::Stars | SettingsPage::Topup) {
        stars::close(app);
    }
    app.store_settings.close_preview();
}

pub(super) fn subpage_title(app: &RAyugramApp, page: SettingsPage) -> Option<&'static str> {
    match page {
        SettingsPage::Business => business::editor_title(app),
        SettingsPage::Gift => gifts::title(app),
        SettingsPage::Stars => stars::title(app),
        _ => None,
    }
}

pub(super) fn keeps_settings_open(app: &RAyugramApp, page: SettingsPage) -> bool {
    page == SettingsPage::AccountBots || page == SettingsPage::Business
        && matches!(app.store_settings.business_editor,
            Some(business::Editor::Hours(_) | business::Editor::Introduction(_) | business::Editor::Bots(_)))
}

fn open_telegram(ui: &egui::Ui, app: &mut RAyugramApp, url: &str) {
    app.store_settings.desktop_error = !open_telegram_protocol(ui.ctx(), url);
}

#[cfg(windows)]
fn open_telegram_protocol(_ctx: &egui::Context, url: &str) -> bool {
    use std::ptr::null;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    let url: Vec<u16> = url.encode_utf16().chain([0]).collect();
    let verb = [b'o' as u16, b'p' as u16, b'e' as u16, b'n' as u16, 0];
    // Use the registered Telegram protocol handler. egui's Windows URL action
    // sends all schemes to the selected web browser.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            url.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    result as isize > 32
}

#[cfg(not(windows))]
fn open_telegram_protocol(ctx: &egui::Context, url: &str) -> bool {
    ctx.open_url(egui::OpenUrl::new_tab(url));
    true
}

fn show_desktop_error(ui: &mut egui::Ui, app: &RAyugramApp) {
    if app.store_settings.desktop_error {
        divider_text(
            ui,
            "Не удалось открыть Telegram. Проверьте приложение по умолчанию для ссылок Telegram.",
        );
    }
}
