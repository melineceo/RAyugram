use super::*;
use crate::ui::{
    assets,
    channel_tools::{self, resource},
    chats, history_menu,
};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    View,
    Name,
    Revoke,
}

pub(super) struct Details {
    invite: Invite,
    name: String,
    selected: Vec<i64>,
    mode: Mode,
    focus: bool,
    from_menu: bool,
}

fn sharable(app: &RAyugramApp, id: i64) -> bool {
    id < 0 && channel_tools::menu_rights(app, id).is_some_and(|rights| rights.share_in_folder)
}

fn link_name(i: &Invite) -> &str {
    if i.title.is_empty() {
        i.url.trim_start_matches("https://")
    } else {
        &i.title
    }
}

pub(super) fn section(ui: &mut egui::Ui, app: &mut RAyugramApp, ed: &mut Editor, d: &FolderEdit) {
    let any = !ed.links.is_empty();
    super::section(
        ui,
        if any {
            "Пригласительные ссылки"
        } else {
            "Поделиться папкой"
        },
    );
    let create = if any {
        "Создать ссылку"
    } else {
        "Создать ссылку-приглашение"
    };
    if activate(ui, create, i8::from(any)) && editor::valid(d, ed) {
        if d.rules != Default::default() || !d.ids(Membership::Exclude).is_empty() {
            ed.error =
                Some("Нельзя поделиться папкой, в которой есть типы чатов или исключения.".into());
        } else {
            let ids = d
                .ids(Membership::Include)
                .into_iter()
                .filter(|id| sharable(app, *id))
                .collect::<Vec<_>>();
            if ids.is_empty() {
                ed.link = Some(Details::new(Invite {
                    title: String::new(),
                    url: String::new(),
                    ids,
                }));
            } else {
                ed.submit(app, FolderRequest::Export(d.clone(), ids));
            }
        }
    }
    ui.add_space(6.);
    if !any {
        about(
            ui,
            "Вы можете поделиться некоторыми группами и каналами из этой папки.",
        );
        return;
    }
    for link in &ed.links {
        let (r, hit) = row(ui, 56., Sense::click());
        if !ui.is_rect_visible(r) {
            continue;
        }
        shade(ui, r, &hit);
        let c = r.left_center() + vec2(37., 0.);
        ui.painter().circle_filled(c, 21., color("windowBgActive"));
        let image = assets::load_adaptive_mask(ui.ctx(), "folder-link", resource!("menu/link"));
        paint_icon(
            ui.painter(),
            &image,
            Rect::from_center_size(c, Vec2::splat(24.)),
            Color32::WHITE,
        );
        paint_left_elided(
            ui,
            r.translate(vec2(0., -10.)),
            link_name(link),
            semibold(13.),
            color("windowFg"),
            r.left() + 74.,
            r.right() - 32.,
        );
        let n = link.ids.len();
        let word = match (n % 100, n % 10) {
            (11..=14, _) => "чатов",
            (_, 1) => "чат",
            (_, 2..=4) => "чата",
            _ => "чатов",
        };
        ui.painter().text(
            r.left_center() + vec2(74., 10.),
            Align2::LEFT_CENTER,
            format!("{n} {word}"),
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
        if hit.clicked() {
            ed.link = Some(Details::new(link.clone()));
        }
        if let Some(mode) = context(app, link, &hit, false) {
            let mut next = Details::new(link.clone());
            next.mode = mode;
            next.from_menu = true;
            ed.link = Some(next);
        }
    }
}

fn context(app: &mut RAyugramApp, link: &Invite, r: &egui::Response, more: bool) -> Option<Mode> {
    let mut selected = None;
    let popup = if more {
        egui::Popup::menu(r)
    } else {
        egui::Popup::context_menu(r)
    };
    popup
        .style(history_menu::menu_style)
        .frame(history_menu::history_popup_frame().inner_margin(egui::Margin::symmetric(0, 6)))
        .show(|ui| {
            ui.set_width(224.);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let share = assets::load_adaptive_mask(ui.ctx(), "menu/share", resource!("menu/share"));
            let qr =
                assets::load_adaptive_mask(ui.ctx(), "menu/qr_code", resource!("menu/qr_code"));
            let copy = app.assets.menu[&MenuIcon::Copy].clone();
            let edit = app.assets.menu[&MenuIcon::Edit].clone();
            let del = app.assets.menu[&MenuIcon::Delete].clone();
            for (n, (label, icon)) in [
                ("Копировать ссылку", &copy),
                ("Поделиться", &share),
                ("Получить QR-код", &qr),
                ("Задать название", &edit),
                ("Удалить ссылку", &del),
            ]
            .into_iter()
            .enumerate()
            {
                let row = chats::menu_row(
                    ui,
                    Some(icon),
                    label,
                    color(if n == 4 {
                        "attentionButtonFg"
                    } else {
                        "windowFg"
                    }),
                );
                if row.clicked() || row.secondary_clicked() {
                    match n {
                        0 => ui.ctx().copy_text(link.url.clone()),
                        1 => crate::ui::forwarding::share_link(app, link.url.clone()),
                        2 => {
                            crate::ui::peer_qr::folder_invite(app, &link.url);
                        }
                        3 => selected = Some(Mode::Name),
                        _ => selected = Some(Mode::Revoke),
                    }
                    ui.close();
                    break;
                }
            }
        });
    selected
}

impl Details {
    pub(super) fn new(invite: Invite) -> Self {
        Self {
            selected: invite.ids.clone(),
            name: invite.title.clone(),
            invite,
            mode: Mode::View,
            focus: true,
            from_menu: false,
        }
    }
    pub(super) fn revoking(&self) -> bool {
        self.mode == Mode::Revoke
    }
    fn changed(&self) -> bool {
        self.selected.len() != self.invite.ids.len()
            || self.selected.iter().any(|id| !self.invite.ids.contains(id))
    }
    pub(super) fn dismissible(&self) -> bool {
        self.mode != Mode::View || !self.changed()
    }
    pub(super) fn valid(&self) -> bool {
        match self.mode {
            Mode::Name => self.name.chars().count() <= 32,
            Mode::View => !self.changed() || !self.selected.is_empty(),
            Mode::Revoke => true,
        }
    }
    pub(super) fn height(&self) -> f32 {
        match self.mode {
            Mode::View => 630.,
            Mode::Name => 174.,
            Mode::Revoke => 192.,
        }
    }
    pub(super) fn back(&mut self) -> bool {
        if self.mode == Mode::View || self.from_menu {
            return false;
        }
        self.mode = Mode::View;
        self.name = self.invite.title.clone();
        true
    }
    pub(super) fn caption(&self) -> (&str, &'static str) {
        match self.mode {
            Mode::Name => ("Название ссылки", "Сохранить"),
            Mode::Revoke => ("Удалить ссылку", "Удалить"),
            Mode::View => (
                if self.invite.title.is_empty() {
                    "Пригласительная ссылка"
                } else {
                    &self.invite.title
                },
                if self.changed() {
                    "Сохранить"
                } else {
                    "Готово"
                },
            ),
        }
    }

    pub(super) fn save(&self, d: &FolderEdit) -> Option<FolderRequest> {
        let folder = d.original.as_ref()?;
        match self.mode {
            Mode::View if self.changed() => Some(FolderRequest::Edit(
                folder.clone(),
                self.invite.clone(),
                None,
                Some(self.selected.clone()),
            )),
            Mode::Name => Some(FolderRequest::Edit(
                folder.clone(),
                self.invite.clone(),
                Some(self.name.trim().into()),
                None,
            )),
            Mode::Revoke => Some(FolderRequest::Revoke(folder.id, self.invite.clone())),
            _ => None,
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, app: &mut RAyugramApp, d: &FolderEdit) {
        if self.mode == Mode::Revoke {
            ui.add_space(10.);
            about(
                ui,
                "Удалить эту пригласительную ссылку? По ней больше нельзя будет добавить папку.",
            );
            return;
        }
        if self.mode == Mode::Name {
            let field = row(ui, 60., Sense::hover()).0.shrink2(vec2(22., 10.));
            let input = ui.put(
                field,
                egui::TextEdit::singleline(&mut self.name)
                    .hint_text("Название ссылки")
                    .char_limit(32)
                    .desired_width(f32::INFINITY)
                    .frame(egui::Frame::NONE)
                    .font(FontId::proportional(14.)),
            );
            if std::mem::take(&mut self.focus) {
                input.request_focus();
            }
            ui.painter().line_segment(
                [field.left_bottom(), field.right_bottom()],
                Stroke::new(2., color("windowActiveTextFg")),
            );
            return;
        }
        let mut ids = self.invite.ids.clone();
        for id in d.ids(Membership::Include) {
            if !ids.contains(&id) {
                ids.push(id)
            }
        }
        let can = |app: &RAyugramApp, id| self.invite.ids.contains(&id) || sharable(app, id);
        let out=egui::ScrollArea::vertical().auto_shrink([false,false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui,|ui|{
                if self.invite.url.is_empty(){
                    about(ui,"В этой папке нет чатов, которыми можно поделиться. Добавьте публичные группы или каналы либо чаты, в которые Вы можете приглашать участников.");
                }else{
                    about(ui,"По этой ссылке можно добавить папку и вступить в выбранные чаты.");
                    super::section(ui,"Ссылка");
                    let field=row(ui,44.,Sense::hover()).0.shrink2(vec2(22.,2.));
                    ui.painter().rect_filled(field,6.,color("boxDividerBg"));
                    paint_left_elided(ui,field,self.invite.url.trim_start_matches("https://"),FontId::proportional(14.),
                        color("windowFg"),field.left()+12.,field.right()-40.);
                    let more=ui.interact(Rect::from_center_size(field.right_center()-vec2(20.,0.),Vec2::splat(36.)),ui.scope_id().with("more"),Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    for dy in [-5.,0.,5.]{ui.painter().circle_filled(more.rect.center()+vec2(0.,dy),1.7,color("windowSubTextFg"));}
                    if let Some(mode)=context(app,&self.invite,&more,true){self.mode=mode;self.focus=true;}
                    let buttons=row(ui,64.,Sense::hover()).0.shrink2(vec2(22.,12.));
                    for (i,label) in ["Копировать","Поделиться"].into_iter().enumerate(){
                        let width=(buttons.width()-8.)/2.;
                        let r=Rect::from_min_size(buttons.min+vec2(i as f32*(width+8.),0.),vec2(width,buttons.height()));
                        let hit=ui.interact(r,ui.scope_id().with(label),Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                        ui.painter().rect_filled(r,6.,color(if hit.hovered(){"activeButtonBgOver"}else{"activeButtonBg"}));
                        ui.painter().text(r.center(),Align2::CENTER_CENTER,label,semibold(14.),color("activeButtonFg"));
                        if hit.clicked(){if i==0{ui.ctx().copy_text(self.invite.url.clone())}else{crate::ui::forwarding::share_link(app,self.invite.url.clone())}}
                    }
                    divide(ui);
                }
                let header=super::section(ui,&format!("Чаты ({})",self.selected.len()));
                if !self.invite.url.is_empty(){
                    let all=ids.iter().filter(|&&id|can(app,id)).all(|id|self.selected.contains(id));
                    let rect=ui.painter().text(header.right_center()-vec2(22.,0.),Align2::RIGHT_CENTER,if all{"Снять выделение"}else{"Выбрать все"},FontId::proportional(13.),color("windowActiveTextFg"));
                    if ui.interact(rect,ui.scope_id().with("all"),Sense::click()).on_hover_cursor(CursorIcon::PointingHand).clicked(){
                        self.selected=if all{Vec::new()}else{ids.iter().copied().filter(|&id|can(app,id)).collect()};
                    }
                }
                for id in ids{
                    let allowed=can(app,id) && !self.invite.url.is_empty();
                    let (r,b)=row(ui,56.,if allowed{Sense::click()}else{Sense::hover()});
                    if !ui.is_rect_visible(r){continue}
                    if allowed{shade(ui,r,&b);}
                    let on=self.selected.contains(&id);
                    let c=r.left_center()+vec2(37.,0.);
                    let name=title(app,id);
                    avatar(ui,app,id,&name,c,if on{34.}else{42.});
                    if on{picker::checked(ui,c,42.);}
                    paint_left_elided(ui,r.translate(vec2(0.,if allowed{0.}else{-10.})),&name,semibold(13.),color(if on{"windowActiveTextFg"}else{"windowFg"}),r.left()+74.,r.right()-22.);
                    if !allowed {
                        let status=if id>0{"Личный чат"}else{"Нет прав для приглашения"};
                        paint_left_elided(ui,r.translate(vec2(0.,10.)),status,FontId::proportional(13.),color("windowSubTextFg"),r.left()+74.,r.right()-18.);
                    }
                    if allowed && b.clicked(){
                        if on{self.selected.retain(|i|*i!=id);}else{self.selected.push(id);}
                    }
                }
            });
        scroll::overlay(ui, &out, scroll::Kind::Dialogs);
    }
}
