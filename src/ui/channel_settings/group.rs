use super::{Action, Panel as Settings, boost::Reason};
use crate::ui::peer_info::community;
use crate::app::RAyugramApp;
use crate::telegram::channel_settings::{Changes, Request};
use crate::telegram::group_admin::{Page, Request as Edit, Topics};
use crate::ui::settings_store::business::header::{self, Art};
use crate::ui::{
    assets, channel_tools, controls, paint_icon,
    theme::{color, semibold},
};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Vec2};
use grammers_client::peer::Peer;
use grammers_tl_types::enums as e;

mod appearance;
pub(in crate::ui) use appearance::level_badge;
pub(in crate::ui) mod direct;
pub(super) mod discussion;
use crate::telegram::settings_security::labels::tr;
pub(in crate::ui) mod editor;
mod invite_links;
#[cfg(test)]
pub(super) use invite_links::sample_link;
mod privacy;
mod reactions;
pub(in crate::ui) use reactions::link_text;
pub(in crate::ui) use privacy::toggle as setting_toggle;
pub(in crate::ui) mod visibility;
pub(in crate::ui) mod permissions;
use crate::telegram::group_admin::permissions::Bans;
pub(super) use editor::Editor;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Screen {
    #[default]
    Main,
    Type,
    Discussion,
    Direct,
    History,
    Topics,
    Permissions,
    Reactions,
    Appearance,
    Invites,

    Invite,
    Communities,
    Delete,
}

#[derive(Default)]
pub(super) struct Panel {
    pub(super) screen: Screen,
    pub(super) community: community::Flow,
    pub(super) reactions: reactions::Draft,
    text: String,

    media: bool,

    public: bool,
    pub(super) username: privacy::Username,
    confirm_invite_policy: bool,

    discussion: discussion::State,
    direct: direct::Draft,
    appearance_editor: appearance::State,
    topic_art: [header::State; 3],
    visibility: visibility::Draft,
    pub(super) invite: super::invite::State,
    links: invite_links::State,
}

impl Panel {
    pub(super) fn refresh_level(&mut self, level: i32) {
        self.appearance_editor.refresh_level(level);
        self.reactions.refresh_level(level);
    }

    pub(super) fn invite_date(&mut self,root:&egui::Ui)->bool{
        self.screen==Screen::Invites && self.links.date_overlay(root)
    }
    pub(super) fn choosing_emoji(&self) -> bool {
        self.screen == Screen::Appearance && self.appearance_editor.choosing_emoji()
    }

    pub(super) fn appearance_overlay(&mut self, root:&egui::Ui, app:&mut RAyugramApp,error:&mut Option<String>)->bool {
        self.screen==Screen::Appearance && self.appearance_editor.overlay(root,app,error)
    }

    pub(super) fn discussion_overlay(&mut self,root:&egui::Ui,app:&mut RAyugramApp)->bool{
        self.screen==Screen::Discussion && self.discussion.overlay(root,app)
    }

    pub(super) fn close_link_overlay(&mut self) -> bool {
        self.discussion.back()
            || self.username.toggle.take().is_some()
            || std::mem::take(&mut self.confirm_invite_policy)
            || self.links.close_layer()
            || self.invite.back()
            || self.appearance_editor.close_layer()


    }

    pub(super) fn apply_saved(&self, settings: Option<&mut (super::Manage, super::Manage)>) {
        let Some((original, draft)) = settings else {
            return;
        };
        for settings in [original, draft] {
            match self.screen {
                Screen::Reactions => {
                    if let Some(group) = &mut settings.group
                        && let Some((available, limit, paid)) = self.reactions.selection()
                    {
                        group.reactions = Some((available, limit));
                        group.paid_reactions = paid;
                    }
                }
                _ => {}
            }
        }
    }

    pub(super) fn reaction_search(&mut self, query: &crate::telegram::forum::IconQuery, result: &Result<crate::telegram::forum::IconSearch, String>) {
        self.reactions.search_response(query, result);
    }

    pub(super) fn permissions_page(&self) -> bool {self.screen==Screen::Permissions}

    pub(super) fn has_subpage(&self) -> bool {
        self.screen != Screen::Main
    }



    pub(super) fn receive(&mut self, page: &Page) {
        if let Page::Reactions(options) = page {
            self.reactions.loaded(options.clone());
            return;
        }
        if let Page::Appearance(page) = page {
            self.appearance_editor.receive(page);
            return;
        }
        if let Page::InviteLinks(page) = page {
            self.links.receive(page);
            return;
        }
        if self.invite.receive(page) {
            return;
        }
        if let Page::Communities(rows)=page{self.community.peers=rows.clone();}
    }

    pub(super) fn self_invites(&self) -> bool {
        self.links.self_list()
    }

    pub(super) fn handles_dismissal(&mut self, close: bool) -> bool {
        if self.screen != Screen::History { return false; }
        if close && self.visibility.warning() {
            self.visibility.dismiss_warning();
        }
        true
    }

    pub(super) fn preferred_width(&self) -> f32 {
        if self.screen == Screen::History
            || self.username.toggle.is_some()
            || (self.screen == Screen::Discussion && !self.discussion.creating())
            || self.invite.compact()
            || (matches!(self.screen, Screen::Invites | Screen::Type | Screen::Invite) && self.links.editing())

        {
            320.
        } else {
            364.
        }
    }
}

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    panel: &mut Settings,
    height: f32,
) -> Option<Action> {
    let screen = panel.group.screen;
    if screen == Screen::Invite {
        if panel.group.invite.link_open {
            return invite_links::show(ui, app, panel, height);
        }
        return super::invite::show(ui, app, panel, height);
    }
    if screen == Screen::Invites {
        return invite_links::show(ui, app, panel, height);
    }
    if screen == Screen::Appearance {
        return appearance::show(ui, app, panel, height);
    }
    if screen == Screen::Reactions {
        return reactions::show(ui, app, panel, height);
    }
    if screen == Screen::History {
        return visibility::history(ui, panel, height);
    }
    if screen == Screen::Topics {
        return visibility::topics(ui, panel, height);
    }
    if screen == Screen::Type {
        return privacy::show(ui, app, panel, height);
    }
    if screen == Screen::Direct {
        return direct::show(ui, app, panel, height);
    }
    if screen == Screen::Discussion {
        return discussion::show(ui, app, panel, height);
    }
    let title = match screen {
        Screen::Main if panel.broadcast => "Редактировать канал",
        Screen::Main => "Настройки группы",
        Screen::Type if panel.broadcast => "Тип канала",
        Screen::Type => "Тип группы",
        Screen::Discussion => "Обсуждение",
        Screen::Direct => "Сообщения каналу",
        Screen::History => "История для новых участников",
        Screen::Topics => "Темы",
        Screen::Permissions => "Разрешения",
        Screen::Reactions => "Реакции",
        Screen::Appearance => "Оформление",
        Screen::Invites => "Пригласительные ссылки",

        Screen::Invite => "Добавить участников",

        Screen::Communities => "Сообщество",
        Screen::Delete if panel.broadcast => "Удалить канал",
        Screen::Delete => "Удалить группу",
    };
    ui.spacing_mut().item_spacing.y = 0.;
    let (header, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.), Sense::hover());
    ui.painter().text(
        header.left_center() + egui::vec2(24., 0.), Align2::LEFT_CENTER,
        title, semibold(16.), color("boxTitleFg"),
    );
    let pending = panel.pending.is_some();
    let mut action = None;
    // Leave room for the fixed header and footer. The closing divider
    // belongs to the end of the scrollable list (EditPeerInfoBox::AddSkip).
    let max_height = (height - 20. - 48. - 54.).max(80.);
    egui::ScrollArea::vertical()
        .id_salt(title)
        .auto_shrink([false, true])
        .max_height(max_height)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ui.add_enabled_ui(!pending, |ui| {
                action = if screen == Screen::Main {
                    main(ui, app, panel)
                } else {
                    subpage(ui, app, panel)
                };
            });
            if pending {
                ui.vertical_centered(|ui| {
                    ui.spinner();
                });
            }
            if let Some(error) = &panel.error {
                ui.colored_label(color("attentionButtonFg"), error);
                if panel.changes.is_none() && ui.button("Повторить").clicked() {
                    action = Some(Action::Request(Request::Manage));
                }
            }
        });
    if screen == Screen::Main {
        let bar = ui.allocate_exact_size(egui::vec2(ui.available_width(), 54.),Sense::hover()).0;
        let (save, next) = super::modal_footer_button(ui, bar, bar.right()-10., "Сохранить", !pending && panel.changes.is_some());
        if super::modal_footer_button(ui, bar, next-6., "Отмена", !pending).0 {
            return Some(Action::Close);
        }
        if !pending && (panel.editor.submitted() || save)
            && let Some((original,draft))=&panel.changes {
            if draft.info && draft.title.trim().is_empty() {
                panel.editor.reject_title();
                ui.ctx().request_repaint();
                return None;
            }
            let mut changes=Changes::between(original,draft);
            let linked = draft.discussion.is_some();
            if !visibility::available(draft,linked) { changes.history_hidden=None; }
            return Some(if changes.is_empty() { Action::Close } else { Action::Request(Request::Save(changes)) });
        }
        return action;
    }
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: 14,
            right: 18,
            top: 6,
            bottom: 6,
        })
        .show(ui, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let back = Action::GroupBack;
                if screen == Screen::Permissions {
                    if footer(ui, "Сохранить", !pending)
                        && let Some((original,draft)) = &mut panel.changes
                    {
                        if let Some(value)=draft.group.as_mut().and_then(|g|g.restrictions.as_mut())
                            && value.slowmode==0 && !Bans::read(&value.rights).restricts_sending()
                        { value.boosts=0; }
                        // This box saves its own settings without applying the
                        // title, photo or other edits from the parent box.
                        let diff=Changes::between(original,draft);
                        action=Some(if diff.group_restrictions.is_none() {
                            Action::GroupBack
                        } else {
                            Action::Request(Request::Save(Changes{
                                previous_restrictions:diff.previous_restrictions,
                                group_restrictions:diff.group_restrictions,
                                ..Default::default()
                            }))
                        });
                    }

                }
                if footer(
                    ui,
                    if matches!(
                        screen,
                        Screen::Invites | Screen::Discussion
                    ) {
                        "Закрыть"

                    } else {
                        "Отмена"
                    },
                    !pending,
                ) {
                    if let Some((_, draft)) = panel.changes.as_mut()
                        && let Some(snapshot) = panel.group_snapshot.take()
                    {
                        *draft = snapshot;
                    }
                    action = Some(back);
                }
            });
        });
    action
}

fn main(ui: &mut egui::Ui, app: &RAyugramApp, panel: &mut Settings) -> Option<Action> {
    let (original, draft) = panel.changes.as_mut()?;
    panel.editor.show(ui, app, panel.chat, draft);
    let Some(group) = &draft.group else {
        return None;
    };
    if draft.info {
        divider(ui);
        ui.add_space(5.);
    } else {
        ui.add_space(7.);
    }
    let mut open = None;
    let public = draft.public_link().is_some();
    if draft.edit_type
        && row(
            ui,
            if panel.broadcast {
                "Тип канала"
            } else {
                "Тип группы"
            },
            match (panel.broadcast, public) {
                (true, true) => "Публичный",
                (true, false) => "Частный",
                (false, true) => "Публичная",
                (false, false) => "Частная",
            },
            Icon::Mask(channel_tools::resource!("menu/customize")),
        )
    {
        open = Some((Screen::Type, None));
    }
    let discussion = draft.discussion.as_ref();
    if (original.discussion.is_some() || (panel.broadcast && draft.info))
        && row(
            ui,
            if panel.broadcast {
                tr("lng_manage_discussion_group", "Обсуждение")
            } else if discussion.is_some() {
                tr("lng_manage_linked_channel", "Связанный канал")
            } else {
                tr("lng_manage_linked_channel_restore", "Восстановить связь с каналом")
            },
            discussion.map(|g|g.title.as_str()).unwrap_or_else(|| if panel.broadcast {
                tr("lng_manage_discussion_group_add","Добавить группу")
            } else { "" }),
            Icon::Mask(if panel.broadcast {channel_tools::resource!("menu/groups")} else {channel_tools::resource!("menu/channel")}),
        )
    {
        if group.topics.is_some_and(|value|value!=Topics::Disabled) {
            return Some(discussion::forum_error());
        }
        if !panel.broadcast && discussion.is_none() {
            if draft.edit_discussion { draft.discussion.clone_from(&original.discussion); }
            return None;
        }
        open = Some((Screen::Discussion, None));
    }
    if let Some(price) = draft.direct_price {
        let value = match price {
            n if n < 0 => "Выкл.".into(),
            0 => "Бесплатно".into(),
            n => format!("⭐ {}", crate::ui::chats::decimal_count(n)),
        };
        if row(
            ui,
            "Сообщения каналу",
            &value,
            Icon::New(channel_tools::resource!("menu/chats")),
        ) {
            open = Some((Screen::Direct, None));
        }
    }
    if visibility::available(draft,discussion.is_some())
        && let Some(hidden) = group.history_hidden
        && row(
            ui,
            "История для новых участников",
            if hidden { "Скрыта" } else { "Видна" },
            Icon::Mask(channel_tools::resource!("menu/chat_bubble")),
        )
    {
        open = Some((Screen::History, None));
    }
    if let Some(value) = group.topics {
        let status = match value {
            Topics::Disabled => "Выкл.",
            Topics::Tabs => "Вкладки",
            Topics::List => "Список",
        };
        if row(
            ui,
            "Темы",
            status,
            Icon::New(channel_tools::resource!("menu/topics")),
        ) {
            if value == Topics::Disabled {
                if discussion.is_some() {
                    return Some(Action::Notice(
                        "Темы недоступны в группе обсуждения канала.".into(),
                    ));
                }
                if group
                    .members
                    .is_some_and(|count| count < draft.topics_min_members)
                {
                    return Some(Action::Notice(format!(
                        "Чтобы включить темы, в группе должно быть не менее {} участников.",
                        draft.topics_min_members,
                    )));
                }
            }
            open = Some((Screen::Topics, None));
        }
    }
    if group.appearance
        && row(
            ui,
            "Оформление",
            "",
            if panel.broadcast {
                let id = original.name_color.unwrap_or_else(|| {
                    original.peer.id.bare_id().unwrap_or_default().rem_euclid(7) as i32
                });
                let names = palette(&original.name_colors, Some(id), false);
                let names = if names.is_empty() {
                    vec![color(super::super::name_color::BASIC[id as usize % 7])]
                } else { names };
                Icon::Swatches(
                    channel_tools::resource!("menu/colors"),
                    [names, palette(&original.profile_colors, original.profile_color, true)],
                    original.title.clone(),
                )
            } else {
                Icon::Mask(channel_tools::resource!("menu/colors"))
            },
        )
    {
        open = Some((
            Screen::Appearance,
            Some(Edit::Appearance(
                crate::telegram::group_admin::appearance::Request::Load,
            )),
        ));
    }
    if let Some(value) = &mut draft.autotranslation {
        if *value || draft.level >= draft.autotranslation_level {
            row_toggle(
                ui,
                "Переводить сообщения",
                value,
                channel_tools::resource!("menu/translate"),
            );
        } else if row(
            ui,
            "Переводить сообщения",
            "",
            Icon::Toggle(channel_tools::resource!("menu/translate"), false),
        ) {
            return Some(Action::AskBoost(Reason::Autotranslation(draft.autotranslation_level)));
        }
    }
    if draft.broadcast && draft.info {
        row_toggle(
            ui,
            "Подписывать сообщения",
            &mut draft.signatures,
            channel_tools::resource!("menu/signed"),
        );
        if draft.signatures {
            row_toggle(
                ui,
                "Показывать профили авторов",
                &mut draft.profiles,
                channel_tools::resource!("menu/profile"),
            );
        } else {
            draft.profiles = false;
        }
        ui.add_space(6.);
        hint(
            ui,
            if draft.signatures {
                tr("lng_edit_sign_profiles_about", "Разрешить администраторам публикацию от имени их канала или личного аккаунта со ссылкой на профиль.")
            } else {
                tr("lng_edit_sign_messages_about", "Добавлять имена администраторов к их сообщениям в канале.")
            },
        );
    } else {
        ui.add_space(5.);
        divider(ui);
    }
    ui.add_space(5.);
    if let Some((reactions, _)) = &group.reactions {
        let status = match reactions {
            e::ChatReactions::All(_) => "Все".into(),
            e::ChatReactions::None if group.paid_reactions == Some(true) => "1".into(),
            e::ChatReactions::None => "Выкл.".into(),
            e::ChatReactions::Some(list) => list.reactions.len().to_string(),
        };
        if row(
            ui,
            "Реакции",
            &status,
            Icon::Mask(channel_tools::resource!("menu/group_reactions")),
        ) {
            open = Some((Screen::Reactions, Some(Edit::Reactions { broadcast: panel.broadcast })));
        }
    }
    if let Some(welcome) = group.welcome
        && row(
            ui,
            "Приветственное сообщение",
            if welcome { "Вкл." } else { "Выкл." },
            Icon::Svg(include_bytes!(
                "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/welcome_message.svg"
            )),
        )
    {
        return Some(Action::Welcome);
    }
    if let Some(restrictions) = &group.restrictions {
        let rights = &restrictions.rights;
        let topics_enabled = group.topics.map_or(draft.forum, |topics| topics != Topics::Disabled);
        let (allowed,total) = Bans::read(rights).counts(topics_enabled);
        if row(
            ui,
            "Разрешения",
            &format!("{allowed}/{total}"),
            Icon::Mask(channel_tools::resource!("menu/permissions")),
        ) {
            open = Some((Screen::Permissions, None));
        }
    }
    if group.invites
        && row(
            ui,
            "Пригласительные ссылки",
            &count(group.invite_count),
            Icon::Mask(channel_tools::resource!("menu/links_profile")),
        )
    {
        open = Some((
            Screen::Invites,
            Some(Edit::InviteLinks(
                crate::telegram::group_admin::invite_links::Request::Load(None),
            )),
        ));
    }
    let access = channel_tools::admin_access(app, panel.chat);
    if group.view_admins
        && row(
            ui,
            "Администраторы",
            &count(group.admins),
            Icon::Mask(channel_tools::resource!("menu/admin")),
        )
    {
        return Some(Action::Section(channel_tools::Mode::Admins));
    }
    if group.view_members
        && row(
            ui,
            if panel.broadcast {
                "Подписчики"
            } else {
                "Участники"
            },
            &count(group.members),
            Icon::Mask(channel_tools::resource!("menu/groups")),
        )
    {
        return Some(Action::Members);
    }
    if group.invites && group.join_requests > 0
        && row(
            ui,
            crate::ui::peer_info::join_requests::title(panel.broadcast),
            &count(Some(group.join_requests)),
            Icon::Mask(channel_tools::resource!("menu/invite")),
        )
    {
        return Some(Action::JoinRequests);
    }
    if group.view_removed
        && row(
            ui,
            "Чёрный список",
            &count(group.removed),
            Icon::Svg(include_bytes!(
                "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/removed_users.svg"
            )),
        )
    {
        return Some(Action::Removed);
    }
    if access == crate::telegram::channel_tools::AdminAccess::Log
        && row(
            ui,
            "Недавние действия",
            "",
            Icon::Mask(channel_tools::resource!("menu/group_log")),
        )
    {
        return Some(Action::Section(channel_tools::Mode::Log));
    }
    if draft.can_post
        && row(
            ui,
            "Партнёрские программы",
            "",
            Icon::Mask(channel_tools::resource!("menu/stars_share")),
        )
    {
        return Some(Action::Programs);
    }
    if group.community.is_some() || group.can_set_stickers || (draft.creator && draft.peer.id.kind() == grammers_session::types::PeerKind::Channel) {
        ui.add_space(5.);
    }
    if let Some(link) = group.community {
        let kind=community::Kind::chat(panel.broadcast);
        divider(ui);
        ui.add_space(5.);
        if let Some(id)=link {
            if let Some(peer)=&group.linked_peer && community_row(ui,app,peer){
                return Some(Action::CommunityProfile(peer.clone()));
            }
            if community::remove_button(ui,kind){
                panel.group=Panel{screen:Screen::Communities,community:community::Flow::remove(id),..Default::default()};
                return None;
            }
            ui.add_space(6.);
        }else{
            if row(ui,kind.add(),"",Icon::Svg(include_bytes!(
                "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/community.svg"
            ))){
                open=Some((Screen::Communities,Some(Edit::Communities)));
            }
            ui.add_space(6.);
            hint(ui,kind.about());
        }
    }
    if group.can_set_stickers {
        use crate::telegram::group_admin::appearance::{Request as Appearance,packs::Kind};
        permissions::header(ui,tr("lng_group_stickers","Стикеры группы"));
        if row(ui, tr("lng_group_stickers_add","Выбрать набор стикеров"),"",Icon::Mask(channel_tools::resource!("menu/stickers"))) {
            open=Some((Screen::Appearance,Some(Edit::Appearance(Appearance::Packs(Kind::Stickers)))));
        }
        ui.add_space(6.);
        hint(ui,tr("lng_group_stickers_description","Вы можете выбрать набор стикеров, который будет доступен всем участникам в этой группе."));
    }
    if draft.creator && draft.peer.id.kind() == grammers_session::types::PeerKind::Channel
        && row(
            ui,
            if panel.broadcast {
                "Удалить канал"
            } else {
                "Удалить группу"
            },
            "",
            Icon::Danger,
        )
    {
        open = Some((Screen::Delete, None));
    }
    if draft.creator && draft.peer.id.kind() == grammers_session::types::PeerKind::Channel {
        ui.add_space(5.);
        divider(ui);
        ui.add_space(5.);
    }
    if let Some((screen, request)) = open {
        let mut group_state = Panel {
            screen,
            reactions: if screen == Screen::Reactions {
                reactions::Draft::new(group.reactions.as_ref(), group.paid_reactions)
            } else { Default::default() },
            direct: match screen {
                Screen::Direct => direct::Draft::new(draft.direct_price.unwrap_or(-1), draft.charge, true),
                Screen::Permissions if group.paid_available => direct::Draft::new(
                    group.restrictions.as_ref().map_or(0,|r|r.paid), draft.charge, false),
                _ => Default::default(),
            },
            visibility: visibility::Draft::new(group),

            public,
            ..Default::default()
        };
        if matches!(request,Some(Edit::Appearance(crate::telegram::group_admin::appearance::Request::Packs(_)))) {
            group_state.appearance_editor.stickers();
        }
        panel.group_snapshot = Some(draft.clone());
        panel.group = group_state;
        if screen == Screen::Discussion
            && discussion.is_none()
            && panel.broadcast
        {
            return Some(discussion::load());
        }
        return request.map(group_request);
    }
    None
}

fn subpage(ui: &mut egui::Ui, _app: &RAyugramApp, panel: &mut Settings) -> Option<Action> {
    let (_, draft) = panel.changes.as_mut()?;
    let state = &mut panel.group;

    let group = draft.group.as_mut()?;


    if state.screen == Screen::Permissions {
        let forum = group
            .topics
            .map_or(draft.forum, |value| value != Topics::Disabled);
        let ordinary = draft.peer.id.kind() == grammers_session::types::PeerKind::Chat;
        let request = permissions(
            ui,
            group,
            forum,
            ordinary,
            draft.creator,
            draft.charge,
            &mut state.direct,
            &mut state.media,
        );
        return request;
    }
    egui::Frame::new().inner_margin(egui::Margin::symmetric(22, 8)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 7.;
        match state.screen {
            Screen::Type => unreachable!("privacy has a separate layout"),
            Screen::History | Screen::Topics => unreachable!("visibility has a separate layout"),
            Screen::Discussion => unreachable!("discussion has a separate layout"),
            Screen::Direct => unreachable!("direct messages have a separate layout"),

            Screen::Permissions => unreachable!("permissions have a separate layout"),
            Screen::Reactions => unreachable!("reactions have a separate layout"),
            Screen::Appearance => unreachable!("appearance has a separate layout"),
            Screen::Invites => unreachable!("invite links have a separate layout"),

            Screen::Invite => unreachable!("invite picker has a separate layout"),
            Screen::Communities => unreachable!("communities have a separate layout"),
            Screen::Delete => {
                let (warning, enter_name, delete) = if panel.broadcast {
                    ("Канал и все сообщения будут удалены для всех подписчиков.",
                        "Введите название канала для подтверждения.", "Удалить канал")
                } else {
                    ("Группа и её переписка будут удалены для всех участников.",
                        "Введите название группы для подтверждения.", "Удалить группу")
                };
                ui.label(warning);
                ui.label(enter_name);
                ui.text_edit_singleline(&mut state.text);
                if ui.add_enabled(
                    draft.creator && !state.text.is_empty() && state.text.trim() == draft.title.trim(),
                    egui::Button::new(egui::RichText::new(delete).color(color("attentionButtonFg"))),
                ).clicked() {
                    return Some(group_request(Edit::DeleteGroup));
                }
            }
            Screen::Main => {}
        }
        None
    }).inner
}



fn direct_link(data: &super::Manage) -> Option<String> {
    let name = data.public_link()?;
    Some(format!("https://t.me/{name}?direct"))
}







fn permissions(
    ui: &mut egui::Ui,
    group: &mut crate::telegram::group_admin::Group,
    forum: bool,
    ordinary: bool,
    creator: bool,
    charge: crate::telegram::channel_settings::Charge,
    price: &mut direct::Draft,
    show_media: &mut bool,
) -> Option<Action> {
    let settings = group.restrictions.as_mut()?;
    let mut bans=Bans::read(&settings.rights);
    let before=bans;
    permissions::show(ui,&mut bans,group.permission_locks,forum,false,show_media);
    if bans!=before {bans.write(&mut settings.rights);}
    if ordinary && !creator { return None; }

    if group.paid_available {
        divider(ui);
        direct::group(ui,charge,price,&mut settings.paid);
    }
    if settings.slowmode > 0 || bans.restricts_sending() {
        divider(ui);
        let mut enabled = settings.boosts > 0;
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(22, 8))
            .show(ui, |ui| {
                if switch(ui, "Не ограничивать голосовавших", &mut enabled)
                {
                    settings.boosts = i32::from(enabled);
                }
                if enabled {
                    let mut step = (settings.boosts - 1).clamp(0, 4) as usize;
                    if step_slider(ui, &mut step, &["ϟ 1", "ϟ 2", "ϟ 3", "ϟ 4", "ϟ 5"]) {
                        settings.boosts = step as i32 + 1;
                    }
                }
            });
        if enabled {
            hint(
                ui,
                "Выберите количество голосов за группу, которые освобождают пользователя от ограничений на отправку сообщений в ней.",
            );
        }
    }
    divider(ui);
    permissions::slowmode(ui,&mut settings.slowmode);
    ui.add_space(6.);
    if row(
        ui,
        "Исключения",
        &count(group.exceptions),
        Icon::Mask(channel_tools::resource!("menu/permissions")),
    ) {
        return Some(Action::Exceptions);
    }
    if !ordinary && row(
        ui,
        "Чёрный список",
        &count(group.removed),
        Icon::Mask(channel_tools::resource!("menu/remove")),
    ) {
        return Some(Action::Removed);
    }
    None
}








pub(in crate::ui) fn can_manage_community(rows: &[Peer], community: i64) -> bool {
    rows.iter().any(|peer| {
        matches!(peer, Peer::Community(peer) if peer.raw.id == community
            && (peer.raw.creator || peer.raw.admin_rights.as_ref().is_some_and(|rights| {
                let e::ChatAdminRights::Rights(rights) = rights;
                rights.manage_linked_peers
            })))
    })
}



pub(in crate::ui) fn community_row(ui: &mut egui::Ui, app: &RAyugramApp, peer: &Peer) -> bool {
    let name = if app.ayu.streamer_mode {"…"} else {peer.name().unwrap_or_default()};
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 56.), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 0., color("windowBgOver"));
    }
    let photo = Rect::from_center_size(rect.left_center() + Vec2::new(37., 0.), Vec2::splat(42.));
    if !app.ayu.streamer_mode && ui.is_rect_visible(photo) && let Some(id) = peer.id().bot_api_dialog_id() {
        let texture = app
            .avatar_for(id)
            .cloned()
            .or_else(|| crate::ui::cached_fallback_texture(ui.ctx(), id, 10));
        if let Some(texture) = texture {
            crate::ui::chats::paint_rounded_texture(ui.painter(), &texture, photo, 11.into());
        }
        if app.avatar_for(id).is_none() {
            crate::ui::avatar::paint_letter(ui.painter(), photo, name, Color32::WHITE);
        }
        app.request_avatar(id);
    }
    let name = ui
        .painter()
        .layout_no_wrap(name.into(), semibold(13.), color("windowFg"));
    let painter = ui.painter_at(rect.shrink2(Vec2::new(6., 0.)));
    painter.galley(
        rect.left_center() + Vec2::new(74., -18.),
        name,
        color("windowFg"),
    );
    painter.text(
        rect.left_center() + Vec2::new(74., 10.),
        Align2::LEFT_CENTER,
        "сообщество",
        FontId::proportional(13.),
        color("windowSubTextFg"),
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
fn count(count: Option<i32>) -> String {
    count
        .filter(|&count| count > 0)
        .map(|count| count.to_string())
        .unwrap_or_default()
}

fn group_request(request: Edit) -> Action {
    Action::Request(Request::Group(request))
}

pub(in crate::ui) enum Icon {
    Mask([&'static [u8]; 3]),
    Blue([&'static [u8]; 3]),
    New([&'static [u8]; 3]),
    Swatches([&'static [u8]; 3], [Vec<Color32>; 2], String),
    Toggle([&'static [u8]; 3], bool),
    Svg(&'static [u8]),
    Danger,
}

fn palette(
    options: &[crate::telegram::name_color::OptionColor],
    color: Option<i32>,
    profile: bool,
) -> Vec<Color32> {
    options
        .iter()
        .find(|option| Some(option.id) == color)
        .map(|option| super::super::name_color::swatch_colors(option, profile))
        .unwrap_or_default()
}

pub(in crate::ui) fn row(ui: &mut egui::Ui, text: &'static str, value: &str, icon: Icon) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() {
        ui.painter().rect_filled(rect, 0., color("windowBgOver"));
    }
    let key = text;
    let mask = match icon {
        Icon::Mask(bytes)
        | Icon::Blue(bytes)
        | Icon::New(bytes)
        | Icon::Swatches(bytes, ..)
        | Icon::Toggle(bytes, _) => Some(assets::load_adaptive_mask(ui.ctx(), key, bytes)),
        Icon::Svg(bytes) => Some(assets::load_svg_mask(ui.ctx(), key, bytes, 24)),
        Icon::Danger => None,
    };
    if let Some(mask) = &mask {
        paint_icon(
            ui.painter(),
            mask,
            Rect::from_center_size(
                egui::pos2(rect.left() + 34., rect.center().y),
                Vec2::splat(24.),
            ),
            color(if matches!(icon, Icon::Blue(_)) {
                "lightButtonFg"
            } else {
                "menuIconFgOver"
            }),
        );
    }
    let danger = matches!(icon, Icon::Danger);
    let label = ui.painter().text(
        egui::pos2(
            rect.left() + if danger { 24. } else if matches!(icon,Icon::Blue(_)) { 74. } else { 60. },
            rect.center().y,
        ),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(13.),
        color(if danger {
            "attentionButtonFg"
        } else if matches!(icon, Icon::Blue(_)) {
            "lightButtonFg"
        } else {
            "windowFg"
        }),
    );
    let right = rect.right() - 22.;
    match icon {
        Icon::New(_) if label.right() + 50. < right - 56. => {
            let badge = Rect::from_min_size(
                egui::pos2(label.right() + 4., rect.center().y - 8.),
                Vec2::new(45., 16.),
            );
            ui.painter().rect_filled(badge, 4., color("windowBgActive"));
            ui.painter().text(
                badge.center(),
                Align2::CENTER_CENTER,
                "НОВОЕ",
                semibold(10.),
                Color32::WHITE,
            );
        }
        Icon::Swatches(_, values, name) if values[0].len() == 1 && values[1].is_empty() => {
            let fg = values[0][0];
            let max = (right - label.right() - 20.).max(0.);
            let (name, _) = crate::ui::appearance::elided_text(ui, &name, semibold(13.), fg, max);
            let text = ui.painter().layout_no_wrap(name, semibold(13.), fg);
            let start = egui::pos2(right - text.size().x, rect.center().y);
            let sample = Rect::from_min_size(start - Vec2::new(8., 11.), Vec2::new(text.size().x + 16., 22.));
            ui.painter().rect_filled(sample, 11., fg.gamma_multiply(0.12));
            ui.painter().galley(start - Vec2::new(0., text.size().y / 2.), text, fg);
        }
        Icon::Swatches(_, values, _) => {
            for (index, value) in values
                .iter()
                .filter(|colors| !colors.is_empty())
                .enumerate()
            {
                let center = egui::pos2(right - 10. - 16. * index as f32, rect.center().y);
                ui.painter().circle_filled(center, 11.5, color(if response.hovered() { "windowBgOver" } else { "boxBg" }));
                super::super::name_color::paint_swatch(
                    ui.painter(),
                    Rect::from_center_size(center, Vec2::splat(20.)),
                    value,
                );
            }
        }
        Icon::Toggle(_, on) => {
            let track = Rect::from_center_size(
                egui::pos2(right - 14., rect.center().y),
                Vec2::new(32., 18.),
            );
            controls::paint_toggle(
                ui, response.id.with(text), track, on, color("windowBgActive"),
                color(if response.hovered() { "menuIconFgOver" } else { "menuIconFg" }),
            );
        }
        _ => {}
    }
    let available = (right - label.right() - 8.).max(0.);
    if !value.is_empty() && available > 0. {
        let galley = egui::text::LayoutJob::simple_singleline(
            value.into(),
            FontId::proportional(13.),
            color("windowActiveTextFg"),
        );
        let mut galley = galley;
        galley.wrap = egui::text::TextWrapping::truncate_at_width(available);
        let galley = ui.painter().layout_job(galley);
        let start = egui::pos2(
            right - galley.size().x,
            rect.center().y - galley.size().y / 2.,
        );
        ui.painter()
            .galley(start, galley, color("windowActiveTextFg"));
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn row_toggle(ui: &mut egui::Ui, label: &'static str, value: &mut bool, icon: [&'static [u8]; 3]) {
    if row(ui, label, "", Icon::Toggle(icon, *value)) {
        *value = !*value;
    }
}

fn switch(ui: &mut egui::Ui, label: &str, value: &mut bool) -> bool {
    switch_with_off_color(ui, label, value, "menuIconFg")
}

fn switch_with_off_color(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut bool,
    off_color: &'static str,
) -> bool {
    let height = 29.;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    ui.painter().text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.),
        color("windowFg"),
    );
    ui.scope_builder(
        egui::UiBuilder::new().max_rect(Rect::from_center_size(
            egui::pos2(rect.right() - 16., rect.center().y),
            Vec2::new(32., 18.),
        )),
        |ui| {
            controls::toggle_colored(
                ui,
                ui.scope_id().with(label),
                value,
                ui.is_enabled(),
                color("windowBgActive"),
                color(off_color),
                color(off_color),
            )
            .changed()
        },
    )
    .inner
}

pub(in crate::ui) fn step_slider(ui: &mut egui::Ui, step: &mut usize, labels: &[&str]) -> bool {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 15.), Sense::hover());
    let count = labels.len() - 1;
    for (index, label) in labels.iter().enumerate() {
        let x = egui::lerp(
            rect.left() + 9. ..=rect.right() - 9.,
            index as f32 / count as f32,
        );
        ui.painter().text(
            egui::pos2(x, rect.center().y),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(12.),
            color(if index == *step {
                "windowActiveTextFg"
            } else {
                "windowSubTextFg"
            }),
        );
    }
    ui.add_space(5.);
    let mut value = *step as u16;
    let id = ui.scope_id().with(labels);
    if controls::settings_slider(ui, id, &mut value, 0..=count as u16, true).changed() {
        *step = usize::from(value);
        true
    } else {
        false
    }
}

pub(in crate::ui) fn footer(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
    ui.add_enabled_ui(enabled, |ui| {
        ui.add_sized(
            [88., 38.],
            egui::Button::new(
                egui::RichText::new(label)
                    .size(14.)
                    .color(color(if enabled {
                        "windowActiveTextFg"
                    } else {
                        "windowSubTextFg"
                    })),
            )
            .frame(false),
        )
    })
    .inner
    .clicked()
}

fn divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 8.), Sense::hover());
    ui.painter().rect_filled(rect, 0., color("boxDividerBg"));
}

pub(in crate::ui) fn hint(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .fill(color("boxDividerBg"))
        .inner_margin(egui::Margin::symmetric(22, 12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(egui::RichText::new(text).color(color("windowSubTextFg")));
        });
}
