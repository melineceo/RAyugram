//! Run the same form and pointer handlers as the standalone viewport.
//! No session, network or profile mutation is needed for publication tests.
use super::*;
use crate::{
    telegram::{
        TelegramHandle,
        article::{Operation, ResultKind},
    },
    ui::chats::tests::private_chat,
};
use egui::{Event, Modifiers, PointerButton};
const SELF: i64 = 42;

struct Window {
    app: App,
    ctx: egui::Context,
    editor: Editor,
    width: f32,
    caption: f32,
}
impl Window {
    fn new() -> Self {
        let ctx = egui::Context::default();
        let mut app = App::isolated(&ctx);
        app.account.id = SELF;
        app.account.name = "Профиль".into();
        app.account.premium = true;
        app.chats.push(private_chat(SELF));
        app.chats[0].kind = crate::model::ChatKind::Saved;
        app.selected_chat = Some(SELF);
        app.histories.entry(SELF).or_default().initialized = true;
        assert!(shortcut(&mut app));
        let editor = app.articles.windows.pop().unwrap();
        let mut w = Self {
            ctx,
            app,
            editor,
            width: 462.,
            caption: 0.,
        };
        w.idle();
        w
    }
    fn frame(&mut self, modifiers: Modifiers, events: Vec<Event>) -> Vec<(String, Rect)> {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(self.width, 599. + self.caption),
            )),
            events: std::iter::once(Event::ModifiersChanged(modifiers))
                .chain(events)
                .collect(),
            ..Default::default()
        };
        let mut output = self.ctx.run_ui(input, |ui| {
            if self.caption > 0. {
                ui.add_space(self.caption);
            }
            self.editor.client_frame(ui, &mut self.app)
        });
        output.textures_delta.clear();
        output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((
                    t.galley.job.text.clone(),
                    Rect::from_min_size(t.pos, t.galley.size()),
                )),
                _ => None,
            })
            .collect()
    }
    fn idle(&mut self) {
        for _ in 0..3 {
            self.frame(Modifiers::NONE, vec![]);
        }
    }
    fn key(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.frame(
                modifiers,
                vec![Event::Key {
                    key,
                    pressed,
                    modifiers,
                    repeat: false,
                    physical_key: None,
                }],
            );
        }
        self.idle();
    }
    fn esc(&mut self) {
        self.key(Key::Escape, Modifiers::NONE);
    }
    fn text(&mut self, s: &str) {
        self.frame(Modifiers::NONE, vec![Event::Text(s.into())]);
        self.idle();
    }
    fn at(&mut self, title: &str) -> Pos2 {
        let labels = self.frame(Modifiers::NONE, vec![]);
        labels
            .iter()
            .find(|(s, _)| s == title)
            .unwrap_or_else(|| panic!("missing {title} in {labels:?}"))
            .1
            .center()
    }
    fn control(&mut self, title: &str) {
        let p = self.at(title);
        self.pointer(p, PointerButton::Primary);
    }
    fn click(&mut self, x: f32, y: f32) {
        self.pointer(pos2(x, y), PointerButton::Primary);
    }
    fn pointer(&mut self, pos: Pos2, button: PointerButton) {
        self.frame(Modifiers::NONE, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(
                Modifiers::NONE,
                vec![Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
        self.idle();
    }
}
const CTRL: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};

#[test]
fn article_typing_inline_style_paragraph_undo_and_find_use_real_fields() {
    let mut w = Window::new();
    w.text("Первый 😊");
    assert_eq!(w.editor.doc.field().text, "Первый 😊");
    w.key(Key::Enter, Modifiers::NONE);
    assert_eq!(w.editor.doc.caret.block, 1);
    w.key(Key::B, CTRL);
    assert!(w.editor.doc.active(&Format::Bold));
    w.text("Заголовок");
    assert!(
        w.editor.doc.field().covers(0..9, &Format::Bold),
        "{:?} {:?}",
        w.editor.doc.field(),
        w.editor.doc.caret
    );
    w.key(Key::T, CTRL);
    assert!(matches!(w.editor.doc.block().kind, D::Heading(1)));
    w.click(32., 32.);
    assert_eq!(w.editor.doc.block().kind, D::Text);
    w.click(74., 32.);
    assert_eq!(w.editor.doc.block().kind, D::Heading(1));
    w.key(Key::F, CTRL);
    w.text("первый");
    assert_eq!(w.editor.search.as_ref().unwrap().count, 1);
    assert_eq!(w.editor.doc.selected(), "Первый");
    w.esc();
    assert!(w.editor.search.is_none() && w.editor.end.is_none());
}
#[test]
fn article_toolbar_submenus_and_context_clicks_change_the_selected_cell() {
    let mut w = Window::new();
    w.pointer(pos2(126., 32.), PointerButton::Secondary);
    assert!(w.editor.menu.is_none());
    w.click(126., 32.);
    w.control("Цитата");
    assert!(matches!(w.editor.doc.block().kind, D::Quote { .. }));
    w.key(Key::Z, CTRL);
    w.click(252., 32.);
    assert_eq!(w.editor.doc.block().fields.len(), 10);
    w.pointer(pos2(82., 146.), PointerButton::Secondary);
    w.at("Добавить ячейки");
    w.control("Чередующиеся строки");
    assert!(matches!(&w.editor.doc.block().kind,D::Table(t) if t.striped));
    w.pointer(pos2(82., 146.), PointerButton::Secondary);
    let p = w.at("Добавить ячейки");
    w.frame(Modifiers::NONE, vec![Event::PointerMoved(p)]);
    w.idle();
    w.control("Добавить столбец справа");
    assert!(matches!(&w.editor.doc.block().kind,D::Table(t) if t.cols==4));
    w.key(Key::Z, CTRL);
    assert!(matches!(&w.editor.doc.block().kind,D::Table(t) if t.cols==3&&t.striped));
}
#[test]
fn article_lists_enter_exit_and_selection_conversion_do_not_drop_emoji() {
    let mut d = Document::new(Page::default());
    d.transform(D::List(List::Check, vec![false]));
    d.insert("🥕", Some(Format::Emoji(335)));
    d.split();
    d.insert("Завтра", None);
    d.split();
    d.split();
    assert_eq!(d.page.blocks.len(), 2);
    assert_eq!(d.caret.block, 1);
    assert_eq!(d.page.blocks[0].fields.len(), 2);
    d.backspace();
    d.move_to(0, 1, 3);
    d.transform(D::Text);
    assert_eq!(d.page.blocks[1].fields[0].text, "Завтра");
    assert!(d.page.blocks[0].fields[0].covers(0..1, &Format::Emoji(335)));
    d.undo(false);
    assert!(matches!(d.block().kind, D::List(..)));
}

#[test]
fn article_math_and_link_and_cancelled_discard_keep_selection() {
    let mut w = Window::new();
    w.click(378., 32.);
    w.at("Новая формула");
    w.text("x^2");
    w.control("Сохранить");
    assert!(matches!(w.editor.doc.block().kind, D::Math));
    assert_eq!(w.editor.doc.field().text, "x^2");
    w.click(381., 565.);
    assert!(matches!(w.editor.dialog, Some(Dialog::Discard)));
    w.control("Отмена");
    assert!(w.editor.end.is_none() && w.editor.dialog.is_none());
    w.key(Key::Z, CTRL);
    assert!(w.editor.doc.page.empty());
    w.text("Текст");
    w.key(Key::A, CTRL);
    w.key(Key::K, CTRL);
    w.at("Добавить ссылку");
    w.esc();
    assert_eq!(w.editor.doc.selected(), "Текст");
    assert!(w.editor.end.is_none());
}
#[test]
fn article_copy_button_and_cancel_picker_keep_action_and_payload() {
    let mut w = Window::new();
    w.click(294., 32.);
    w.control("Кнопка");
    w.at("Новая кнопка");
    w.text("Кнопка 1");
    w.at("Кнопка 1");
    w.control("Копирование");
    w.text("Текст для копирования");
    w.at("Текст для копирования");
    w.control("Упоминание");
    w.at("Выбрать пользователя");
    w.esc();
    w.at("Новая кнопка");
    w.control("Зелёная");
    w.control("Ряд кнопок");
    w.control("Сохранить");
    let D::Buttons(items) = &w.editor.doc.block().kind else {
        panic!(
            "no button created, {:?}, dialog={}",
            w.editor.doc.block(),
            w.editor.dialog.is_some()
        )
    };
    assert_eq!(
        items,
        [Button {
            dest: Destination::Copy("Текст для копирования".into()),
            color: 2
        }]
        .as_slice()
    );
    assert_eq!(w.editor.doc.field().text, "Кнопка 1");
}
#[test]
fn article_send_click_dispatches_once_and_never_wipes_a_new_draft() {
    let mut w = Window::new();
    let (worker, mut commands) = TelegramHandle::capture();
    w.app.worker = Some(worker);
    w.text("Статья");
    w.key(Key::T, CTRL);
    w.click(430., 565.);
    w.click(430., 565.);
    let Command::Article(req) = commands.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(req.target.chat, SELF);
    let Operation::Post(post) = req.operation else {
        panic!()
    };
    assert!(matches!(post.page.blocks[0].kind, D::Heading(1)));
    assert!(post.date.is_none() && !post.plain);
    assert!(commands.try_recv().is_err());
    w.app.set_composer_draft(SELF, "Следующее сообщение".into());
    assert!(req.reply.send(Ok(ResultKind::Posted)).is_ok());
    w.editor.poll(&mut w.app, &w.ctx);
    assert!(w.editor.end == Some(End::Posted));
    assert_eq!(w.app.composer_draft(SELF), "Следующее сообщение");
}
#[test]
fn article_schedule_requires_an_explicit_time_even_after_leaving_scheduled_history() {
    let mut w = Window::new();
    let (worker, mut commands) = TelegramHandle::capture();
    w.app.worker = Some(worker);
    assert!(scheduled::shortcut(&mut w.app));
    assert!(matches!(
        commands.try_recv().unwrap(),
        Command::Scheduled(_)
    ));
    assert!(shortcut(&mut w.app));
    w.editor = w.app.articles.windows.pop().unwrap();
    w.idle();
    w.text("Напомнить");
    w.pointer(pos2(430., 565.), PointerButton::Secondary);
    w.at("Задать напоминание");
    w.esc();
    w.click(430., 565.);
    assert!(w.editor.when.is_some());
    w.esc();
    assert!(w.editor.when.is_none());
    scheduled::leave(&mut w.app);
    assert!(w.editor.source.options(&w.app, Options::default()).is_err());
    let at = chrono::Utc::now().timestamp() as i32 + 1200;
    w.editor.submit(
        &mut w.app,
        Options {
            schedule: Some(at),
            ..Default::default()
        },
        false,
    );
    let Command::Article(req) = commands.try_recv().unwrap() else {
        panic!()
    };
    let Operation::Post(post) = req.operation else {
        panic!()
    };
    assert!(post.queue && post.date.unwrap().at == at);
}
#[test]
fn article_shortcut_obeys_access_user_session_and_local_draft() {
    let mut w = Window::new();
    w.editor.doc.add(Block::table());
    w.editor.end = Some(End::Keep);
    w.editor.remember(&mut w.app);
    assert!(shortcut(&mut w.app));
    assert!(shortcut(&mut w.app)); // reuses the same child
    assert_eq!(w.app.articles.windows.len(), 1);
    let mut editor = w.app.articles.windows.pop().unwrap();
    assert!(matches!(editor.doc.block().kind, D::Table(_)));
    w.app.article_limits.enabled = false;
    assert!(!shortcut(&mut w.app));
    w.app.article_limits.enabled = true;
    let (worker, mut commands) = TelegramHandle::capture();
    w.app.worker = Some(worker);
    w.app.auth_generation += 1;
    editor.submit(&mut w.app, Options::default(), false);
    assert!(commands.try_recv().is_err());
}
#[test]
fn article_generate_requires_confirmation_and_keeps_generated_blocks_local() {
    let mut w = Window::new();
    let (worker, mut commands) = TelegramHandle::capture();
    w.app.worker = Some(worker);
    w.click(30., 565.);
    w.at("Генерация текста");
    w.control("Сгенерировать");
    assert!(commands.try_recv().is_err());
    w.click(198., 290.);
    w.text("Тест");
    w.at("Тест");
    w.control("Сгенерировать");
    let Command::Article(req) = commands.try_recv().unwrap() else {
        panic!()
    };
    assert!(matches!(req.operation,Operation::Generate{prompt,..} if prompt=="Тест"));
    assert!(
        req.reply
            .send(Ok(ResultKind::Generated(Page {
                blocks: vec![Block::table()]
            })))
            .is_ok()
    );
    w.editor.poll(&mut w.app, &w.ctx);
    w.idle();
    assert!(w.editor.doc.page.empty());
    w.control("Добавить на страницу");
    assert!(matches!(w.editor.doc.block().kind, D::Table(_)));
    w.key(Key::Z, CTRL);
    assert!(w.editor.doc.page.empty() && commands.try_recv().is_err());
}

#[test]
fn article_short_chords_keep_event_modifiers_and_dont_submit() {
    let mut w = Window::new();
    let (worker, mut commands) = TelegramHandle::capture();
    w.app.worker = Some(worker);
    let quick = |w: &mut Window, key: Key, shift: bool| {
        let mods = Modifiers { shift, ..CTRL };
        let event = |key, pressed, modifiers| Event::Key {
            key,
            pressed,
            modifiers,
            repeat: false,
            physical_key: Some(key),
        };
        let mut events = vec![
            Event::ModifiersChanged(CTRL),
            event(Key::ControlLeft, true, CTRL),
        ];
        if shift {
            events.push(Event::ModifiersChanged(mods));
            events.push(event(Key::ShiftLeft, true, mods));
        }
        events.extend([event(key, true, mods), event(key, false, mods)]);
        if shift {
            events.push(event(Key::ShiftLeft, false, CTRL));
        }
        events.extend([
            event(Key::ControlLeft, false, Modifiers::NONE),
            Event::ModifiersChanged(Modifiers::NONE),
        ]);
        w.frame(Modifiers::NONE, events);
        w.idle();
    };
    quick(&mut w, Key::T, true);
    assert!(matches!(w.editor.doc.block().kind, D::Table(_)));
    quick(&mut w, Key::Z, false);
    assert!(w.editor.doc.page.empty());
    w.text("Текст");
    quick(&mut w, Key::F, false);
    assert!(w.editor.search.is_some());
    w.esc();
    quick(&mut w, Key::Enter, false);
    assert!(w.editor.pending.is_none() && commands.try_recv().is_err());
}

#[test]
fn article_arrows_and_escape_navigate_one_level_without_reopening_on_idle_hover() {
    let mut w = Window::new();
    w.click(126., 32.);
    let position = w.at("Заголовок");
    w.frame(Modifiers::NONE, vec![Event::PointerMoved(position)]);
    w.idle();
    w.at("Заголовок 6");
    w.esc();
    assert!(w.editor.menu.is_some() && w.editor.end.is_none());
    assert!(
        !w.frame(Modifiers::NONE, vec![])
            .iter()
            .any(|(s, _)| s == "Заголовок 6")
    );
    w.key(Key::ArrowRight, Modifiers::NONE);
    w.at("Заголовок 6");
    w.key(Key::ArrowLeft, Modifiers::NONE);
    w.key(Key::ArrowRight, Modifiers::NONE);
    w.key(Key::ArrowDown, Modifiers::NONE);
    w.key(Key::Enter, Modifiers::NONE);
    assert!(matches!(w.editor.doc.block().kind, D::Heading(2)));
    assert!(w.editor.menu.is_none());
    w.click(126., 32.);
    w.key(Key::ArrowUp, Modifiers::NONE);
    w.key(Key::ArrowUp, Modifiers::NONE);
    w.key(Key::Enter, Modifiers::NONE);
    assert!(matches!(w.editor.doc.block().kind, D::Footer));
}

#[test]
fn article_cell_toolbar_and_overlapping_submenu_target_the_current_table() {
    let mut w = Window::new();
    w.click(252., 32.);
    w.click(186., 149.);
    assert!(w.editor.doc.caret.field > 0);
    w.click(252., 32.);
    let over = w.at("Выровнять");
    w.frame(Modifiers::NONE, vec![Event::PointerMoved(over)]);
    w.idle();
    let target = w.at("По правому краю");
    w.click(target.x, target.y);
    assert!(w.editor.menu.is_none());
    let D::Table(table) = &w.editor.doc.block().kind else {
        panic!()
    };
    assert_eq!(table.cells[w.editor.doc.caret.field - 1].horizontal, 2);
    assert_eq!(table.cells.iter().filter(|s| s.horizontal == 2).count(), 1);
}

#[test]
fn article_column_leaves_the_close_button_clear_and_owns_search_focus() {
    let mut w = Window::new();
    w.width += 308.;
    w.editor.emoji = true;
    w.idle();
    let search = w.at("Поиск");
    assert!(search.y < 35. && search.x > 490.);
    w.click(518., 26.);
    w.text("сердце");
    assert!(w.editor.doc.page.empty());
    w.key(Key::Enter, Modifiers::NONE);
    assert_eq!(w.editor.doc.page.blocks.len(), 1);
    w.click(742., 27.);
    assert!(!w.editor.emoji);
    w.text("Текст");
    assert_eq!(w.editor.doc.field().text, "Текст");
}

#[test]
fn article_dialog_centers_under_the_secondary_windows_caption() {
    let mut w = Window::new();
    w.caption = 24.;
    w.idle();
    w.key(Key::K, CTRL);
    assert!((w.at("Добавить ссылку").y - 232.).abs() < 3.);
    w.esc();
    assert!(w.editor.dialog.is_none());
}
