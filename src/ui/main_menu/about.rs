//! boxes/about_box.cpp and boxes.style. The drawer dismisses itself before this
//! layer opens. In-app links should pop the layer before navigating to a chat.
use super::{ABOUT_ID, LICENSE, SOURCE, palette_color, semibold, version_label};
use crate::{
    app::RAyugramApp,
    ui::{appearance, channel_settings::modal_footer_button, theme, window},
};
use eframe::egui::{self, Align2, Color32, FontId, Id, Rect, Sense, Ui, pos2, vec2};

const AUTHOR: &str = "@hackerstonecorp";
const UPSTREAM: &str = "@AyuGramReleases";
const WIDTH: f32 = 390.;
const INSET: f32 = 24.;

#[derive(Clone, Copy)]
enum Link {
    Web(&'static str),
    Chat(&'static str),
}
impl Link {
    fn address(self) -> String {
        match self {
            Link::Web(url) => url.to_owned(),
            Link::Chat(user) => format!("https://t.me/{}", user.trim_start_matches('@')),
        }
    }
}

fn row(ui: &mut Ui, height: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover())
        .0
}

fn text_line(ui: &mut Ui, before: &str, link: &str, after: &str, target: Link) -> bool {
    let fg = palette_color("windowFg");
    let active = palette_color("windowActiveTextFg");
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = (ui.available_width() - 2. * INSET).max(1.);
    for (text, color) in [(before, fg), (link, active), (after, fg)] {
        job.append(
            text,
            0.,
            egui::TextFormat {
                font_id: FontId::proportional(13.),
                color,
                line_height: Some(22.),
                ..Default::default()
            },
        );
    }
    let galley = ui.painter().layout_job(job);
    let r = row(ui, galley.size().y);
    appearance::paint_link(
        ui,
        r.min + vec2(INSET, 0.),
        galley,
        before,
        link,
        Some(&target.address()),
        fg,
    )
}

pub(super) fn show(root: &mut Ui, app: &mut RAyugramApp) -> bool {
    let id = Id::unique(ABOUT_ID);
    let ctx = root.ctx();
    if !ctx.data(|data| data.get_temp::<bool>(id).unwrap_or(false)) {
        return false;
    }
    let viewport = window::body_rect(root);
    let offset = viewport.center() - ctx.content_rect().center();
    let popup = egui::Popup::is_any_open(ctx);
    let mut open_chat = None;
    let modal = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).anchor(Align2::CENTER_CENTER, offset))
        .frame(
            egui::Frame::NONE
                .fill(palette_color("boxBg"))
                .corner_radius(6.),
        )
        .backdrop_color(palette_color("layerBg"))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            ui.set_width(WIDTH.min((viewport.width() - 16.).max(1.)));
            let header = row(ui, 82.);
            ui.painter_at(header).text(
                pos2(header.left() + INSET, header.top() + 24.),
                Align2::LEFT_CENTER,
                "RAyugram Desktop",
                semibold(16.),
                palette_color("boxTitleFg"),
            );
            let version = format!("версия {}", version_label());
            super::version_link(
                ui,
                id.with("version"),
                header.min + vec2(INSET, 45.),
                &version,
            );

            for (before, link, after, target) in [
                (
                    "Клиент Telegram на Rust на основе ",
                    "AyuGram",
                    ".",
                    Link::Chat(UPSTREAM),
                ),
                (
                    "Эта программа лицензирована по ",
                    "GNU GPL",
                    " версии 3.",
                    Link::Web(LICENSE),
                ),
                (
                    "Исходный код AyuGram доступен на ",
                    "GitHub",
                    ".",
                    Link::Web(SOURCE),
                ),
                (
                    "Проекты автора — ",
                    "Hackerstone corporation",
                    ".",
                    Link::Chat(AUTHOR),
                ),
            ] {
                if text_line(ui, before, link, after, target) {
                    match target {
                        Link::Chat(user) => open_chat = Some(user),
                        Link::Web(url) => ui.ctx().open_url(egui::OpenUrl::new_tab(url)),
                    }
                }
            }
            ui.add_space(14.);
            let footer = row(ui, 54.);
            let width = theme::pixel_text(ui.painter().layout_no_wrap(
                AUTHOR.to_owned(),
                semibold(14.),
                Color32::PLACEHOLDER,
            ))
            .size()
            .x + 30.;
            if modal_footer_button(ui, footer, footer.left() + 10. + width, AUTHOR, true).0 {
                open_chat = Some(AUTHOR);
            }
            modal_footer_button(ui, footer, footer.right() - 10., "Закрыть", true).0
        });
    if modal.inner || open_chat.is_some() || (!popup && modal.should_close()) {
        ctx.data_mut(|data| data.remove::<bool>(id));
        ctx.request_repaint();
        if let Some(user) = open_chat {
            app.open_public_username(user);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::{Command, TelegramHandle, directory::PeerTarget};
    use egui::{Event, Modifiers, PointerButton, Pos2};
    use std::time::{Duration, Instant};

    fn frame(app: &mut RAyugramApp, ctx: &egui::Context, events: Vec<Event>) -> egui::FullOutput {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
                events,
                ..Default::default()
            },
            |ui| {
                super::super::show_main_menu(app, ui);
            },
        );
        output.textures_delta.clear();
        output
    }

    fn click(
        app: &mut RAyugramApp,
        ctx: &egui::Context,
        pos: Pos2,
        button: PointerButton,
    ) -> egui::FullOutput {
        let events = |pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        frame(app, ctx, events(true));
        frame(app, ctx, events(false))
    }

    fn label(out: &egui::FullOutput, value: &str) -> Rect {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == value => {
                    Some(Rect::from_min_size(t.pos, t.galley.size()))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing label {value}"))
    }

    fn is_open(ctx: &egui::Context) -> bool {
        ctx.data(|d| d.get_temp::<bool>(Id::unique(ABOUT_ID)).unwrap_or(false))
    }

    #[test]
    fn drawer_opens_a_separate_box_and_author_link_resolves_inside_the_client() {
        use egui::PointerButton::{Primary, Secondary};
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.account.id = 42;
        let (worker, mut rx) = TelegramHandle::capture();
        app.worker = Some(worker);
        app.show_menu = true;
        app.menu_animation
            .set_visible(true, Instant::now() - Duration::from_secs(1));
        app.menu_animation.update(&ctx, Instant::now());
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![]);
        }
        // The drawer asks for the account photo during its first paint.
        // Check that request separately from any navigation caused by clicks.
        assert!(matches!(
            rx.try_recv(),
            Ok(Command::LoadAvatar { chat_id: 42 })
        ));
        assert!(rx.try_recv().is_err());
        let about = ctx
            .read_response(Id::unique("drawer-about-link"))
            .unwrap()
            .rect
            .center();
        click(&mut app, &ctx, about, Secondary);
        assert!(!is_open(&ctx));
        click(&mut app, &ctx, about, Primary);
        assert!(is_open(&ctx) && !app.show_menu);
        app.menu_animation
            .set_visible(false, Instant::now() - Duration::from_secs(1));
        app.menu_animation.update(&ctx, Instant::now());
        frame(&mut app, &ctx, vec![]);
        let out = frame(&mut app, &ctx, vec![]);
        let title = label(&out, "RAyugram Desktop");
        let version = label(&out, &format!("версия {}", version_label()));
        let channel = label(&out, AUTHOR);
        let close = label(&out, "Закрыть");
        assert!((title.left() - 309.).abs() < 1.1);
        assert!((version.left() - title.left()).abs() < 1.1);
        assert!(channel.right() < close.left() && (channel.top() - close.top()).abs() < 1.);
        click(&mut app, &ctx, channel.center(), Secondary);
        assert!(is_open(&ctx));
        assert!(rx.try_recv().is_err());
        click(&mut app, &ctx, channel.center(), Primary);
        assert!(!is_open(&ctx));
        assert!(
            matches!(rx.try_recv(), Ok(Command::OpenPeer{account:42,target:PeerTarget::Username(s),..}) if s=="hackerstonecorp")
        );
        assert!(rx.try_recv().is_err());
    }

    fn link_point(output: &egui::FullOutput, key: &str) -> Pos2 {
        output
            .shapes
            .iter()
            .find_map(|shape| {
                let egui::Shape::Text(text) = &shape.shape else {
                    return None;
                };
                let (before, _) = text.galley.job.text.split_once(key)?;
                let caret = text.galley.pos_from_cursor(egui::text::CCursor::new(
                    before.chars().count() + key.chars().count() / 2,
                ));
                Some(text.pos + caret.center().to_vec2())
            })
            .unwrap_or_else(|| panic!("no inline link {key}"))
    }

    #[test]
    fn inline_links_copy_their_real_destinations_and_dispatch_once() {
        use egui::{
            OutputCommand,
            PointerButton::{Primary, Secondary},
        };
        for (caption, link) in [
            ("GNU GPL", Link::Web(LICENSE)),
            ("GitHub", Link::Web(SOURCE)),
            ("Hackerstone corporation", Link::Chat(AUTHOR)),
            ("AyuGram", Link::Chat(UPSTREAM)),
        ] {
            let ctx = egui::Context::default();
            let mut app = RAyugramApp::isolated(&ctx);
            app.account.id = 42;
            let (worker, mut rx) = TelegramHandle::capture();
            app.worker = Some(worker);
            ctx.data_mut(|d| d.insert_temp(Id::unique(ABOUT_ID), true));
            frame(&mut app, &ctx, vec![]);
            let output = frame(&mut app, &ctx, vec![]);
            let at = link_point(&output, caption);
            click(&mut app, &ctx, at, Secondary);
            let menu = frame(&mut app, &ctx, vec![]);
            assert!(is_open(&ctx) && egui::Popup::is_any_open(&ctx), "{caption}");
            let copied = click(
                &mut app,
                &ctx,
                label(&menu, "Копировать ссылку").center(),
                Primary,
            );
            assert!(
                copied
                    .platform_output
                    .commands
                    .iter()
                    .any(|c| matches!(c,OutputCommand::CopyText(s) if s==&link.address())),
                "{caption}"
            );
            assert!(is_open(&ctx) && !egui::Popup::is_any_open(&ctx));
            assert!(rx.try_recv().is_err());
            frame(&mut app, &ctx, vec![]);
            let hit = click(&mut app, &ctx, at, Primary);
            match link {
                Link::Web(url) => {
                    assert!(is_open(&ctx));
                    assert_eq!(
                        hit.platform_output
                            .commands
                            .iter()
                            .filter(|c| matches!(c, OutputCommand::OpenUrl(u) if u.url==url))
                            .count(),
                        1
                    );
                }
                Link::Chat(name) => {
                    assert!(!is_open(&ctx));
                    assert!(matches!(rx.try_recv(),Ok(Command::OpenPeer{
                        account:42,target:PeerTarget::Username(s),..
                    }) if s==name.trim_start_matches('@')));
                }
            }
            assert!(rx.try_recv().is_err());
        }
    }

    #[test]
    fn about_links_and_dismissal_do_not_navigate_twice() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let (worker, mut rx) = TelegramHandle::capture();
        app.worker = Some(worker);
        let open = |app: &mut RAyugramApp| {
            ctx.data_mut(|d| d.insert_temp(Id::unique(ABOUT_ID), true));
            frame(app, &ctx, vec![]);
            frame(app, &ctx, vec![])
        };
        let out = open(&mut app);
        let version = label(&out, &format!("версия {}", version_label()));
        let hit = click(&mut app, &ctx, version.center(), PointerButton::Primary);
        assert!(hit.platform_output.commands.iter().any(
            |c| matches!(c,egui::OutputCommand::OpenUrl(url) if url.url==super::super::CHANGELOG)
        ));
        assert!(is_open(&ctx));
        click(
            &mut app,
            &ctx,
            label(&out, "Закрыть").center(),
            PointerButton::Primary,
        );
        assert!(!is_open(&ctx));
        open(&mut app);
        frame(
            &mut app,
            &ctx,
            vec![Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(!is_open(&ctx));
        assert!(rx.try_recv().is_err());
        assert_eq!(Link::Chat(AUTHOR).address(), "https://t.me/hackerstonecorp");
        assert_eq!(
            Link::Chat(UPSTREAM).address(),
            "https://t.me/AyuGramReleases"
        );
    }
}
