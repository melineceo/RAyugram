use crate::{
    app::RAyugramApp,
    telegram::{
        Command,
        settings_privacy::{
            ACCOUNT_TTL_DAYS, BlockedPeer, Key, OverviewAction, OverviewValues,
        },
    },
    ui::{
        appearance::{
            divider_text, no_icon_settings_row, section_divider, settings_row, source_settings_row,
            subsection_title, toggle_row,
        },
        assets::MenuIcon, SettingsPage,
    },
};
use eframe::egui;

mod blocked;
pub(super) mod extensions;
pub(super) mod security;
mod timer;

#[derive(Default)]
pub struct Overview {
    pub(super) standalone_timer: bool,
    security: security::State,
    blocked: Option<Vec<BlockedPeer>>,
    blocked_pending: bool,
    blocked_dirty: bool,
    blocked_error: Option<String>,
    blocked_picker: Option<blocked::Picker>,
    blocked_empty_since: Option<std::time::Instant>,
    ttl: Option<i32>,
    ttl_pending: bool,
    ttl_error: Option<String>,
    ttl_edit: Option<i32>,
    history: Option<i32>,
    history_pending: bool,
    history_error: Option<String>,
    timer: timer::State,
    pub(crate) top:Option<bool>,
    top_pending:bool,
    top_error:Option<String>,
    payment:Option<Payment>,
    files:Option<extensions::Draft>,
}

impl Overview {
    pub(crate) fn prepare_blocked_for_menu(app:&mut RAyugramApp) {
        let state = &app.privacy_overview;
        if state.blocked.is_none() && !state.blocked_pending && state.blocked_error.is_none()
            && app.worker.is_some() && app.account.id > 0 {
            Self::activate(app,SettingsPage::Blocked);
        }
    }

    pub(crate) fn load_blocked_for_filters(app: &mut RAyugramApp) {
        if !app.ayu.filters_enabled || !app.ayu.hide_from_blocked
            || app.privacy_overview.blocked_pending || app.worker.is_none()
            || app.account.id <= 0
        {
            return;
        }
        let mut overview = std::mem::take(&mut app.privacy_overview);
        overview.request(app, OverviewAction::Blocked, None);
        app.privacy_overview = overview;
    }

    pub(crate) fn leave(&mut self){
        self.standalone_timer = false;
        self.security.leave();
        self.timer.leave();
        self.ttl_edit = None;
        self.blocked_picker=None;
        self.blocked_empty_since=None;
        self.files=None;
        if !self.payment.as_ref().is_some_and(|p|p.pending){self.payment=None;}
        self.top_error=None;
    }

    pub(crate) fn invalidate_blocked(&mut self) {
        self.blocked_dirty=self.blocked_pending;
        self.blocked=None;
        self.blocked_error=None;
    }

    pub(crate) fn blocked_changed(app:&mut RAyugramApp,target:i64,blocked:bool){
        if target==0{return;}
        app.ayu_filters.update_blocked(target,blocked);
        super::peer_info::blocked_updated(app,target,blocked);
        let state=&mut app.privacy_overview;
        if state.blocked_pending {
            // A snapshot that was already in flight may predate this push.
            // Coalesce concurrent pushes into a single read once it completes.
            state.blocked_dirty=true;
            return;
        }
        if let Some(rows)=&mut state.blocked{
            if !blocked{rows.retain(|row|row.id!=target); return;}
            if rows.iter().any(|row|row.id==target){return;}
        }
        state.invalidate_blocked();
        if app.show_settings && matches!(app.settings_page,SettingsPage::Blocked|SettingsPage::Privacy) && app.worker.is_some() {
            Self::activate(app,SettingsPage::Blocked);
        }
    }

    pub(crate) fn refresh_stale_list(app:&mut RAyugramApp)->bool{
        if !std::mem::take(&mut app.privacy_overview.blocked_dirty){return false;}
        app.privacy_overview.blocked_pending=false;
        Self::activate(app,SettingsPage::Blocked);
        true
    }

    // The profile, search result, deep link and the privacy row all enter
    // these pages through the same read-only refresh.
    pub(crate) fn activate(app: &mut RAyugramApp, page: SettingsPage) {
        let mut state = std::mem::take(&mut app.privacy_overview);
        match page {
            SettingsPage::HistoryTtl if !state.history_pending =>
                state.request(app, OverviewAction::HistoryTtl(None), None),
            SettingsPage::Blocked if !state.blocked_pending =>
                state.request(app, OverviewAction::Blocked, None),
            _ => {}
        }
        app.privacy_overview = state;
    }

    pub(super) fn open_cloud_password(app:&mut RAyugramApp){
        app.open_settings(SettingsPage::Privacy);
        let mut overview=std::mem::take(&mut app.privacy_overview);
        overview.security.open_cloud_password(app);
        app.privacy_overview=overview;
    }

    pub(super) fn open_keys_from_search(&mut self) {
        self.security.open_keys_from_search();
    }

    pub fn title(&self) -> Option<&'static str> {
        self.security.title()
    }

    pub fn back(&mut self) -> bool {
        if self.ttl_edit.take().is_some() || self.files.take().is_some() || self.timer.back() || self.security.back(){return true;}
        self.blocked_picker.take().is_some()
    }

    pub fn apply(&mut self, action: OverviewAction, result: Result<OverviewValues, String>) {
        match action {
            OverviewAction::ClearPayments{..}=>{
                if let Err(error)=result{
                    if let Some(p)=&mut self.payment {p.pending=false;p.error=Some(error);}
                }else{self.payment=None;}
                return;
            }
            OverviewAction::TopContacts(_)=>self.top_pending=false,
            OverviewAction::AccountTtl(_) => self.ttl_pending = false,
            OverviewAction::DialogTtl{..} | OverviewAction::RemoveTop(_) | OverviewAction::RemoveTopApp(_) => return,
            OverviewAction::HistoryTtl(_) => self.history_pending = false,
            _ => self.blocked_pending = false,
        }
        match result {
            Ok(OverviewValues::AccountTtl(days)) => self.ttl = Some(days),
            Ok(OverviewValues::HistoryTtl(period)) => {
                if let OverviewAction::HistoryTtl(Some(chosen))=action {
                    self.timer.saved(chosen,period);
                }
                self.history = Some(period);
            }
            Ok(OverviewValues::DialogTtlUpdated | OverviewValues::TopRemoved(_))=>(),
            Ok(OverviewValues::Blocked(peers)) => self.blocked = Some(peers),
            Ok(OverviewValues::TopContacts(enabled))=>self.top=Some(enabled),
            Ok(OverviewValues::PaymentsCleared)=>(),
            Err(error) => match action {
                OverviewAction::TopContacts(_)=>self.top_error=Some(error),
                OverviewAction::AccountTtl(_) => self.ttl_error = Some(error),
                OverviewAction::HistoryTtl(_) => self.history_error = Some(error),
                _ => self.blocked_error = Some(error),
            },
        }
    }

    fn request(
        &mut self,
        app: &RAyugramApp,
        action: OverviewAction,
        peer: Option<grammers_session::types::PeerRef>,
    ) {
        match action {
            OverviewAction::ClearPayments{..}=>{
                if let Some(p)=&mut self.payment{p.pending=true;p.error=None;}
            }
            OverviewAction::TopContacts(_)=>{self.top_pending=true;self.top_error=None;}
            OverviewAction::AccountTtl(_) => {
                self.ttl_pending = true;
                self.ttl_error = None;
            }
            OverviewAction::DialogTtl{..} | OverviewAction::RemoveTop(_) | OverviewAction::RemoveTopApp(_) => {}
            OverviewAction::HistoryTtl(_) => {
                self.history_pending = true;
                self.history_error = None;
            }
            _ => {
                self.blocked_pending = true;
                self.blocked_error = None;
            }
        }
        app.send(Command::PrivacyOverview {
            account: app.account.id,
            generation: app.auth_generation,
            action,
            peer,
        });
    }
}

pub(crate) fn dialog_timer_result(app:&mut RAyugramApp, target:i64, period:i32, result:Result<OverviewValues,String>) {
    timer::receive(app,target,period,result);
}

fn account_ttl(ui: &mut egui::Ui, app: &RAyugramApp, state: &mut Overview) {
    subsection_title(ui, "Удаление аккаунта");
    let ttl = state.ttl.map(ttl_label);
    if no_icon_settings_row(
        ui,
        "При неактивности...",
        ttl.as_deref(),
        ttl.is_some() && !state.ttl_pending,
    )
    .clicked()
    {
        state.ttl_edit = state.ttl.map(closest_ttl);
    }
    let mut retry = false;
    if let Some(error) = &state.ttl_error {
        divider_text(ui, error);
        retry = no_icon_settings_row(ui, "Повторить загрузку", None, true).clicked();
    }
    if retry || (state.ttl.is_none() && state.ttl_error.is_none() && !state.ttl_pending) {
        state.request(app, OverviewAction::AccountTtl(None), None);
    }
}

fn closest_ttl(days: i32) -> i32 {
    ACCOUNT_TTL_DAYS.into_iter().min_by_key(|d| d.abs_diff(days)).unwrap()
}

// SelfDestructionBox::DaysLabel is also used for sessions. The server may
// report 730 for two years even though the selectable option sends 720.
pub(super) fn ttl_label(days: i32) -> String {
    use super::chats::plural_ru;
    if days <= 0 {
        return String::new();
    }
    let (n, unit) = if days > 25 {
        let months = (days / 30).max(1);
        (months, plural_ru(months, "месяц", "месяца", "месяцев"))
    } else {
        let weeks = (days / 7).max(1);
        (weeks, plural_ru(weeks, "неделя", "недели", "недель"))
    };
    format!("{n} {unit}")
}

fn ttl_dialog(root: &egui::Ui, current: i32, draft: &mut Option<i32>) -> Option<i32> {
    use super::calls::join;
    use egui::{Sense, Vec2, vec2};
    let mut days = (*draft)?;
    let modal = join::dialog(root, "privacy-account-ttl").show(root.ctx(), |ui| {
        let width = 320.0f32.min(root.max_rect().width() - 20.).max(1.);
        ui.set_width(width);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let (header, _) = ui.allocate_exact_size(vec2(width, 48.), Sense::hover());
        join::heading(ui, header, "Автоудаление аккаунта");
        let message = "Если за это время Вы ни разу не заглянете в Telegram, аккаунт будет удалён вместе со всеми группами, сообщениями и контактами.";
        let mut job = egui::text::LayoutJob::simple(message.into(), egui::FontId::proportional(14.),
            super::theme::color("windowFg"), (width - 48.).max(1.));
        job.sections[0].format.line_height = Some(22.);
        let galley = ui.painter().layout_job(job);
        let (desc, _) = ui.allocate_exact_size(vec2(width, galley.size().y + 10.), Sense::hover());
        ui.painter().galley(desc.min + vec2(24., 0.), galley, super::theme::color("windowFg"));
        for value in ACCOUNT_TTL_DAYS {
            if editor::radio(ui, &ttl_label(value), value == days, 42.) {
                days = value;
            }
        }
        let (footer, _) = ui.allocate_exact_size(vec2(width, 52.), Sense::hover());
        join::footer(ui, footer, "Сохранить", true)
    });
    let (save, cancel) = modal.inner;
    if save || cancel || modal.should_close() {
        *draft = None;
    } else {
        *draft = Some(days);
    }
    (save && days != closest_ttl(current)).then_some(days)
}

#[test]
fn account_ttl_dialog_is_centered_and_applies_only_an_explicit_change() {
    use egui::{Event, Modifiers, PointerButton, Rect, pos2, vec2};
    for (change,ok,expected) in [(true,true,Some(90)), (true,false,None), (false,true,None)] {
        let ctx=egui::Context::default();
        let _app=RAyugramApp::isolated(&ctx);
        let mut draft=Some(closest_ttl(730));
        let mut frame=|events|{
            let mut result=None;
            let mut output=ctx.run_ui(egui::RawInput{
                screen_rect:Some(Rect::from_min_size(pos2(0.,24.),vec2(960.,1024.))),events,..Default::default()
            }, |root| {result=ttl_dialog(root,730,&mut draft);});
            output.textures_delta.clear();
            let rows=output.shapes.into_iter().filter_map(|s|if let egui::Shape::Text(t)=s.shape{
                Some((t.galley.job.text.clone(),t.pos+t.galley.rect.center().to_vec2()))
            }else{None}).collect::<Vec<_>>();
            (result,rows,draft)
        };
        frame(vec![]);
        let (_,rows,_)=frame(vec![]);
        let point=|s:&str|rows.iter().find(|(name,_)|name==s).unwrap_or_else(||panic!("{s} absent {rows:?}")).1;
        for (n,y) in [("1 месяц",477.),("24 месяца",687.),("Сохранить",733.)] {
            let p=point(n);
            assert!((p.y-y).abs()<=3.,"{n} at {p:?}, {rows:?}");
        }
        let mut click=|pos,button|{
            let input=|pressed|vec![Event::PointerMoved(pos),Event::PointerButton{pos,button,pressed,modifiers:Modifiers::NONE}];
            assert_eq!(frame(input(true)).0,None);
            frame(input(false))
        };
        assert_eq!(click(point("3 месяца"),PointerButton::Secondary).2,Some(720));
        if change {assert_eq!(click(point("3 месяца"),PointerButton::Primary).2,Some(90));}
        let (result,_,selection)=click(point(if ok{"Сохранить"}else{"Отмена"}),PointerButton::Primary);
        assert_eq!(result,expected);
        assert_eq!(selection,None);
    }
}

#[test]
fn account_ttl_uses_month_labels_even_for_server_years() {
    assert_eq!(ttl_label(730), "24 месяца");
    assert_eq!(ttl_label(548), "18 месяцев");
    assert_eq!(ttl_label(90), "3 месяца");
    assert_eq!(ttl_label(30), "1 месяц");
    assert_eq!(ttl_label(7), "1 неделя");
    assert_eq!(ttl_label(0), "");
    assert_eq!(closest_ttl(730), 720);
    assert_eq!(closest_ttl(60), 30);
}

pub(super) fn prefetch(app:&mut RAyugramApp){
    if app.worker.is_none()||app.account.id<=0||app.ayu.streamer_mode{return;}
    if app.archive_preferences.settings.is_none() && app.archive_preferences.pending.is_none() && app.archive_preferences.error.is_none(){
        super::archive_preferences::request(app,None);
    }
    let mut security=std::mem::take(&mut app.privacy_overview.security);
    security.read_summary(app,false);
    app.privacy_overview.security=security;
}

pub(super) fn pinned_blocked(ui:&mut egui::Ui,app:&mut RAyugramApp)->f32 {
    let top=ui.cursor().top();
    let mut state=std::mem::take(&mut app.privacy_overview);
    blocked::pinned(ui,app,&mut state);
    app.privacy_overview=state;
    ui.cursor().top()-top
}

mod photo;
pub(super) mod editor;
mod exceptions;
pub(super) use exceptions::category_icon;
pub use editor::State;
pub(super) mod messages;

struct Payment{
    shipping:bool, credentials:bool, confirmation:bool, pending:bool, error:Option<String>
}
impl Payment{
    fn new()->Self{Self{shipping:true,credentials:true,confirmation:false,pending:false,error:None}}
    fn next(&mut self)->Option<OverviewAction>{
        if self.pending || !std::mem::replace(&mut self.confirmation,true){return None;}
        Some(OverviewAction::ClearPayments{shipping:self.shipping,credentials:self.credentials})
    }
}

fn payment_box(root:&egui::Ui,app:&mut RAyugramApp){
    use crate::ui::{calls::join,controls,channel_settings::{footer_button_style,modal_footer_button},theme::color};
    use egui::{vec2,Rect,Vec2,Sense};
    let mut state=std::mem::take(&mut app.privacy_overview);
    let p=state.payment.as_mut().unwrap();
    let mut next=false;
    let mut cancel=false;
    let modal=join::dialog(root,"privacy-payment").show(root.ctx(),|ui|{
        let height=if p.confirmation{256.}else{238.};
        let (r,_)=ui.allocate_exact_size(vec2(320.,height+if p.error.is_some(){54.}else{0.}),Sense::hover());
        join::heading(ui,r,"Очистить платёжные данные");
        let message=if p.confirmation{
            "Удалить данные о доставке и запросить удаление сохранённых кредитных карт у платёжных провайдеров? Обратите внимание, что сам Telegram не хранит информацию о Ваших кредитных картах."
        }else{"Вы точно хотите удалить данные о платежах и доставке?"};
        join::wrap(ui,r.min+vec2(24.,48.),message,14.,272.,22.);
        if !p.confirmation{
            for (y,label,value) in [(116.,"Информация о доставке",&mut p.shipping),(162.,"Платёжная информация",&mut p.credentials)]{
                let rect=Rect::from_min_size(r.min+vec2(24.,y),vec2(272.,22.));
                let hit=ui.interact(rect,ui.scope_id().with(label),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                if hit.clicked(){*value=!*value;}
                controls::check_with_id(ui,hit.id,Rect::from_min_size(rect.min,Vec2::splat(22.)),*value,hit.hovered());
                ui.painter().text(rect.left_center()+vec2(34.,0.),egui::Align2::LEFT_CENTER,label,egui::FontId::proportional(14.),color("windowFg"));
            }
        }
        if let Some(error)=&p.error{join::wrap(ui,r.left_bottom()+vec2(24.,-102.),error,13.,272.,18.);}
        let bar=Rect::from_min_max(r.left_bottom()-vec2(0.,54.),r.max);
        let (clicked,left)=footer_button_style(ui,bar,r.right()-10.,"Очистить",!p.pending,true);
        next=clicked;
        cancel=modal_footer_button(ui,bar,left-6.,"Отмена",!p.pending).0;
    });
    if !p.pending && (cancel||modal.should_close()){state.payment=None;}
    else if next && let Some(action)=p.next(){state.request(app,action,None);}
    app.privacy_overview=state;
}

#[test]
fn clear_payment_requires_second_explicit_click_and_preserves_checkbox_selection(){
    let mut box_=Payment::new();
    box_.shipping=false;
    assert!(box_.next().is_none());
    assert!(matches!(box_.next(),Some(OverviewAction::ClearPayments{shipping:false, credentials:true})));
    box_.pending=true;
    assert!(box_.next().is_none());
}

pub(super) fn overlay(root:&egui::Ui,app:&mut RAyugramApp){
    if app.settings_page == SettingsPage::Blocked {
        blocked::overlay(root,app);
        return;
    }
    if app.settings_page == SettingsPage::HistoryTtl {
        timer::overlay(root,app);
        return;
    }
    if app.privacy_overview.ttl_edit.is_some() {
        let mut state = std::mem::take(&mut app.privacy_overview);
        if let Some(current) = state.ttl {
            if let Some(days) = ttl_dialog(root, current, &mut state.ttl_edit) {
                state.request(app, OverviewAction::AccountTtl(Some(days)), None);
            }
        } else {
            state.ttl_edit = None;
        }
        app.privacy_overview = state;
        return;
    }
    let mut security=std::mem::take(&mut app.privacy_overview.security);
    let shown=security.overlay(root,app);
    app.privacy_overview.security=security;
    if shown {return;}
    if app.privacy_overview.files.is_some(){
        extensions::dialog(root,app);
    }else if app.privacy_overview.payment.is_some(){
        payment_box(root,app);
    }else{editor::overlay(root,app);}
}

pub fn show(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    if matches!(app.settings_page, SettingsPage::HistoryTtl | SettingsPage::Blocked) {
        let mut overview = std::mem::take(&mut app.privacy_overview);
        if app.settings_page == SettingsPage::HistoryTtl {
            timer::page(ui, app, &mut overview);
        } else {
            blocked::page(ui, app, &mut overview);
        }
        app.privacy_overview = overview;
        return;
    }
    let mut enter = None;
    let mut state = std::mem::take(&mut app.privacy);
    state.refresh(app,Key::ALL);
    if app.archive_preferences.settings.is_none() && app.archive_preferences.pending.is_none() && app.archive_preferences.error.is_none(){
        super::archive_preferences::request(app,None);
    }
    {
        let mut overview = std::mem::take(&mut app.privacy_overview);
        overview.security.update(app);
        if overview.security.content(ui,app) {
            app.privacy_overview=overview;
            app.privacy=state;
            return;
        }
        ui.add_space(13.);
        subsection_title(ui, "Безопасность");
        overview.security.cloud_row(ui,app);
        let history = overview.history.map(timer::label);
        if settings_row(
            ui,
            &app.assets,
            MenuIcon::TimedDelete,
            "Автоудаление сообщений",
            history.as_deref(),
            true,
        )
        .clicked()
        {
            enter = Some(SettingsPage::HistoryTtl);
        }
        if overview.history.is_none()
            && overview.history_error.is_none()
            && !overview.history_pending
        {
            overview.request(app, OverviewAction::HistoryTtl(None), None);
        }
        overview.security.rows(ui,app);
        let blocked_count = overview.blocked.as_ref().map(|peers| {
            if peers.is_empty() {
                "Нет".to_owned()
            } else {
                peers.len().to_string()
            }
        });
        if source_settings_row(
            ui,
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/block@2x.png"
            ),
            "Заблокированные пользователи",
            blocked_count.as_deref(),
            true,
        )
        .clicked()
        {
            enter = Some(SettingsPage::Blocked);
        }
        if overview.blocked.is_none()
            && overview.blocked_error.is_none()
            && !overview.blocked_pending
        {
            overview.request(app, OverviewAction::Blocked, None);
        }
        super::settings_devices::privacy_rows(ui,app);
        ui.add_space(6.);
        divider_text(ui,"Управление сеансами на всех подключённых устройствах.");
        ui.add_space(13.);
        subsection_title(ui, "Конфиденциальность");
        for key in Key::ALL {
            let value=state.summary(key);
            let row=no_icon_settings_row(ui,key.title(),value.as_deref(),true);
            if key==Key::Voice {
                let label=ui.painter().layout_no_wrap(key.title().into(),egui::FontId::proportional(14.),crate::ui::theme::color("windowFg"));
                let pos=row.rect.left_center()+egui::vec2(38.+label.size().x,0.);
                if pos.x<row.rect.right()-72.{
                    crate::ui::settings_store::premium_star(ui,egui::Rect::from_center_size(pos,egui::Vec2::splat(15.)),false);
                }
            }
            if row.clicked(){state.open(key);}
            if key==Key::Voice{
                let value=app.archive_preferences.settings.as_ref().map(|s|messages::label(s.messages));
                if no_icon_settings_row(ui,"Сообщения",value.as_deref(),true).clicked(){
                    state.open_messages();
                }
            }
        }
        ui.add_space(12.);
        crate::ui::appearance::divider_bar(ui);
        let prefs=&app.archive_preferences;
        if prefs.enabled_for_unknown || prefs.settings.as_ref().is_some_and(|s|s.unknown_senders) {
            ui.add_space(6.);
            subsection_title(ui,"Новые чаты с незнакомцами");
            let mut unknown=prefs.settings.as_ref().is_some_and(|s|s.unknown_senders);
            if toggle_row(ui,"В архив и без уведомлений",&mut unknown,prefs.pending.is_none()){
                super::archive_preferences::request(app,Some(crate::telegram::archive_preferences::Change::UnknownSenders(unknown)));
            }
            ui.add_space(6.);
            divider_text(ui,"Автоматически отключать уведомления о новых чатах, группах и каналах от неконтактов и помещать их в архив.");
        }
        if let Some(error)=&app.archive_preferences.error{
            divider_text(ui,error);
            if no_icon_settings_row(ui,"Повторить",None,true).clicked(){super::archive_preferences::request(app,None);}
        }
        ui.add_space(6.);
        subsection_title(ui,"Боты и сайты");
        if no_icon_settings_row(ui,"Удалить данные о платежах и доставке",None,true).clicked(){
            overview.payment=Some(Payment::new());
        }
        section_divider(ui);
        extensions::section(ui,&app.settings.downloads,&mut overview.files);
        if overview.top.is_none() && !overview.top_pending && overview.top_error.is_none(){
            overview.request(app,OverviewAction::TopContacts(None),None);
        }
        subsection_title(ui,"Частые контакты");
        let mut top=overview.top.unwrap_or_else(||!app.top_peers.is_empty());
        if toggle_row(ui,"Подсказка людей при поиске",&mut top,overview.top.is_some()&&!overview.top_pending){
            overview.request(app,OverviewAction::TopContacts(Some(top)),None);
        }
        ui.add_space(6.);
        divider_text(ui,"Показывать пользователей, которым Вы часто пишете, вверху в разделе поиска.");
        if let Some(error)=&overview.top_error{
            divider_text(ui,error);
            if no_icon_settings_row(ui,"Повторить",None,true).clicked(){
                overview.request(app,OverviewAction::TopContacts(None),None);
            }
        }
        ui.add_space(6.);
        account_ttl(ui, app, &mut overview);
        ui.add_space(6.);
        app.privacy_overview = overview;
    }
    app.privacy = state;
    if let Some(page) = enter {
        app.open_settings(page);
    }
}
