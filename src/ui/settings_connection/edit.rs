use super::*;
use crate::ui::{scroll, settings_privacy::security::form};
use zeroize::{Zeroize, Zeroizing};

#[derive(Default)]
pub(super) struct Edit {
    pub index: Option<usize>,
    kind: Kind,
    host: String,
    port: String,
    web: String,
    user: Zeroizing<String>,
    password: Zeroizing<String>,
    secret: Zeroizing<String>,
    focus: Option<Field>,
    error: Option<Field>,
    resized: bool,
}
pub(super) enum Decision {
    Wait,
    Dismiss,
    Share(Proxy),
    Commit(Proxy),
}

fn separate_port(text: &mut String) -> Option<String> {
    let (address, port) = text.split_once(':')?;
    if !port.bytes().all(|x| x.is_ascii_digit())
        || port.len() > 5
        || address.parse::<std::net::Ipv4Addr>().is_err()
    {
        return None;
    }
    let port = port.to_owned();
    text.truncate(address.len());
    Some(port)
}

impl Edit {
    pub fn new(index: Option<usize>, list: &List) -> Self {
        let mut draft = Self::default();
        draft.index = index;
        draft.focus = Some(Field::Host);
        if let Some(proxy) = index.and_then(|i| list.rows.get(i)) {
            draft.populate(proxy);
        } else if !cfg!(test)
            && let Some(proxy) = one_proxy(&clipboard())
        {
            draft.populate(&proxy);
        }
        draft
    }

    fn populate(&mut self, p: &Proxy) {
        self.kind = p.kind;
        if p.kind == Kind::Web {
            self.web = p.endpoint();
        } else {
            self.host = p.host().into();
            self.port = p.port().to_string();
        }
        if p.kind.uses_secret() {
            self.secret = Zeroizing::new(p.password().to_owned());
        } else {
            self.user = Zeroizing::new(p.username().to_owned());
            self.password = Zeroizing::new(p.password().to_owned());
        }
    }

    fn value(&self) -> Result<Proxy, Field> {
        let host = if self.kind == Kind::Web {
            &self.web
        } else {
            &self.host
        };
        let password = if self.kind.uses_secret() {
            &self.secret
        } else {
            &self.password
        };
        Proxy::new(
            self.kind,
            host,
            self.port.parse().unwrap_or_default(),
            &self.user,
            password,
        )
    }

    fn advance(&self, from: Field) -> Option<Field> {
        match from {
            Field::Host if self.kind == Kind::Web && !self.web.trim().is_empty() => {
                Some(Field::Secret)
            }
            Field::Host if self.kind != Kind::Web && !self.host.trim().is_empty() => {
                Some(Field::Port)
            }
            Field::Port if !self.port.is_empty() => Some(if self.kind.uses_secret() {
                Field::Secret
            } else {
                Field::Username
            }),
            Field::Username => Some(Field::Password),
            _ => None,
        }
    }

    fn field(&mut self, ui: &mut egui::Ui, r: Rect, part: Field, focus: Option<Field>) -> bool {
        let take = focus == Some(part);
        let web = self.kind == Kind::Web;
        let (name, value, limit) = match part {
            Field::Host if web => ("proxy.example.com", &mut self.web, 1024),
            Field::Host => ("Хост", &mut self.host, 1024),
            Field::Port => ("Порт", &mut self.port, 5),
            Field::Username => ("Логин", &mut *self.user, 1024),
            Field::Password => ("Пароль", &mut *self.password, 1024),
            Field::Secret => ("Ключ", &mut *self.secret, 1024),
            _ => return false,
        };
        let previous_length = value.len();
        let field = form::field_at(
            ui,
            r,
            name,
            value,
            part == Field::Password,
            take,
            self.error == Some(part),
            limit,
        );
        // Backspace is reported as "changed" by TextEdit even when its
        // cursor is already at zero. Check the actual mutation as well.
        let back_to_host = part == Field::Port
            && field.response.has_focus()
            && previous_length == value.len()
            && ui.input(|i| i.key_pressed(egui::Key::Backspace))
            && egui::TextEdit::load_state(ui.ctx(), field.response.id)
                .and_then(|s| s.cursor.char_range())
                .is_some_and(|range| range.primary.index.0 == 0 && range.is_empty());
        if take
            && matches!(part, Field::Host | Field::Port)
            && let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), field.response.id)
        {
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(
                    egui::text::CCursor::new(value.chars().count()),
                )));
            state.store(ui.ctx(), field.response.id);
        }
        if field.response.changed() && !back_to_host {
            if part == Field::Port {
                value.retain(|c| c.is_ascii_digit());
            }
            if part == Field::Secret {
                value.retain(|c| {
                    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '=' | '+' | '/')
                });
            }
            if self.error == Some(part) {
                self.error = None;
            }
            if part == Field::Host
                && !web
                && egui::TextEdit::load_state(ui.ctx(), field.response.id)
                    .and_then(|s| s.cursor.char_range())
                    .is_some_and(|r| r.primary.index.0 == value.chars().count())
                && let Some(port) = separate_port(value)
            {
                self.port = port;
                self.focus = Some(Field::Port);
                ui.ctx().request_repaint();
            }
        }
        if back_to_host {
            self.focus = Some(Field::Host);
            ui.ctx().request_repaint();
        }
        if field.enter {
            self.focus = self.advance(part);
            ui.ctx().request_repaint();
            return self.focus.is_none();
        }
        false
    }

    fn body(&mut self, ui: &mut egui::Ui, width: f32) -> bool {
        let mut commit = false;
        ui.add_space(2.);
        for kind in Kind::ALL {
            if view::option(ui, kind.name(), self.kind == kind, true, 34.) && kind != self.kind {
                let web = self.kind == Kind::Web;
                self.kind = kind;
                self.resized = true;
                if web != (kind == Kind::Web) {
                    self.focus = Some(Field::Host);
                }
                ui.ctx().request_repaint();
            }
        }
        let web = self.kind == Kind::Web;
        if self.kind.uses_secret() {
            let text = if web {
                tr(
                    "lng_proxy_web_warning",
                    "Этот WEB-прокси запускает веб-страницу от своего провайдера в фоновом режиме на время подключения. Используйте его, только если доверяете провайдеру. Он также может отображать канал спонсора в списке чатов. Это не раскрывает Ваш трафик в Telegram.",
                )
            } else {
                tr(
                    "lng_proxy_sponsor_warning",
                    "Прокси-сервер может показывать канал спонсора в списке Ваших чатов.\nЭто не раскрывает Ваш трафик.",
                )
            };
            let mut job = egui::text::LayoutJob::simple(
                text.into(),
                FontId::proportional(13.),
                color("windowSubTextFg"),
                width - 44.,
            );
            job.sections[0].format.line_height = Some(18.);
            let lines = ui.painter().layout_job(job);
            let r = ui
                .allocate_exact_size(
                    vec2(width, 7. + lines.size().y.max(if web { 108. } else { 54. })),
                    Sense::hover(),
                )
                .0;
            ui.painter()
                .galley(r.min + vec2(22., 7.), lines, color("windowSubTextFg"));
        }
        let label = |ui: &mut egui::Ui, text: &str, height: f32| {
            let r = ui
                .allocate_exact_size(vec2(width, height), Sense::hover())
                .0;
            ui.painter().text(
                r.left_bottom() + vec2(22., -16.),
                Align2::LEFT_CENTER,
                text,
                semibold(13.),
                color("boxTitleFg"),
            );
        };
        label(
            ui,
            if web {
                "Сервер WEB-прокси"
            } else {
                "Адрес сокета"
            },
            45.,
        );
        let input = |ui: &mut egui::Ui, last: bool| {
            let r = ui
                .allocate_exact_size(vec2(width, if last { 48. } else { 55. }), Sense::hover())
                .0;
            Rect::from_min_size(r.min + vec2(22., 0.), vec2(width - 44., 55.))
        };
        // A submitted key belongs to the field that had focus at the start of
        // this frame. Otherwise egui passes it through to each later field.
        let mut wants_focus = self.focus.is_some();
        let focus = if form::take_focus(ui, &mut wants_focus) {
            self.focus.take()
        } else {
            None
        };
        let host = input(ui, false);
        if web {
            commit |= self.field(ui, host, Field::Host, focus);
        } else {
            commit |= self.field(
                ui,
                Rect::from_min_max(host.min, host.max - vec2(71., 0.)),
                Field::Host,
                focus,
            );
            commit |= self.field(
                ui,
                Rect::from_min_max(host.right_top() - vec2(55., 0.), host.max),
                Field::Port,
                focus,
            );
        }
        if self.kind.uses_secret() {
            label(ui, "Учётные данные", 36.);
            let r = input(ui, true);
            commit |= self.field(ui, r, Field::Secret, focus);
        } else {
            label(ui, "Учётные данные (необязательно)", 36.);
            let r = input(ui, false);
            commit |= self.field(ui, r, Field::Username, focus);
            let r = input(ui, true);
            commit |= self.field(ui, r, Field::Password, focus);
        }
        commit
    }
    pub(super) fn show(&mut self, root: &egui::Ui) -> Decision {
        let mut commit = false;
        let mut cancel = false;
        let mut share = false;
        let body = crate::ui::window::body_rect(root);
        let width = (body.width() - 20.).clamp(180., 364.);
        let salt = "connection-edit";
        let mut modal = join::dialog(root, salt);
        if self.resized {
            modal = modal.area(
                egui::Modal::default_area(egui::Id::unique(salt))
                    .constrain_to(body)
                    .anchor(
                        Align2::CENTER_TOP,
                        vec2(0., 10.),
                    ),
            );
        }
        let response = modal.show(root.ctx(), |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let header = ui.allocate_exact_size(vec2(width, 48.), Sense::hover()).0;
            join::heading(ui, header, "Редактирование прокси");
            let area = scroll::vertical(ui, "connection-edit", false)
                .max_height((body.height() - 122.).max(1.))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(width);
                    commit = self.body(ui, width);
                });
            scroll::overlay(ui, &area, scroll::Kind::Dialogs);
            let footer = ui.allocate_exact_size(vec2(width, 54.), Sense::hover()).0;
            let (done, back) = join::footer(ui, footer, "Сохранить", true);
            cancel = back;
            commit |= done;
            if self.index.is_some() && self.kind != Kind::Http {
                let width = ui
                    .painter()
                    .layout_no_wrap("Поделиться".into(), semibold(14.), color("lightButtonFg"))
                    .size()
                    .x;
                share = button(ui, footer, footer.left() + 40. + width, "Поделиться", true).0;
            }
        });
        if cancel || response.should_close() {
            return Decision::Dismiss;
        }
        if commit || share {
            match self.value() {
                Ok(proxy) if share => return Decision::Share(proxy),
                Ok(proxy) => return Decision::Commit(proxy),
                Err(error) => {
                    let field = if error == Field::Unsupported {
                        Field::Secret
                    } else {
                        error
                    };
                    self.error = Some(field);
                    self.focus = Some(field);
                    root.ctx().request_repaint();
                }
            }
        }
        Decision::Wait
    }
}

impl Drop for Edit {
    fn drop(&mut self) {
        self.host.zeroize();
        self.web.zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(key: egui::Key) -> Vec<egui::Event> {
        [true, false]
            .into_iter()
            .map(|pressed| egui::Event::Key {
                key,
                pressed,
                repeat: false,
                physical_key: None,
                modifiers: egui::Modifiers::NONE,
            })
            .collect()
    }
    fn frame(ctx: &egui::Context, draft: &mut Edit, events: Vec<egui::Event>) -> bool {
        let mut committed = false;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(364., 640.))),
                events,
                ..Default::default()
            },
            |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                committed |= draft.body(ui, 364.);
            },
        );
        output.textures_delta.clear();
        committed
    }
    #[test]
    fn enter_moves_one_field_per_key_and_does_not_submit_early() {
        let ctx = egui::Context::default();
        let mut form = Edit::new(None, &List::default());
        form.kind = Kind::Socks5;
        form.host = "localhost".into();
        form.port = "1080".into();
        for next in [Field::Port, Field::Username, Field::Password] {
            frame(&ctx, &mut form, vec![]);
            assert!(!frame(&ctx, &mut form, key(egui::Key::Enter)));
            assert_eq!(form.focus, Some(next));
        }
        frame(&ctx, &mut form, vec![]);
        assert!(frame(&ctx, &mut form, key(egui::Key::Enter)));
    }
    #[test]
    fn host_paste_and_port_backspace_stay_inside_editor() {
        let ctx = egui::Context::default();
        let mut form = Edit::new(None, &List::default());
        frame(&ctx, &mut form, vec![]);
        frame(
            &ctx,
            &mut form,
            vec![egui::Event::Paste("192.0.2.19:443".into())],
        );
        assert_eq!(form.host, "192.0.2.19");
        assert_eq!(form.port, "443");
        assert_eq!(form.focus, Some(Field::Port));
        frame(&ctx, &mut form, vec![]);
        frame(&ctx, &mut form, key(egui::Key::Home));
        frame(&ctx, &mut form, key(egui::Key::Backspace));
        assert_eq!(form.focus, Some(Field::Host));
        assert_eq!(form.port, "443");
        for input in [
            "::1",
            "[::1]:443",
            "example.org:80",
            "2001:db8::1",
            "192.0.2.4:80/",
        ] {
            let mut s = input.to_string();
            assert!(separate_port(&mut s).is_none());
            assert_eq!(s, input);
        }
    }
    #[test]
    fn opening_an_existing_proxy_is_a_draft_only() {
        let key = "00112233445566778899aabbccddeeff";
        for kind in Kind::ALL {
            let proxy = Proxy::new(
                kind,
                "example.org",
                443,
                if kind.uses_secret() { "" } else { "name" },
                if kind.uses_secret() { key } else { "p@ss" },
            )
            .unwrap();
            let mut p = Preferences::default();
            p.add(proxy.clone());
            let list = List::new(&p);
            let mut draft = Edit::new(Some(0), &list);
            assert_eq!(draft.value().unwrap(), proxy);
            draft.host.clear();
            draft.web.clear();
            assert_eq!(draft.value().unwrap_err(), Field::Host);
            assert_eq!(p.list, list.rows);
            assert!(p.active().is_none());
        }
    }
}
