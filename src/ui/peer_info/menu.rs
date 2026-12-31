use eframe::egui::{self, RectAlign, Response, Vec2};

use super::{Action, Info, View, color};
use crate::{
    app::RAyugramApp,
    model::{Chat, ChatKind},
    telegram::channel_tools::{MenuRights, Tone},
    ui::{assets::MenuIcon, channel_settings::Mode, chats::{menu_row,MenuClick}, history_menu},
};

pub(super) mod timer;
#[cfg(test)]
mod profile_tests;
use crate::telegram::history_menu::TTL_DAYS;

const SOUND_MENU_WIDTH: f32 = 230.;
const PROFILE_MENU_WIDTH: f32 = 212.;
const ACTION_MENU_SKIP: f32 = 10.;

pub(super) fn sound(
    button: &Response,
    app: &RAyugramApp,
    chat: i64,
    muted: bool,
    actions: &mut Vec<Action>,
) {
    // TopBar::setupActions and MuteMenu::FillMuteMenu use separate triggers.
    let open = if button.clicked() {
        actions.push(Action::Mute(!muted));
        Some(egui::SetOpenCommand::Bool(false))
    } else {
        button
            .secondary_clicked()
            .then_some(egui::SetOpenCommand::Bool(true))
    };
    let off = app.peer_notify(chat).and_then(|v|v.tone) == Some(Tone::None);
    let (sound_icon, sound_title, tone) = if off {
        (MenuIcon::SoundOn, "Включить звук", Tone::Default)
    } else {
        (MenuIcon::SoundOff, "Выключить звук", Tone::None)
    };
    let (mute_icon, mute_title, foreground) = if muted {
        (MenuIcon::Unmute, "Включить уведомления", "boxTextFgGood")
    } else {
        (MenuIcon::Mute, "Выключить уведомления", "attentionButtonFg")
    };
    popup(button)
        .align(RectAlign::BOTTOM_START)
        .anchor(button.rect.translate(Vec2::new(5., 0.)))
        .open_memory(open)
        .show(|ui| {
            setup(
                ui,
                menu_width(
                    ui,
                    if muted { 220. } else { SOUND_MENU_WIDTH },
                    &[
                        "Выбрать звук",
                        sound_title,
                        "Выключить на время…",
                        mute_title,
                    ],
                ),
            );
            for (icon, title, role, action) in [
                (
                    MenuIcon::SoundSelect,
                    "Выбрать звук",
                    "windowFg",
                    Action::Sounds,
                ),
                (sound_icon, sound_title, "windowFg", Action::Tone(tone)),
            ] {
                item(ui, app, icon, title, role, action, actions);
            }
            if let Some(periods) = app
                .settings
                .notifications
                .mute_periods
                .get(&app.account.id.to_string())
            {
                for &period in periods
                    .iter()
                    .filter(|period| MUTE_PERIODS.contains(period))
                {
                    let response = menu_row(
                        ui,
                        app.assets.menu.get(&MenuIcon::MuteForAny),
                        &format!("Выключить на {}", mute_period_label(period)),
                        color("windowFg"),
                    );
                    ui.painter().text(
                        response.rect.left_center() + Vec2::new(27., 2.),
                        egui::Align2::CENTER_CENTER,
                        mute_period_short(period),
                        crate::ui::theme::semibold(8.),
                        color("windowBoldFg"),
                    );
                    if response.menu_click() {
                        actions.push(Action::MuteFor(period));
                        ui.close();
                    }
                }
            }
            item(
                ui,
                app,
                MenuIcon::MuteFor,
                "Выключить на время…",
                "windowFg",
                Action::Period,
                actions,
            );
            item(
                ui,
                app,
                mute_icon,
                mute_title,
                foreground,
                Action::Mute(!muted),
                actions,
            );
        });
}

use super::bot;

pub(super) fn can_gift(app:&RAyugramApp,chat:&Chat,info:Option<&Info>)->bool {
    (chat.broadcast && info.is_some_and(|info| info.gifts_available))
        || (chat.kind == ChatKind::Private
            && !chat.bot
            && chat.id != app.account.id
            && !matches!(chat.id, 777_000 | 489000 | 1271266957))
}

fn statistics_available(chat:&Chat,info:Option<&Info>) -> bool {
    chat.id < -1_000_000_000_000 && !chat.direct_messages
        && matches!(chat.kind,ChatKind::Channel|ChatKind::Group)
        && info.is_some_and(|d|d.can_view_stats)
}

pub(super) fn more(
    button: &Response,
    app: &RAyugramApp,
    chat: &Chat,
    info: Option<&Info>,
    rights: Option<MenuRights>,
    actions: &mut Vec<Action>,
) {
    let rights = rights.unwrap_or_default();
    let grouped = matches!(chat.kind, ChatKind::Channel | ChatKind::Group);
    let grouped_actions = grouped && !chat.direct_messages;
    let bot = info.and_then(|i|i.bot.as_ref());
    let timer = info.and_then(|i| timer::current(app, chat, i, Some(rights)));
    let can_export = history_menu::can_export(app, chat);
    let can_direct = chat.broadcast
        && (info.is_some_and(|info| info.direct.is_some())
            || app.managed_direct_inbox(chat.id).is_some());
    let can_discuss = chat.broadcast && info.is_some_and(|info| info.discussion.is_some());
    let can_gift=can_gift(app,chat,info);
    let can_stats = statistics_available(chat,info);
    let can_boost = grouped_actions && chat.id < -1_000_000_000_000
        && (rights.creator
            || info.is_some_and(|info| info.can_view_stats || info.can_post_stories));
    let can_earn =
        grouped_actions && info.is_some_and(|info| info.show_balance || info.can_view_revenue);
    let can_folder = !chat.community
        && !chat.direct_messages
        && app.filter_dialogs.contains_key(&chat.id)
        && app.filters.iter().any(|folder| folder.id != 0);
    let can_leave = grouped && rights.joined && chat.id < -1_000_000_000_000;

    let height =
        (button.ctx.content_rect().bottom() - button.rect.bottom() - ACTION_MENU_SKIP - 10.)
            .max(102.);
    popup(button)
        .align(RectAlign::BOTTOM_END)
        .align_alternatives(&[])
        .show(|ui| {
            let labels = [
                if grouped && rights.invite_members { if chat.broadcast { "Добавить пользователей" } else { "Добавить участников" } } else { "" },
                if can_discuss { "Просмотреть обсуждение" } else { "" },
                if can_export { "Экспорт истории чата" } else { "" },
                if grouped && rights.manage { if chat.broadcast { "Управление каналом" } else { "Управление группой" } } else { "" },
                if can_folder { "Добавить в папку" } else { "" },
                bot.and_then(|bot| bot.invite_label()).unwrap_or_default(),
                bot.filter(|bot| bot.blockable).map(bot::block_label).unwrap_or_default(),
            ];
            let width = crate::ui::chats::natural_menu_width(button, labels);
            setup(ui, width.max(PROFILE_MENU_WIDTH));
            // The popup frame and the frame measured by SubMenu must agree.
            // Otherwise the default area clips tall menus at 400 px and adds
            // its horizontal margin between the two menus.
            history_menu::menu_style(ui.style_mut());
            ui.set_max_height(height);
            let mut scroll = egui::ScrollArea::vertical()
                .id_salt(("profile-actions", chat.id))
                .max_height(height);
            if button.clicked() {
                scroll = scroll.vertical_scroll_offset(0.);
            }
            scroll
                .show(ui, |ui| {
                    if let Some(period) = timer {
                        if timer::row(ui, app, period) {
                            actions.push(Action::View(View::Ttl));
                            ui.close();
                        }
                        let (rect, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 14.),
                            egui::Sense::hover(),
                        );
                        let band = egui::Rect::from_center_size(
                            rect.center(),
                            Vec2::new(rect.width(), 6.),
                        );
                        ui.painter().rect_filled(band, 0., color("windowBgOver"));
                    }
                    if let Some(label) = bot.and_then(|b|b.invite_label()) {
                        item(ui,app,MenuIcon::Invite,label,"windowFg",Action::Bot(bot::Action::Invite),actions);
                    }
                    for (visible, icon, title, action) in [
                        (
                            rights.invite_members,
                            MenuIcon::Invite,
                            if chat.broadcast {
                                "Добавить пользователей"
                            } else {
                                "Добавить участников"
                            },
                            Action::Invite,
                        ),
                        (can_gift, MenuIcon::Gift, "Отправить подарок", Action::Gift),
                        (can_stats, MenuIcon::Stats, crate::telegram::settings_security::labels::tr("lng_stats_title","Статистика"), Action::Statistics),
                        (
                            can_boost,
                            MenuIcon::Boosts,
                            "Голоса",
                            Action::Boosts,
                        ),
                        (
                            can_earn,
                            MenuIcon::Earn,
                            "Монетизация",
                            Action::View(View::Earn),
                        ),
                        (
                            rights.stories && !app.ayu.disable_stories && !app.ayu.streamer_mode,
                            MenuIcon::StoriesArchive,
                            "Архив историй",
                            Action::ChannelMenu(Mode::Stories),
                        ),
                        (
                            bot.is_some_and(|b| b.editable),
                            MenuIcon::Manage,
                            "Управление ботом",
                            Action::Bot(bot::Action::Edit),
                        ),
                        (
                            grouped && rights.manage,
                            MenuIcon::Manage,
                            if chat.broadcast {
                                "Управление каналом"
                            } else {
                                "Управление группой"
                            },
                            Action::Manage,
                        ),
                        (
                            can_discuss,
                            MenuIcon::Discussion,
                            "Просмотреть обсуждение",
                            Action::Discussion,
                        ),
                        (
                            can_direct,
                            MenuIcon::DirectMessages,
                            "Сообщения каналу",
                            Action::Direct,
                        ),
                        (
                            can_export,
                            MenuIcon::Export,
                            "Экспорт истории чата",
                            Action::Export,
                        ),
                    ] {
                        if visible {
                            item(ui, app, icon, title, "windowFg", action, actions);
                        }
                    }
                    if can_folder {
                        if let Some(choice) = crate::ui::settings_folders::menu::show(ui, app, chat) {
                            actions.push(Action::Folder(choice));
                        }
                    }
                    if let Some(bot) = bot.filter(|b|b.blockable) {
                        item(ui,app,if bot.blocked{MenuIcon::RestartBot}else{MenuIcon::BlockBot},bot::block_label(bot),"windowFg",Action::Bot(bot::Action::Block),actions);
                    }
                    if grouped && !rights.creator {
                        item(
                            ui,
                            app,
                            MenuIcon::Report,
                            "Пожаловаться",
                            "windowFg",
                            Action::Report,
                            actions,
                        );
                    }
                    if can_leave {
                        let title = if chat.broadcast {
                            "Покинуть канал"
                        } else {
                            "Покинуть группу"
                        };
                        item(
                            ui,
                            app,
                            MenuIcon::Leave,
                            title,
                            "attentionButtonFg",
                            Action::Leave,
                            actions,
                        );
                    }
                });
        });
}

fn popup(button: &Response) -> egui::Popup<'_> {
    egui::Popup::menu(button)
        .gap(ACTION_MENU_SKIP)
        .frame(history_menu::history_popup_frame())
}

fn setup(ui: &mut egui::Ui, width: f32) {
    ui.set_width(width.min(ui.ctx().content_rect().width()));
    ui.spacing_mut().item_spacing = Vec2::ZERO;
}

pub(in crate::ui) fn menu_width(ui: &egui::Ui, minimum: f32, labels: &[&str]) -> f32 {
    labels
        .iter()
        .map(|label| {
            ui.painter()
                .layout_no_wrap(
                    (*label).to_owned(),
                    egui::FontId::proportional(13.),
                    color("windowFg"),
                )
                .size()
                .x
                .ceil()
                + 72.
        })
        .fold(minimum, f32::max)
}

fn item(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    icon: MenuIcon,
    title: &str,
    foreground: &'static str,
    action: Action,
    actions: &mut Vec<Action>,
) {
    let response=menu_row(ui, app.assets.menu.get(&icon), title, color(foreground));
    if response.menu_click() {
        actions.push(action);
        ui.close();
    }
}

const DAY: i32 = 86_400;
pub(in crate::ui) const MUTE_PERIODS: [i32; 16] = [
    900,
    1800,
    3600,
    7200,
    10800,
    14400,
    28800,
    43200,
    DAY,
    2 * DAY,
    3 * DAY,
    7 * DAY,
    14 * DAY,
    31 * DAY,
    62 * DAY,
    93 * DAY,
];

pub(in crate::ui) fn duration_wheel(ui:&mut egui::Ui,value:&mut i32) {
    wheel(ui,&MUTE_PERIODS,value,mute_period_label);
}

pub(in crate::ui) fn ttl_wheel(ui: &mut egui::Ui, value:&mut i32) {
    wheel(ui,&TTL_DAYS.map(|days| days*DAY),value,ttl_label);
}

fn wheel(ui:&mut egui::Ui,values:&[i32],value:&mut i32,label:impl Fn(i32)->String){
    use crate::ui::drum;
    let (rect,_) = ui.allocate_exact_size(Vec2::new(ui.available_width(),5.*drum::STEP),egui::Sense::hover());
    let current=values.iter().position(|period|period==value).unwrap_or(0);
    let key=if egui::Popup::is_any_open(ui.ctx()) {0} else {drum::key_delta(ui)};
    let index=drum::drum(ui,rect,"duration-wheel",current as i32,0..=(values.len()-1) as i32,key,|n| label(values[n as usize]));
    *value=values[index as usize];
    drum::lines(ui,rect);
}

pub(in crate::ui) fn mute_period_label(period: i32) -> String {
    if period < 3600 {
        format!("{} минут", period / 60)
    } else if period < DAY {
        let hours = period / 3600;
        let suffix = match hours {
            1 => "час",
            2..=4 => "часа",
            _ => "часов",
        };
        format!("{hours} {suffix}")
    } else {
        ttl_label(period)
    }
}

pub(in crate::ui) fn mute_period_short(period: i32) -> String {
    let (divisor, unit) = if period < 3600 {
        (60, "м")
    } else if period < DAY {
        (3600, "ч")
    } else if period < 7 * DAY || period % (7 * DAY) != 0 && period < 31 * DAY {
        (DAY, "д")
    } else if period < 31 * DAY {
        (7 * DAY, "н")
    } else {
        (31 * DAY, "м")
    };
    format!("{}{unit}", period / divisor)
}

pub(in crate::ui) use timer::ttl_label;

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        mut body: impl FnMut(&mut egui::Ui),
    ) -> egui::FullOutput {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(700., 600.),
                )),
                events,
                ..Default::default()
            },
            |ui| body(ui),
        );
        output.textures_delta.clear();
        output
    }

    fn positions(output: &egui::FullOutput, labels: &[&str]) -> Vec<egui::Pos2> {
        labels
            .iter()
            .map(|label| {
                output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) if text.galley.job.text == *label => Some(text.pos),
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing label {label}"))
            })
            .collect()
    }

    #[test]
    fn profile_menu_routes_either_button_once_without_mutating_the_account() {
        for button in [egui::PointerButton::Primary, egui::PointerButton::Secondary] {
            let ctx = egui::Context::default();
            let app = RAyugramApp::isolated(&ctx);
            let mut chat = crate::app::test_dialog(-1_000_000_000_121);
            chat.kind = ChatKind::Channel;
            chat.broadcast = true;
            let rights = MenuRights {
                joined: true, creator: true, edit_info: true, manage: true,
                ..Default::default()
            };
            let info = Info { rights: Some(rights), ttl_period: Some(7 * DAY), ..Default::default() };
            for label in ["Автоудаление", "Управление каналом"] {
                let mut actions = Vec::new();
                let mut draw = |events| frame(&ctx, events, |ui| {
                    let rect = egui::Rect::from_min_size(egui::pos2(300., 90.), Vec2::new(80., 52.));
                    let toggle = ui.interact(rect, ui.scope_id().with(label), egui::Sense::click());
                    egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&toggle));
                    more(&toggle, &app, &chat, Some(&info), Some(rights), &mut actions);
                });
                draw(vec![]);
                let out = draw(vec![]);
                let at = positions(&out, &[label, "1н"])[0] + egui::vec2(10., 8.);
                for pressed in [true, false] {
                    draw(vec![egui::Event::PointerMoved(at), egui::Event::PointerButton {
                        pos: at, pressed, button, modifiers: egui::Modifiers::NONE,
                    }]);
                }
                assert!(match label {
                    "Автоудаление" => matches!(actions.as_slice(), [Action::View(View::Ttl)]),
                    _ => matches!(actions.as_slice(), [Action::Manage]),
                }, "{button:?} {label}");
            }
        }
    }

    #[test]
    fn sound_uses_primary_to_toggle_and_secondary_to_open_the_native_menu() {
        let ctx = egui::Context::default();
        let app = RAyugramApp::isolated(&ctx);
        let mut actions = Vec::new();
        let pos = egui::pos2(101., 110.);
        let mut draw = |events| {
            frame(&ctx, events, |ui| {
                let rect = egui::Rect::from_center_size(pos, Vec2::new(80., 52.));
                let button =
                    ui.interact(rect, ui.scope_id().with("sound-test"), egui::Sense::click());
                sound(&button, &app, 123, false, &mut actions);
            })
        };
        draw(Vec::new());
        for button in [egui::PointerButton::Primary, egui::PointerButton::Secondary] {
            for pressed in [true, false] {
                draw(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        pressed,
                        button,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
        }
        let output = draw(Vec::new());
        let menu = positions(
            &output,
            &[
                "Выбрать звук",
                "Выключить звук",
                "Выключить на время…",
                "Выключить уведомления",
            ],
        );
        assert!(
            menu.windows(2).all(|pair| pair[0].y < pair[1].y),
            "{menu:?}"
        );
        assert!(menu[0].y > pos.y + 36.);
        assert!(matches!(actions.as_slice(), [Action::Mute(true)]));
    }

    #[test]
    fn bot_more_exposes_management_only_to_owner_even_without_an_app() {
        let ctx = egui::Context::default();
        let app = RAyugramApp::isolated(&ctx);
        let mut chat = crate::ui::chats::tests::private_chat(42);
        chat.bot = true;
        for editable in [false, true] {
            let info = Info {
                bot: Some(crate::telegram::peer_info::bot::Details {
                    editable, blockable: true, ..Default::default()
                }),
                ttl_period: Some(0),
                ..Default::default()
            };
            let draw = || frame(&ctx, Vec::new(), |ui| {
                let rect = egui::Rect::from_min_size(egui::pos2(360., 90.), Vec2::new(80., 52.));
                let button = ui.interact(rect, ui.scope_id().with("bot-more-test"), egui::Sense::click());
                egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&button));
                more(&button, &app, &chat, Some(&info), None, &mut Vec::new());
            });
            draw();
            let output = draw();
            if editable {
                let rows = positions(&output, &["Автоудаление", "Добавить в группу", "Управление ботом"]);
                assert!(rows.windows(2).all(|pair| pair[0].y < pair[1].y));
            } else {
                assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::Shape::Text(text) if text.galley.job.text == "Управление ботом")));
            }
        }
    }

    #[test]
    fn channel_statistics_follow_full_info_not_just_creator_status() {
        let mut chat=crate::ui::chats::tests::private_chat(-1_000_000_000_042);
        chat.kind=ChatKind::Channel;
        chat.broadcast=true;
        assert!(!statistics_available(&chat,None));
        let mut info=Info::default();
        assert!(!statistics_available(&chat,Some(&info)));
        info.can_view_stats=true;
        assert!(statistics_available(&chat,Some(&info)));
        chat.direct_messages=true;
        assert!(!statistics_available(&chat,Some(&info)));
        chat.direct_messages=false;
        chat.kind=ChatKind::Group;
        assert!(statistics_available(&chat,Some(&info)));
        chat.id=-555;
        assert!(!statistics_available(&chat,Some(&info)));
    }

    #[test]
    fn channel_profile_more_uses_profile_permissions_and_order() {
        let ctx = egui::Context::default();
        let app = RAyugramApp::isolated(&ctx);
        let mut chat = crate::ui::chats::tests::private_chat(-1_000_000_000_042);
        chat.kind = ChatKind::Channel;
        chat.broadcast = true;
        let info = Info {
            gifts_available: true,
            show_balance: true,
            can_view_stats:true,
            ttl_period: Some(0),
            ..Default::default()
        };
        let rights = MenuRights {
            joined: true,
            creator: true,
            invite_members: true,
            manage: true,
            edit_info: true,
            stories: true,
            ..Default::default()
        };
        let draw = || {
            frame(&ctx, Vec::new(), |ui| {
                let rect = egui::Rect::from_min_size(egui::pos2(360., 150.), Vec2::new(80., 52.));
                let button =
                    ui.interact(rect, ui.scope_id().with("more-test"), egui::Sense::click());
                egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&button));
                more(
                    &button,
                    &app,
                    &chat,
                    Some(&info),
                    Some(rights),
                    &mut Vec::new(),
                );
            })
        };
        draw();
        let output = draw();
        let order = positions(
            &output,
            &[
                "Автоудаление",
                "Добавить пользователей",
                "Отправить подарок",
                "Статистика",
                "Голоса",
                "Монетизация",
                "Архив историй",
                "Управление каналом",
                "Покинуть канал",
            ],
        );
        assert!(
            order.windows(2).all(|pair| pair[0].y < pair[1].y),
            "{order:?}"
        );
        assert!(order[0].x < 360.);
    }
}
