//! Shared name decorations for Settings::Cover and Window::MainMenu.
//! The Telegram status and the AyuGram badge are independent click targets.
use super::{
    assets::{load_adaptive_mask, load_topic_art},
    calls::join,
    paint_icon, power,
    theme::{color, semibold},
    window::body_rect,
};
use crate::{
    app::RAyugramApp as App,
    ayu::badges::{self, Badge, Support},
};
use eframe::egui::{self, Align2, Color32, FontId, Id, Pos2, Rect, Sense, Vec2, vec2};
use std::time::{Duration, Instant};

macro_rules! masks {
    ($name:literal) => {
        [
            include_bytes!(concat!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $name,
                ".png"
            ))
            .as_slice(),
            include_bytes!(concat!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $name,
                "@2x.png"
            ))
            .as_slice(),
            include_bytes!(concat!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $name,
                "@3x.png"
            ))
            .as_slice(),
        ]
    };
}

pub(super) fn current(app: &App) -> Option<Badge> {
    if app.account.id == 0 || app.ayu.streamer_mode {
        return None;
    }
    badges::lookup(app.account.id)
}

pub(super) fn draw(ui: &egui::Ui, app: &App, badge: &Badge, rect: Rect, tint: Color32) {
    if let Some(id) = badge.document() {
        app.emoji_panel.media.paint_inline_preview(
            ui,
            id,
            rect,
            power::effective(ui.ctx()).emoji_status,
            tint,
        );
    } else {
        let texture = if *badge == Badge::Official {
            load_adaptive_mask(ui.ctx(), "ayu-official", masks!("ayu/extera_official"))
        } else {
            load_adaptive_mask(ui.ctx(), "ayu-supporter", masks!("ayu/extera_badge"))
        };
        paint_icon(ui.painter(), &texture, rect, tint);
    }
}

fn message(badge: &Badge, name: &str, resource: bool) -> String {
    match badge {
        Badge::Custom { text, .. } if !text.is_empty() => text.to_string(),
        Badge::Official if resource => format!(
            "{name} является официальным ресурсом exteraGram или AyuGram."
        ),
        Badge::Official
        | Badge::Custom {
            developer: true, ..
        } => format!("{name} входит в команду разработчиков exteraGram."),
        _ => format!(
            "{name} поддержал разработку exteraGram или AyuGram и получил уникальный значок."
        ),
    }
}

#[derive(Clone)]
enum Notice {
    Badge(Instant, Badge, String, bool),
    Support,
}

fn notice_id(app: &App) -> Id {
    Id::unique(("ayu-profile-badge-notice", app.account.id))
}

pub(super) fn paint(ui: &egui::Ui, app: &App, badge: Badge, center: Pos2) {
    paint_named(ui, app, badge, center, &app.account.name, false, color("profileVerifiedCheckBg"));
}

pub(super) fn paint_named(
    ui: &egui::Ui, app: &App, badge: Badge, center: Pos2, name: &str, resource: bool, tint: Color32,
) {
    let rect = Rect::from_center_size(center, Vec2::splat(20.));
    draw(ui, app, &badge, rect, tint);
    let hit = ui
        .interact(
            rect,
            ui.scope_id().with("ayu-profile-badge"),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.clicked() {
        ui.data_mut(|d| d.insert_temp(notice_id(app), Notice::Badge(Instant::now(),badge,name.to_owned(),resource)));
        ui.ctx().request_repaint();
    }
}

pub(super) fn overlay(root: &mut egui::Ui, app: &mut App) {
    let id = notice_id(app);
    let Some(notice) = root.data(|d| d.get_temp::<Notice>(id)) else {
        return;
    };
    let mut next = None;
    if !app.ayu.streamer_mode || matches!(notice, Notice::Support) {
        match notice {
            Notice::Badge(start, badge,name,resource) if start.elapsed() < Duration::from_secs(3) => {
                let can_learn = badge == Badge::Supporter;
                let elapsed = start.elapsed().as_secs_f32();
                let fade = power::interface_duration(root.ctx(), 0.15);
                let alpha = if fade > 0. {
                    (elapsed.min(3. - elapsed) / fade).clamp(0., 1.)
                } else {
                    1.
                };
                if alpha < 1. {
                    root.ctx().request_repaint();
                } else {
                    root.ctx().request_repaint_after(Duration::from_secs_f32(
                        (3. - elapsed - fade).max(0.),
                    ));
                }
                let viewport = body_rect(root);
                let value = message(&badge, &name, resource);
                let extra = if can_learn { 102. } else { 19. };
                let left = 54.;
                let mut job = egui::text::LayoutJob::default();
                job.wrap.max_width = (viewport.width().min(480.) - left - extra).max(40.);
                let normal = egui::TextFormat::simple(FontId::proportional(13.), color("toastFg"));
                let bold = egui::TextFormat::simple(semibold(13.), color("toastFg"));
                if let Some(rest) = value.strip_prefix(&name)
                    && !matches!(&badge, Badge::Custom {text, ..} if !text.is_empty())
                {
                    job.append(&name, 0., bold.clone());
                    let mut rest = rest;
                    for brand in ["exteraGram", "AyuGram"] {
                        if let Some((before, after)) = rest.split_once(brand) {
                            job.append(before, 0., normal.clone());
                            job.append(brand, 0., bold.clone());
                            rest = after;
                        }
                    }
                    job.append(rest, 0., normal);
                } else {
                    job.append(&value, 0., normal);
                }
                let text = super::appearance::balanced_label(root, job, 0.);
                let size = vec2(text.size().x + left + extra, text.size().y.max(18.) + 25.);
                let rect = Rect::from_center_size(viewport.center(), size);
                let mut more = false;
                let mut hide = false;
                egui::Area::new(id.with("toast"))
                    .order(egui::Order::Tooltip)
                    .fixed_pos(rect.min)
                    .default_size(size)
                    .interactable(can_learn)
                    .fade_in(false)
                    .show(root.ctx(), |ui| {
                        let (r, hit) = ui.allocate_exact_size(
                            size,
                            if can_learn {
                                Sense::click()
                            } else {
                                Sense::hover()
                            },
                        );
                        ui.set_opacity(alpha);
                        ui.painter().rect_filled(r, 8., color("toastBg"));
                        draw(
                            ui,
                            app,
                            &badge,
                            Rect::from_center_size(
                                r.left_center() + vec2(27., 0.),
                                Vec2::splat(20.),
                            ),
                            color("toastFg"),
                        );
                        ui.painter()
                            .galley(r.min + vec2(left, 13.), text, color("toastFg"));
                        if can_learn {
                            hide = hit.secondary_clicked();
                            let b = Rect::from_center_size(
                                r.right_center() - vec2(51., 0.),
                                vec2(96., 36.),
                            );
                            let hit = ui
                                .interact(b, id.with("details"), Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            ui.painter().text(
                                b.center(),
                                Align2::CENTER_CENTER,
                                "Подробнее",
                                semibold(13.),
                                color("windowActiveTextFg"),
                            );
                            more = hit.clicked();
                        }
                    });
                if more {
                    next = Some(Notice::Support);
                } else if !hide {
                    return;
                }
            }
            Notice::Support if !support(root, app, &badges::support().unwrap_or_default()) => return,
            _ => {}
        }
    }
    root.data_mut(|d| {
        d.remove::<Notice>(id);
        if let Some(notice) = next {
            d.insert_temp(id, notice);
        }
    });
}

pub(super) fn show_support(app: &App) {
    let ctx = app.context.clone();
    if !app.ayu.streamer_mode { badges::request(move || ctx.request_repaint()); }
    app.context.data_mut(|d| d.insert_temp(notice_id(app), Notice::Support));
    app.context.request_repaint();
}

// ayu/ui/boxes/donate_info_box.cpp. Remote configuration may change
// the four data fields only. Labels, destination and assets remain local.
fn support(root: &egui::Ui, app: &mut App, info: &Support) -> bool {
    let mut open=false;
    let mut close=false;
    let body=body_rect(root);
    let width=429_f32.min(body.width()-12.).max(160.);
    let shown=join::dialog(root,"ayu-badge-support").show(root.ctx(),|ui|{
        ui.spacing_mut().item_spacing=Vec2::ZERO;
        ui.set_width(width);
        let top=ui.cursor().min;
        egui::ScrollArea::vertical().max_height((body.height()-89.).max(80.)).show(ui,|ui|{
            let (header,_)=ui.allocate_exact_size(vec2(width,137.),Sense::hover());
            let logo=load_topic_art(ui.ctx(),"ayu-support-logo",include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/ayu/donates/support_logo.svg"),96);
            paint_icon(ui.painter(),&logo,Rect::from_center_size(header.center_top()+vec2(0.,60.),Vec2::splat(96.)),Color32::WHITE);
            ui.painter().text(header.center_bottom()-vec2(0.,12.),Align2::CENTER_CENTER,"Поддержать разработку",semibold(16.),color("boxTitleFg"));
            let mut intro=egui::text::LayoutJob::simple(
                "Поддерживая проект, вы не только вносите вклад в его развитие, но и получаете уникальный значок.".into(),
                FontId::proportional(13.),color("windowFg"),width-48.);
            intro.sections[0].format.line_height=Some(18.);
            intro.halign=egui::Align::Center;
            let intro=ui.painter().layout_job(intro);
            let (r,_)=ui.allocate_exact_size(vec2(width,intro.size().y+23.),Sense::hover());
            ui.painter().galley(r.center_top(),intro,color("windowFg"));
            let name=format!("@{}",info.username);
            for (i,(title,icon)) in [
                ("Сделать пожертвование",masks!("menu/earn")),
                ("Отправить подтверждение платежа",masks!("menu/image")),
                ("Получить значок",masks!("menu/stars_share")),
            ].into_iter().enumerate(){
                let mut job=egui::text::LayoutJob::default();
                job.wrap.max_width=(width-105.).max(60.);
                let normal=egui::TextFormat{line_height:Some(18.),..egui::TextFormat::simple(FontId::proportional(13.),color("windowSubTextFg"))};
                let mut mark=0;
                if i==0 {
                    job.append(&format!("Переведите сумму в размере \u{24}{} (",info.usd),0.,normal.clone());
                    mark=job.text.chars().count();
                    job.append(&format!("{}, {}₽) на любой из указанных реквизитов проекта. Эти реквизиты можно найти в настройках приложения в разделе Другое.",info.ton,info.rub),13.,normal);
                }else if i==1 {
                    job.append("Отправьте фото подтверждения платежа в личные сообщения ",0.,normal.clone());
                    mark=job.text.chars().count();
                    job.append(&name,0.,egui::TextFormat{font_id:semibold(13.),color:color("windowActiveTextFg"),..normal.clone()});
                    job.append(". Убедитесь, что на фото чётко видны сумма, дата и время перевода.",0.,normal);
                }else{
                    job.append("После проверки платежа вы получите уникальный значок, который будет отображаться в вашем профиле и будет виден другим пользователям.",0.,normal);
                }
                let galley=ui.painter().layout_job(job);
                let h=if i==2{30.}else{36.}+galley.size().y;
                let (r,_)=ui.allocate_exact_size(vec2(width,h),Sense::hover());
                let tex=load_adaptive_mask(ui.ctx(),title,icon);
                paint_icon(ui.painter(),&tex,Rect::from_min_size(r.min+vec2(16.,8.),Vec2::splat(24.)),color("windowBoldFg"));
                ui.painter().text(r.min+vec2(59.,5.),Align2::LEFT_TOP,title,semibold(13.),color("windowBoldFg"));
                let pos=r.min+vec2(59.,24.);
                if i==0 {
                    let amount=galley.pos_from_cursor(egui::text::CCursor::new(mark));
                    let tex=load_topic_art(ui.ctx(),"earn-currency",include_bytes!("../../assets/icons/earn_currency.svg"),13);
                    paint_icon(ui.painter(),&tex,Rect::from_center_size(pos+amount.center().to_vec2()-vec2(6.5,0.),Vec2::splat(13.)),color("windowSubTextFg"));
                }else if i==1 {
                    let mut start=0;
                    for row in &galley.rows{
                        let end=start+row.glyphs.len();
                        let a=start.max(mark);
                        let b=end.min(mark+name.chars().count());
                        if a<b{
                            let x1=row.x_offset(egui::text::CharIndex(a-start))+row.pos.x;
                            let x2=row.x_offset(egui::text::CharIndex(b-start))+row.pos.x;
                            let rect=Rect::from_min_size(pos+vec2(x1,row.pos.y),vec2(x2-x1,row.size.y));
                            let hit=ui.interact(rect,ui.scope_id().with(("username",a)),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                            if hit.hovered(){ui.painter().hline(rect.x_range(),rect.bottom(),egui::Stroke::new(1.,color("windowActiveTextFg")));}
                            super::appearance::copy_link_menu(&hit,&format!("https://t.me/{}",info.username));
                            open|=hit.clicked();
                        }
                        start=end;
                    }
                }
                ui.painter().galley(pos,galley,color("windowSubTextFg"));
            }
        });
        close|=super::settings_privacy::security::form::close_button(ui,Rect::from_min_size(top,vec2(width,48.)));
        let (footer,_)=ui.allocate_exact_size(vec2(width,69.),Sense::hover());
        let b=Rect::from_min_size(footer.min+vec2(22.,5.),vec2(width-44.,42.));
        let hit=ui.interact(b,ui.scope_id().with("done"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let bg=if hit.is_pointer_button_down_on(){"activeButtonBgRipple"}else if hit.hovered(){"activeButtonBgOver"}else{"activeButtonBg"};
        ui.painter().rect_filled(b,4.,color(bg));
        ui.painter().text(b.center(),Align2::CENTER_CENTER,"Закрыть",semibold(14.),color("activeButtonFg"));
        close|=hit.clicked();
    });
    if open {
        app.open_public_username(&info.username);
        app.show_settings = false;
        app.show_menu = false;
    }
    open || close || shown.should_close()
}

#[test]
fn official_badge_explains_a_channel_as_a_resource_and_a_person_as_a_developer() {
    let badge = Badge::Official;
    assert_eq!(message(&badge, "AyuGram", true), "AyuGram является официальным ресурсом exteraGram или AyuGram.");
    assert!(message(&badge, "User", false).contains("команду разработчиков"));
    assert!(message(&Badge::Supporter, "Channel", true).contains("поддержал"));
}
