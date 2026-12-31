pub(in crate::ui) mod community;
pub(in crate::ui) use community::{PhotoSource, PhotoSelector};
mod invite;
pub(in crate::ui) mod links;
mod program;
mod referral;
use crate::telegram::settings_security::labels::tr;

use super::super::{
    channel_settings::group::{self, Icon, editor},
    chats::bot_keyboard,
};
use super::*;

use crate::telegram::{
    group_admin::Request as Community,
    peer_info::bot::{Details, Manager, Program, Reply, Request as Work},
};
use crate::{telegram::store_settings as store, ui::settings_store};
use grammers_client::peer::Peer;


#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Dialog {
    Edit,
    Links,
    ConfirmLink,
    Setup,
    Existing,
    ConfirmProgram,
    Communities,

    Invite,
    Referral,
}

#[derive(Default)]
pub(super) struct State {
    pub dialog: Option<Dialog>,
    pub pending: Option<u64>,
    pub error: Option<String>,
    pub reply: Option<Result<Reply, String>>,
    editor: editor::Editor,
    name: String,
    original_name: String,
    about: String,
    photo: Option<crate::telegram::settings_profile::photo::Upload>,
    invite: invite::Picker,

    recipient: Option<Peer>,
    recipients: Vec<Peer>,
    recipients_loaded: bool,
    owner: Option<Peer>,
    programs: Vec<store::Program>,
    offset: Option<String>,
    selected: Option<store::Program>,
    referral: Option<crate::telegram::peer_info::bot::Referral>,
    referral_art: settings_store::business::header::State,
    copied_referral: bool,
    checked: bool,
    program: Option<crate::telegram::peer_info::bot::program::Draft>,
    open_program: Option<PeerTarget>,
    joining: bool,
    stopping: bool,
    links: links::Links,
    writing_links: bool,
    community: community::Flow,
    open_community: bool,
    open_manager: bool,
}
impl State {
    pub(super) fn program_visible(&self) -> bool {
        matches!(self.dialog,Some(Dialog::Setup|Dialog::ConfirmProgram|Dialog::Existing))
            || (self.dialog==Some(Dialog::Referral) && self.selected.is_some())
    }
    fn referral_request(&self, join: bool) -> Work {
        Work::Referral {
            load_recipients: !join && !self.recipients_loaded,
            bot: self.selected.as_ref().map(|p| p.peer.reference),
            recipient: self.recipient.clone(),
            join,
        }
    }
}
pub(super) enum Action {
    Invite,
    Edit,
    Open,
    Command(String),
    Link(String),
    Block,
    Affiliate,
}

pub(super) fn block_label(d: &Details) -> &'static str {
    if d.blocked {
        "Перезапустить бота"
    } else {
        "Остановить и блокировать"
    }
}
fn percent(c: i32) -> String {
    if c % 10 == 0 {
        format!("{}%", c / 10)
    } else {
        format!("{},{}%", c / 10, c % 10)
    }
}
fn mask(
    ui: &egui::Ui,
    key: &'static str,
    bytes: [&'static [u8]; 3],
    center: Pos2,
    size: f32,
    tint: Color32,
) {
    let icon = assets::load_adaptive_mask(ui.ctx(), key, bytes);
    assets::paint_icon(
        ui.painter(),
        &icon,
        Rect::from_center_size(center, Vec2::splat(size)),
        tint,
    );
}

fn menu_entry(ui: &mut egui::Ui, label: &str, key: &'static str, icon: [&'static [u8]; 3]) -> bool {
    let (r, resp) =
        ui.allocate_exact_size(vec2(ui.available_width().max(166.), 34.), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 4., color("windowBgOver"));
    }
    mask(
        ui,
        key,
        icon,
        r.left_center() + vec2(23., 0.),
        24.,
        color("menuIconFgOver"),
    );
    ui.painter().text(
        r.left_center() + vec2(50., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.),
        color("windowFg"),
    );
    resp.clicked()
}

fn subtitle(ui: &mut egui::Ui, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 51.), Sense::hover());
    ui.painter().text(
        r.min + vec2(22., 23.),
        Align2::LEFT_CENTER,
        text,
        crate::ui::theme::semibold(14.),
        color("windowActiveTextFg"),
    );
}

fn public_link(names:&[grammers_tl_types::types::Username],username:&str)->(&'static str,String) {
    if names.len()>1 {
        let active=names.iter().filter(|n|n.active).count();
        ("Публичные ссылки",format!("{active}/{}",names.len()))
    }else{
        ("Публичная ссылка",format!("t.me/{username}"))
    }
}

fn primary(ui: &mut egui::Ui, label: &str, margin: f32, h: f32) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let r = r.shrink2(vec2(margin, 0.));
    let click = ui
        .interact(r, response.id.with("primary"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.painter().rect_filled(
        r,
        if h >= 42. { 4. } else { h / 2. },
        color(if click.hovered() {
            "activeButtonBgOver"
        } else {
            "activeButtonBg"
        }),
    );
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        crate::ui::theme::semibold(13.),
        color("activeButtonFg"),
    );
    click.clicked()
}
fn inset(ui: &mut egui::Ui, v: i8, f: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(22, v))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            f(ui);
        });
}

pub(super) fn launch_row(ui: &mut egui::Ui, actions: &mut Vec<super::Action>) {
    ui.add_space(16.);
    if primary(ui, "Открыть приложение", 16., 40.) {
        actions.push(super::Action::Bot(Action::Open))
    }
    ui.add_space(19.);
    if crate::ui::appearance::divider_link(
        ui,"Открывая это мини-приложение, Вы принимаете\n","Условия использования мини-приложений","." ,Some(program::TERMS))
    {
        actions.push(super::Action::Bot(Action::Link(program::TERMS.into())));
    }
}
pub(super) fn actions(
    ui: &mut egui::Ui,
    chat: &Chat,
    d: &Details,
    info: &Info,
    overview: Option<&Overview>,
    out: &mut Vec<super::Action>,
) {
    if let Some(p) = d
        .program
        .as_ref()
        .filter(|p| p.commission > 0)
    {
        divider(ui);
        ui.add_space(7.);
        let amount = percent(p.commission);
        if row(ui, "menu/share2", tr("lng_manage_peer_bot_star_ref", "Партнёрская программа"), Some(&amount)).clicked()
        {
            out.push(super::Action::Bot(Action::Affiliate))
        }
        ui.add_space(6.);
        group::hint(
            ui,
            &format!(
                "Поделитесь ссылкой на {} с друзьями и получайте {amount} от их трат.",
                chat.title
            ),
        );
    } else if !d.has_app || overview.is_some_and(|o| !o.counters.is_empty()) {
        divider(ui);
    }
    ui.add_space(6.);
    if let Some(view) = earn::balances(ui, d, info, overview, false) {
        out.push(super::Action::View(view));
    }
    if let Some(label) = d.invite_label() {
        if row(ui,"info/info_add_member",label,None).clicked() {
            out.push(super::Action::Bot(Action::Invite));
        }
        if let Some(about)=d.invite_about() {
            crate::ui::appearance::divider_text(ui,about);
        }
    }
    if info.can_report {
        for (cmd, label, icon) in [
            ("help", "Помощь с ботом", "info/info_information"),
            ("settings", "Настройки бота", "menu/manage"),
        ] {
            if let Some(name) = d.command(cmd)
                && row(ui, icon, label, None).clicked()
            {
                out.push(super::Action::Bot(Action::Command(name.into())));
            }
        }
        if row(ui, "menu/2sv_off", "Политика конфиденциальности бота", None).clicked()
        {
            let action = if let Some(url) = &d.policy {
                Action::Link(url.clone())
            } else if let Some(cmd) = d.command("privacy") {
                Action::Command(cmd.into())
            } else {
                Action::Link("https://telegram.org/privacy-tpa".into())
            };
            out.push(super::Action::Bot(action));
        }
    }
}
fn work(app: &mut RAyugramApp, id: i64, w: Work) {
    if app.peer_info.bot.pending.is_none() {
        app.peer_info.bot.joining=matches!(w,Work::Referral{join:true,..});
        app.peer_info.bot.writing_links = matches!(w, Work::SaveLinks { .. });
        request(app, id, Request::Bot(w));
    }
}
pub(super) fn apply(app: &mut RAyugramApp, chat: &Chat, a: Action) {
    let Some(Ok(info)) = &app.peer_info.result else {
        return;
    };
    let Some(d) = &info.bot else { return };
    if app.peer_info.bot.pending.is_some() {
        return;
    }
    match a {
        Action::Invite if d.invite_label().is_some() => {
            app.peer_info.bot = State {
                dialog: Some(Dialog::Invite),
                invite: invite::Picker::open(),
                ..Default::default()
            }
        }
        Action::Edit if d.editable => {
            app.peer_info.bot = State {
                dialog: Some(Dialog::Edit),
                name: d.title(&chat.title).to_owned(),
                original_name: d.title(&chat.title).to_owned(),
                about: info.bio.clone(),
                ..Default::default()
            }
        }
        Action::Block if d.blockable => work(app, chat.id, Work::Block(!d.blocked)),
        Action::Open if d.has_app => {
            app.peer_info = Default::default();
            bot_keyboard::open_main(app, chat.id, chat.title.clone());
        }
        Action::Command(c) if d.command(&c).is_some() => {
            super::apply(app, chat, super::Action::Chat);
            app.send_bot_command(chat.id, format!("/{c}"), None);
        }
        Action::Link(url) => bot_keyboard::open_link(app, url, false),
        Action::Affiliate if d.program.as_ref().is_some_and(|p|p.commission>0) => {
            app.peer_info.bot = State {
                dialog: Some(Dialog::Referral),
                ..Default::default()
            };
            work(app, chat.id, app.peer_info.bot.referral_request(false));
        }
        _ => {}
    }
}

pub(super) fn receive(app: &mut RAyugramApp, chat: &Chat) -> bool {
    let state = &mut app.peer_info.bot;
    let Some(result) = state.reply.take() else {
        return false;
    };
    let writing_links = std::mem::take(&mut state.writing_links);
    match result {
        Err(err) => {
            state.links.closing = false;
            state.invite.inspecting=false;
            state.error = Some(if writing_links { links::error(&err) } else {err});
        }
        Ok(Reply::Links { names, fragment, error }) => {
            state.error = error.as_deref().map(links::error);
            if state.error.is_some() { state.links.closing = false; }
            if let Some(Ok(info)) = &mut app.peer_info.result
                && let Some(bot) = &mut info.bot
            {
                bot.usernames.clone_from(&names);
                info.usernames = names.iter().filter(|n| n.active && !n.username.is_empty()).cloned().collect();
            }
            state.links.update(names, fragment);
            if state.links.closing {
                state.dialog = Some(Dialog::Edit);
            }
        }
        Ok(Reply::Managed) => {
            app.peer_info = Default::default();
            app.open_peer_link(PeerTarget::Username("BotFather".into()), Destination::Chat);
            return true;
        }

        Ok(Reply::Communities(rows)) => state.community.peers = rows,
        Ok(Reply::Existing(owner, page)) => {
            state.owner = Some(owner);
            state.offset = page.next;
            for row in page.rows {
                if !state
                    .programs
                    .iter()
                    .any(|item| item.peer.id == row.peer.id)
                {
                    state.programs.push(row);
                }
            }
        }
        Ok(Reply::Referral(link, recipients)) => {
            if let Some(rows) = recipients {
                state.recipients = rows;
                state.recipients_loaded = true;
            }
            state.checked = true;
            if link.is_some() { state.referral_art.replay(); }
            state.referral = link;
        }
        Ok(Reply::InviteAdmin(target,access,person))=>{
            if let Some(Ok(info))=&app.peer_info.result && let Some(b)=&info.bot
                && !state.invite.inspected(b,target,access,*person) {
                state.error=Some("Нет прав для добавления администратора".to_owned());
            }
        }
        Ok(Reply::Upgraded(group,error))=>{
            app.peer_info=Default::default();
            app.refresh_chats();
            app.open_discovered_peer(&group);
            if let Some(err)=error {app.global_error=Some(err);}
            return true;
        }
        Ok(Reply::Invited) => {
            if let Some(target) = state.invite.target.take() {
                app.peer_info=Default::default();
                app.select_discovered_chat(target);
                return true;
            }
        }
        Ok(result @ (Reply::Changed | Reply::CommunityRequested | Reply::CommunityPhotoFailed)) => {
            let notice = match result {
                Reply::CommunityRequested => Some("Заявка отправлена администраторам сообщества."),
                Reply::CommunityPhotoFailed => {
                    Some("Сообщество создано. Не удалось загрузить фотографию.")
                }
                _ => match state.dialog {
                    Some(Dialog::Communities)=>Some(state.community.success(community::Kind::Bot)),
                    _ => None,
                },
            };
            if let Some(text) = notice {
                app.status_notice = Some((text.into(), Instant::now()));
            }
            if state.dialog == Some(Dialog::Edit) && state.photo.is_some() {
                app.avatars.remove(&chat.id);
                app.fallback_avatars.remove(&chat.id);
            }
            let linked = app.peer_info.linked.clone();
            load(app, chat.id, linked);
            return true;
        }
    }
    false
}

// A disabled bot username editor leaves Escape to LayerStackWidget.
// The explicit close button still goes back to the edit box.
fn prev(d: Dialog, escape: bool) -> Option<Dialog> {
    use Dialog::*;
    match d {
        Edit | Invite | Referral => None,
        Links if escape => None,


        ConfirmLink => Some(Links),
        Existing | ConfirmProgram => Some(Setup),
        Setup => None,
        _ => Some(Edit),
    }
}

fn heading(ui: &mut egui::Ui, title: &str, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().text(
        rect.left_top() + vec2(24., 24.),
        Align2::LEFT_CENTER,
        title,
        crate::ui::theme::semibold(16.),
        color("boxTitleFg"),
    );
}
fn caption(d: Dialog) -> &'static str {
    use Dialog::*;
    match d {
        Edit => "Изменить информацию о боте",
        Links => "Имя пользователя",
        Setup => tr("lng_star_ref_title","Партнёрская программа"),
        ConfirmProgram => tr("lng_star_ref_warning_title","Предупреждение"),
        Existing => tr("lng_star_ref_list_title","Партнёрские программы"),
        Invite => unreachable!("invitation has its own layer"),
        Referral => "",
        Communities => "Сообщество",
        ConfirmLink => "",
    }
}
pub(super) fn show(root: &mut egui::Ui, app: &mut RAyugramApp, chat: &Chat) {
    if !matches!(&app.peer_info.result, Some(Ok(info)) if info.bot.is_some()) { return; }
    let mut s = std::mem::take(&mut app.peer_info.bot);
    if s.dialog == Some(Dialog::Edit) && s.editor.overlay(root, app, &mut s.photo) {
        app.peer_info.bot = s;
        return;
    }
    let Some(Ok(info)) = &app.peer_info.result else {return;};
    let Some(b) = &info.bot else {return;};
    let dialog = s.dialog.unwrap();
    if dialog==Dialog::Invite {
        let next=invite::show(root,app,chat,b,&mut s);
        app.peer_info.bot=s;
        if let Some(item)=next{work(app,chat.id,item);}
        return;
    }
    let mut next = None;
    let mut close = false;
    let mut balance = None;
    let body = super::super::window::body_rect(root);
    if s.program_visible() {
        if !b.editable || s.program.is_none() || b.setup_limits.is_none() { return; }
        match program::layer(root,body,chat.id,&mut s,&mut next) {
            program::Event::Dismiss => {app.peer_info=Default::default();return;}
            program::Event::Back => return,
            program::Event::Stay => {}
        }
        if dialog==Dialog::Setup {
            app.peer_info.bot=s;
            if let Some(w)=next { work(app,chat.id,w); }
            return;
        }
    }
    if dialog==Dialog::Communities {
        let subject=community::Subject{kind:community::Kind::Bot,linked:b.community,name:&s.original_name};
        if !b.editable { return; }
        match s.community.show(root,app,chat.id,subject,s.pending.is_some(),&mut s.error) {
            community::Event::Stay=>{},
            community::Event::Back=>{
                s.dialog=Some(Dialog::Edit);
                s.error=None;
                s.community=Default::default();
            },
            community::Event::Dismiss=>return,
            community::Event::Send(request)=>next=Some(Work::Community(request)),
        }
        app.peer_info.bot=s;
        if let Some(work_item)=next{work(app,chat.id,work_item);}
        return;
    }
    let width = (body.width() - 16.).clamp(
        120.,
        match dialog {
            Dialog::Referral | Dialog::Links | Dialog::ConfirmLink | Dialog::ConfirmProgram => 320.,
            _ => 364.,
        },
    );
    let max_h = (body.height() - 20.).max(180.);
    let title_h = match dialog {
        Dialog::ConfirmLink | Dialog::Referral => 0.,
        Dialog::Links | Dialog::Edit | Dialog::Existing | Dialog::ConfirmProgram => 48.,
        _ => 54.,
    };
    let id = egui::Id::unique(("bot-profile-dialog", chat.id, dialog));
    let modal = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .constrain_to(body)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO),
        )
        .backdrop_color(color("layerBg"))
        .frame(egui::Frame::new().fill(color("windowBg")).corner_radius(6.))
        .show(root.ctx(), |ui| {
            ui.set_width(width);
            // Let the content grow again after the short loading or switching state.
            ui.set_max_height(max_h);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            if title_h > 0. {
                heading(ui, caption(dialog), title_h);
            }
            let busy = s.pending.is_some();
            ui.add_enabled_ui(!busy || dialog==Dialog::Existing, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(dialog)
                    .min_scrolled_height(64.)
                    .auto_shrink([false, dialog!=Dialog::Existing])
                    .max_height(match dialog {
                        Dialog::Referral => max_h,
                        Dialog::Existing => (max_h-title_h-54.).min(492.),

                        _ => max_h - title_h - 54.,
                    })
                    .show(ui, |ui| {
                        ui.set_min_width(width);
                        use Dialog::*;
                        match dialog {
                            Edit => balance = edit(ui, app, chat.id, b, info, &mut s, &mut next),
                            Links => links::show(ui, &mut s),
                            ConfirmLink => inset(ui, 18, |ui| {
                                ui.label(
                                    if s.links.toggle.as_ref().is_some_and(|(_, show)| *show) {
                                        tr("lng_bot_usernames_activate_description","Показывать эту ссылку в профиле бота?")
                                    } else {
                                        tr("lng_bot_usernames_deactivate_description","Скрыть эту ссылку из профиля бота?")
                                    },
                                );
                            }),
                            Invite => unreachable!("invitation has its own layer"),
                            Setup => unreachable!("setup is a profile page"),
                            ConfirmProgram => program::confirm(ui,&s),
                            Existing => program::existing(ui, app, chat, b, &mut s, &mut next),
                            Communities => unreachable!("community has its own layer"),
                            Referral => {
                                if let Some(item) = s.selected.clone() {
                                    let p = Program {
                                        commission: item.commission,
                                        months: item.duration,
                                        daily: item.daily_revenue,
                                        end: None,
                                    };
                                    affiliate(
                                        ui,
                                        app,
                                        item.peer.id,
                                        &item.peer.title,
                                        &p,
                                        &mut s,
                                        &mut next,
                                        &mut close,
                                    )
                                } else if let Some(program) = &b.program {
                                    affiliate(
                                        ui,
                                        app,
                                        chat.id,
                                        &chat.title,
                                        program,
                                        &mut s,
                                        &mut next,
                                        &mut close,
                                    )
                                }
                            }
                        }
                        if busy {
                            spinner(ui);
                        }
                        if let Some(e) = &s.error {
                            inset(ui, 8, |ui| {
                                ui.colored_label(color("attentionButtonFg"), e);
                            });
                        }
                    });
                if dialog != Dialog::Referral {
                    let rect = ui.allocate_space(vec2(width,54.)).1;
                    let right = footer(ui,rect,&mut s,dialog,b,info,&mut next);
                    let label = if matches!(dialog,Dialog::Links | Dialog::Existing) {"Закрыть"} else {"Отмена"};
                    if channel_settings::modal_footer_button(ui,rect,right,label,true).0 {
                        if dialog == Dialog::Links { next=s.links.save(true); }
                        close = next.is_none();
                    }
                }
            });
        });
    let dismissed = modal.should_close();
    let escape = dismissed && !modal.backdrop_response.clicked() && !modal.response.should_close();
    // A late read may be discarded on Escape. Never dismiss a write in flight.
    let reading_links = dialog == Dialog::Links && !s.links.closing && !s.writing_links;
    if std::mem::take(&mut s.copied_referral) {
        app.status_notice=Some(("Ссылка скопирована".into(),Instant::now()));
    }
    if let Some(peer)=s.open_program.take() {
        app.peer_info=Default::default();
        app.open_peer_link(peer,Destination::Chat);
        return;
    }
    let reading_program = dialog==Dialog::Existing || (dialog==Dialog::Referral && !s.joining);
    if (dismissed || close) && (s.pending.is_none() || (escape && reading_links) || reading_program) {
        if reading_program {s.pending=None;}
        s.dialog = if dialog == Dialog::Referral && s.selected.take().is_some() {
            Some(Dialog::Existing)
        } else {
            prev(dialog, escape)
        };
        s.error = None;
        if s.dialog.is_none() {
            s = State::default()
        }
    }
    if s.dialog != Some(dialog) {
        s.error = None;
    }
    if s.open_manager {
        app.peer_info = Default::default();
        app.open_peer_link(PeerTarget::Username("BotFather".into()), Destination::Chat);
        return;
    }
    if s.open_community {
        if let Some(peer) = b.linked_peer.clone() {
            super::open_link(app, crate::telegram::discovery_chat(&peer, title(&peer)));
            return;
        }
        s.open_community = false;
    }
    app.peer_info.bot = s;
    if let Some(w) = next {
        work(app, chat.id, w)
    } else if let Some(view) = balance {
        // Leave the editor draft intact underneath the revenue section.
        super::apply(app, chat, super::Action::View(view));
    }
}

fn edit(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    id: i64,
    b: &Details,
    info: &Info,
    s: &mut State,
    next: &mut Option<Work>,
) -> Option<View> {
    s.editor.fields(
        ui,
        app,
        id,
        &mut editor::Fields {
            title: &mut s.name,
            about: &mut s.about,
            info: b.editable,
            broadcast: false,
            forum: false,
            bot: true,
        },
    );
    divider(ui);
    ui.add_space(5.);
    let username = info
        .username()
        .filter(|name| !name.is_empty())
        .or_else(|| {
            b.usernames
                .iter()
                .find(|name| name.active)
                .map(|n| n.username.as_str())
        })
        .unwrap_or_default();
    let (caption,value)=public_link(&b.usernames,username);
    if (!username.is_empty() || !b.usernames.is_empty())
        && group::row(ui, caption, &value, Icon::Mask(resource!("menu/links_profile")))
    {
        s.links = Default::default();
        s.links.update(b.usernames.clone(), false);
        s.dialog = Some(Dialog::Links);
        *next = Some(Work::Links);
    }
    let balance = earn::balances(ui, b, info, app.peer_info.overview.as_ref().and_then(|o| o.as_ref().ok()), true);
    let p = b.program.as_ref().filter(|p| p.commission > 0);
    if b.setup_limits.is_some() && group::row(
        ui,
        tr("lng_star_ref_title","Партнёрская программа"),
        &p.map(|p| percent(p.commission))
            .unwrap_or_else(|| "Нет".into()),
        Icon::Mask(resource!("menu/stars_share")),
    ) {
        s.program = crate::telegram::peer_info::bot::program::Draft::new(b);
        s.stopping = false;
        if s.program.is_some() {s.dialog = Some(Dialog::Setup);}
    }
    if !username.is_empty() {
        for (label, icon, kind) in [
            (
                "Изменить приветствие",
                resource!("menu/edit"),
                Manager::Intro,
            ),
            (
                "Изменить команды",
                resource!("menu/bot_commands"),
                Manager::Commands,
            ),
            (
                "Изменить настройки бота",
                resource!("menu/settings"),
                Manager::Settings,
            ),
        ] {
            if group::row(ui, label, "", Icon::Mask(icon)) {
                *next = Some(Work::Manage(kind, username.into()))
            }
        }
    }
    ui.add_space(5.);
    // The explanatory link opens the history without a /start parameter.
    s.open_manager=crate::ui::appearance::divider_link(ui,
        "Управлять ботом можно с помощью ","@BotFather",".",Some("https://t.me/BotFather"));
    ui.add_space(5.);
    divider(ui);
    ui.add_space(5.);
    if let Some(id) = b.community {
        if let Some(peer) = &b.linked_peer
            && group::community_row(ui, app, peer)
        {
            s.open_community = true;
        }
        if community::remove_button(ui,community::Kind::Bot) {
            s.community = community::Flow::remove(id);
            s.dialog = Some(Dialog::Communities);
        }
    } else if group::row(
        ui,
        community::Kind::Bot.add(),
        "",
        Icon::Svg(include_bytes!(
            "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/community.svg"
        )),
    ) {
        s.dialog = Some(Dialog::Communities);
        s.community=Default::default();
        *next = Some(Work::Community(Community::Communities));
    }
    ui.add_space(6.);
    if b.community.is_none() {
        group::hint(
            ui,
            community::Kind::Bot.about(),
        )
    }
    balance
}


fn affiliate(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    bot_id: i64,
    bot_title: &str,
    p: &Program,
    s: &mut State,
    next: &mut Option<Work>,
    close: &mut bool,
) {
    let name = s
        .recipient
        .as_ref()
        .map(title)
        .unwrap_or_else(|| app.account.name.clone());
    let id = s
        .recipient
        .as_ref()
        .and_then(|p| p.id().bot_api_dialog_id())
        .unwrap_or(app.account.id);
    let linked=s.referral.is_some();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), if linked {113.}else{103.}), Sense::hover());
    let x = rect.right_top() + vec2(-24., 24.);
    let hit = ui.interact(
        Rect::from_center_size(x, Vec2::splat(36.)),
        ui.scope_id().with("affiliate-close"),
        Sense::click(),
    );
    if hit.clicked() {
        *close = true
    }
    for dy in [-1., 1.] {
        ui.painter().line_segment(
            [x - vec2(5., 5. * dy), x + vec2(5., 5. * dy)],
            Stroke::new(
                1.5,
                color(if hit.hovered() {
                    "windowFg"
                } else {
                    "windowSubTextFg"
                }),
            ),
        );
    }
    if linked {
        referral::linked(ui,rect,s,bot_title,id,&name,app,close);
        return;
    }
    for (offset, id, name) in [(-51., bot_id, bot_title), (51., id, name.as_str())] {
        app.request_avatar(id);
        widgets::avatar(
            ui,
            Rect::from_center_size(rect.center_top() + vec2(offset, 62.), Vec2::splat(60.)),
            app.avatar_for(id),
            name,
            id,
        );
    }
    mask(
        ui,
        "bot-referral-arrow",
        resource!("mediaview/next"),
        rect.center_top() + vec2(0., 62.),
        24.,
        color("windowSubTextFg"),
    );
    let badge = rect.center_top() + vec2(73., 82.);
    ui.painter().circle_filled(badge, 14., color("windowBg"));
    let mut mesh = egui::Mesh::default();
    for i in 0..32 {
        let v = Vec2::angled(std::f32::consts::TAU * i as f32 / 32.);
        let t = (v.x - v.y + 2.) / 4.;
        mesh.colored_vertex(
            badge + v * 12.,
            color("premiumButtonBg1").lerp_to_gamma(color("premiumButtonBg3"), t),
        );
        if i > 1 {
            mesh.add_triangle(0, i - 1, i);
        }
    }
    ui.painter().add(mesh);
    mask(
        ui,
        "bot-referral-badge",
        resource!("payments/small_star"),
        badge,
        20.,
        Color32::WHITE,
    );
    inset(ui, 0, |ui| {
        let title = ui.painter().layout_no_wrap(
            tr("lng_star_ref_title","Партнёрская программа").into(),
            crate::ui::theme::semibold(16.),
            color("windowBoldFg"),
        );
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 25.), Sense::hover());
        ui.painter().galley(
            r.center() - title.size() * 0.5,
            title,
            color("windowBoldFg"),
        );
        ui.add_space(11.);
        referral::description(ui,bot_title,p.commission,p.months,None);
        ui.add_space(18.);
        if let Some(v) = &p.daily {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
            let fg = color("windowFg");
            ui.painter().text(
                r.center_top() + vec2(0., 9.),
                Align2::CENTER_CENTER,
                "Средний доход приложения от",
                FontId::proportional(13.),
                fg,
            );
            let line = ui.painter().layout_no_wrap(
                "пользователя в день:".into(),
                FontId::proportional(13.),
                fg,
            );
            let number =
                ui.painter()
                    .layout_no_wrap(v.clone(), crate::ui::theme::semibold(13.), fg);
            let left = r.center() + vec2(-(line.size().x + 25. + number.size().x) / 2., 0.);
            let star = left + vec2(line.size().x + 13., 9.);
            ui.painter().galley(left, line, fg);
            settings_store::affiliate_star(ui, Rect::from_center_size(star, Vec2::splat(18.)));
            ui.painter().galley(star + vec2(12., -9.), number, fg);
            ui.add_space(6.);
        }
        recipient_menu(ui, app, s, bot_id, id, &name, next);
        ui.add_space(11.);
        {
            if s.checked {
                if primary(ui, tr("lng_star_ref_one_join","Участвовать"), 0., 42.) {
                    *next = Some(s.referral_request(true));
                }
            } else if s.error.is_some() && primary(ui, "Повторить", 0., 42.) {
                *next = Some(s.referral_request(false));
            }
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.), Sense::hover());
            let fg = color("windowSubTextFg");
            let font = FontId::proportional(13.);
            ui.painter().text(
                r.center_top() + vec2(0., 18.),
                Align2::CENTER_CENTER,
                "Вступая в программу, Вы принимаете",
                font.clone(),
                fg,
            );
            let link = ui.painter().layout_no_wrap(
                "условия".into(),
                font.clone(),
                color("windowActiveTextFg"),
            );
            let more = ui
                .painter()
                .layout_no_wrap(" партнёрских программ.".into(), font, fg);
            let left = r.center() - vec2((link.size().x + more.size().x) / 2., 0.);
            let hit = ui
                .interact(
                    Rect::from_min_size(left, link.size()),
                    ui.scope_id().with("terms"),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.painter()
                .galley(left + vec2(link.size().x, 0.), more, fg);
            ui.painter().galley(left, link, color("windowActiveTextFg"));
            crate::ui::appearance::copy_link_menu(&hit, program::TERMS);
            if hit.clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(program::TERMS));
            }
        }
    });
}

fn recipient_menu(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    s: &mut State,
    bot: i64,
    current: i64,
    name: &str,
    next: &mut Option<Work>,
) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::hover());
    ui.painter().text(
        r.center_top() + vec2(0., 9.),
        Align2::CENTER_CENTER,
        tr("lng_star_ref_link_recipient","Получатель комиссии:"),
        FontId::proportional(13.),
        color("windowFg"),
    );
    let selectable = s.referral.is_none() && s
        .recipients
        .iter()
        .any(|p| p.id().bot_api_dialog_id().is_some_and(|id| id != bot));
    let extra = if selectable { 70. } else { 52. };
    let text = crate::ui::chats::ellipsize(
        ui,
        app.display_text(name),
        FontId::proportional(13.),
        (r.width() - extra).max(10.),
    );
    let label = ui
        .painter()
        .layout_no_wrap(text, FontId::proportional(13.), color("windowFg"));
    let pill = Rect::from_center_size(
        r.center_bottom() - vec2(0., 16.),
        vec2(label.size().x + extra, 32.),
    );
    let button = ui.interact(
        pill,
        ui.scope_id().with("recipient"),
        if selectable {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    ui.painter().rect_filled(
        pill,
        16.,
        color(if selectable && button.hovered() {
            "windowBgOver"
        } else {
            "lightButtonBgOver"
        }),
    );
    widgets::avatar(
        ui,
        Rect::from_center_size(pill.left_center() + vec2(16., 0.), Vec2::splat(32.)),
        app.avatar_for(current),
        name,
        current,
    );
    ui.painter().galley(
        pill.left_center() + vec2(37., -9.),
        label,
        color("windowFg"),
    );
    if !selectable {
        return;
    }
    mask(
        ui,
        "bot-dropdown",
        resource!("intro_country_dropdown"),
        pill.right_center() - vec2(18., 0.),
        12.,
        color("lightButtonFg"),
    );
    let button = button.on_hover_cursor(egui::CursorIcon::PointingHand);
    let mut picked = None;
    egui::Popup::menu(&button)
        .at_position(pill.center_top()+vec2(5.,0.))
        .gap(0.)
        .width(200.)
        .frame(crate::ui::history_menu::history_popup_frame())
        .show(|ui| {
            ui.set_width(200.);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let mut rows = vec![(app.account.id, app.account.name.clone(), None)];
            for p in &s.recipients {
                if let Some(id) = p.id().bot_api_dialog_id()
                    && id != bot
                    && id != app.account.id
                {
                    rows.push((id, title(p), Some(p)));
                }
            }
            rows.sort_by_cached_key(|(_, name, _)| crate::text::names::sort_key(name));
            egui::ScrollArea::vertical()
                .max_height(310.)
                .show(ui, |ui| {
                    ui.add_space(3.);
                    for (id, name, peer) in rows {
                        let (r, resp) = ui.allocate_exact_size(vec2(200., 40.), Sense::click());
                        if !ui.is_rect_visible(r) {
                            continue;
                        }
                        if resp.hovered() {
                            ui.painter().rect_filled(r, 0., color("windowBgOver"));
                        }
                        let center = r.left_center() + vec2(28., 0.);
                        if id == current {
                            ui.painter().circle_stroke(
                                center,
                                15.,
                                Stroke::new(1.5, color("windowActiveTextFg")),
                            );
                        }
                        app.request_avatar(id);
                        widgets::avatar(
                            ui,
                            Rect::from_center_size(
                                center,
                                Vec2::splat(if id == current { 24. } else { 30. }),
                            ),
                            app.avatar_for(id),
                            app.display_text(&name),
                            id,
                        );
                        let text = crate::ui::chats::ellipsize(
                            ui,
                            app.display_text(&name),
                            FontId::proportional(13.),
                            128.,
                        );
                        ui.painter().text(
                            r.min + vec2(57., 12.),
                            Align2::LEFT_CENTER,
                            text,
                            FontId::proportional(13.),
                            color("windowFg"),
                        );
                        ui.painter().text(
                            r.min + vec2(57., 29.),
                            Align2::LEFT_CENTER,
                            if peer.is_none() {
                                "личный аккаунт"
                            } else if id < 0 {
                                "канал"
                            } else {
                                "бот"
                            },
                            FontId::proportional(12.),
                            color("windowSubTextFg"),
                        );
                        if resp.clicked() {
                            if id != current {
                                picked = Some(peer.cloned());
                            }
                            ui.close();
                        }
                    }
                });
        });
    if let Some(choice) = picked {
        s.recipient = choice;
        s.checked = false;
        s.referral = None;
        *next = Some(s.referral_request(false));
    }
}


fn footer(
    ui: &mut egui::Ui,
    rect: Rect,
    s: &mut State,
    d: Dialog,
    b: &Details,
    info: &Info,
    next: &mut Option<Work>,
) -> f32 {
    use Dialog::*;
    let right=rect.right()-10.;
    let (label,enabled,attention) = match d {
        Edit if b.editable => ("Сохранить",!s.name.trim().is_empty(),false),
        ConfirmProgram if b.editable && s.program.is_some() => (program::confirmation_label(s),true,s.stopping),

        ConfirmLink if b.editable => (if s.links.toggle.as_ref().is_some_and(|(_,active)|*active){tr("lng_usernames_activate_confirm","Показать")}else{tr("lng_usernames_deactivate_confirm","Скрыть")},true,false),
        _=>return right,
    };
    let (click,left)=channel_settings::footer_button_style(ui,rect,right,label,enabled,attention);
    if enabled && (click || (d==Edit && s.editor.submitted())) {
        match d {
            Edit => {
                let name=s.name.trim();
                if name==s.original_name && s.about==info.bio && s.photo.is_none() {
                    s.dialog=None;
                } else {
                    *next=Some(Work::Save {
                        name:(name!=s.original_name).then(||name.to_owned()),
                        about:(s.about!=info.bio).then(||s.about.clone()),
                        photo:s.photo.clone(),
                    });
                }
            }
            ConfirmProgram => {
                if let Some(draft)=&s.program { *next=Some(Work::Program(draft.update(s.stopping))); }
            }

            ConfirmLink => {
                *next=s.links.save(false);
                s.dialog=Some(Links);
            }
            _=>{}
        }
    }
    left-6.
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multiple_bot_usernames_show_an_active_count() {
        let item=|name:&str,active|grammers_tl_types::types::Username{
            username:name.into(),active,editable:active,expired:false,deletable:false,
        };
        let names=[item("test_bot",true),item("inactive",false)];
        assert_eq!(public_link(&names,"test_bot"),("Публичные ссылки","1/2".into()));
        assert_eq!(public_link(&names[..1],"test_bot"),("Публичная ссылка","t.me/test_bot".into()));
    }

    #[test]
    fn partial_link_failure_keeps_the_editor_and_uses_the_server_order() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let chat = crate::ui::chats::tests::private_chat(42);
        let state = &mut app.peer_info.bot;
        state.dialog = Some(Dialog::Links);
        state.writing_links = true;
        state.links.closing = true;
        state.reply = Some(Ok(Reply::Links {
            names: vec![grammers_tl_types::types::Username {
                username: "active".into(),
                editable: false,
                active: true,
                expired: false,
                deletable: false,
            }],
            fragment: false,
            error: Some("USERNAMES_ACTIVE_TOO_MUCH".into()),
        }));
        receive(&mut app, &chat);
        let state = &mut app.peer_info.bot;
        assert_eq!(state.dialog, Some(Dialog::Links));
        assert!(!state.links.closing && !state.writing_links);
        assert_eq!(state.links.names[0].username, "active");
        assert!(state.error.as_ref().unwrap().contains("10"));
        assert!(state.links.save(true).is_none());
    }

    #[test]
    fn bot_escape_differs_from_explicit_close_for_public_links() {
        assert_eq!(prev(Dialog::Links, true), None);
        assert_eq!(prev(Dialog::Links, false), Some(Dialog::Edit));
        assert_eq!(prev(Dialog::ConfirmLink, true), Some(Dialog::Links));
        assert_eq!(prev(Dialog::Communities, true), Some(Dialog::Edit));

    }
    #[test]
    fn owner_only_editor_and_stale_responses() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut chat = crate::ui::chats::tests::private_chat(42);
        chat.bot = true;
        app.peer_info.chat = Some(chat.id);
        app.peer_info.linked = Some(chat.clone());
        let set = |app: &mut RAyugramApp, editable| {
            app.peer_info.result = Some(Ok(Info {
                usernames: vec![grammers_tl_types::types::Username {
                    username: "example_bot".into(), active: true, editable: true,
                    expired: false, deletable: false,
                }],
                bot: Some(Details {
                    editable,
                    blockable: true,
                    ..Default::default()
                }),
                ..Default::default()
            }));
        };
        set(&mut app, false);
        apply(&mut app, &chat, Action::Edit);
        assert_eq!(app.peer_info.bot.dialog, None);
        set(&mut app, true);
        apply(&mut app, &chat, Action::Edit);
        assert_eq!(app.peer_info.bot.dialog, Some(Dialog::Edit));
        app.peer_info.bot.pending = Some(8);
        app.peer_info.receive_page(7, Ok(Page::Bot(Reply::Changed)));
        assert!(app.peer_info.bot.reply.is_none());
        app.peer_info.receive_page(8, Err("TEST".into()));
        receive(&mut app, &chat);
        assert_eq!(app.peer_info.bot.error.as_deref(), Some("TEST"));
        assert_eq!(app.peer_info.bot.dialog, Some(Dialog::Edit));
    }
    #[test]
    fn failed_community_photo_after_creation_reloads_profile_and_discards_the_draft() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let chat = crate::ui::chats::tests::private_chat(42);
        app.peer_info.chat = Some(chat.id);
        app.peer_info.bot.dialog = Some(Dialog::Communities);
        app.peer_info.bot.pending = Some(19);
        app.peer_info
            .receive_page(19, Ok(Page::Bot(Reply::CommunityPhotoFailed)));
        assert!(receive(&mut app, &chat));
        assert_eq!(app.peer_info.bot.dialog, None);
        assert!(app.peer_info.bot.pending.is_none());
        assert!(app.status_notice.as_ref().unwrap().0.contains("создано"));
        assert!(!receive(&mut app, &chat));
    }

    #[test]
    fn viewing_an_existing_program_only_checks_the_selected_bot() {
        use grammers_session::types::{PeerAuth, PeerId, PeerRef};
        let reference = PeerRef {
            id: PeerId::from_bot_api_dialog_id(123).unwrap(),
            auth: PeerAuth::default(),
        };
        let mut s = State::default();
        assert!(matches!(
            s.referral_request(false),
            Work::Referral {
                bot: None,
                load_recipients: true,
                join: false,
                ..
            }
        ));
        s.selected = Some(store::Program {
            peer: store::Recipient {
                flags: Default::default(),
                id: 123,
                reference,
                title: "Test".into(),
                username: None,
                online: false,
            },
            commission: 200,
            duration: Some(12),
            daily_revenue: None,
        });
        let Work::Referral { bot, join, .. } = s.referral_request(false) else {
            panic!()
        };
        assert_eq!(bot, Some(reference));
        assert!(!join);
        s.recipients_loaded = true;
        for join in [false, true] {
            assert!(matches!(s.referral_request(join),Work::Referral {
                load_recipients:false, join:requested, ..
            } if requested==join));
        }
        assert_eq!(prev(Dialog::Existing, false), Some(Dialog::Setup));
    }

    #[test]
    fn duration_and_percent() {
        assert_eq!(percent(800), "80%");
        assert_eq!(percent(25), "2,5%");
        assert_eq!(prev(Dialog::Setup,true), None);
        assert_eq!(settings_store::program_duration(Some(1)),"1 месяц");
    }
}
