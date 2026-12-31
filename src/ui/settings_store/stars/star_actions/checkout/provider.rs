use std::{num::NonZeroIsize, sync::mpsc};

use eframe::egui::{Context, Rect};
use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use reqwest::Url;

use super::CardToken;

pub(super) enum Event {
    Token(CardToken),
    VerificationReturned,
}

pub(super) struct Web {
    view: wry::WebView,
    events: mpsc::Receiver<Event>,
    bounds: wry::Rect,
}

struct Parent(NonZeroIsize);

impl HasWindowHandle for Parent {
    fn window_handle(&self) -> std::result::Result<WindowHandle<'_>, HandleError> {
        let raw = RawWindowHandle::Win32(Win32WindowHandle::new(self.0));
        // The payment viewport owns this WebView. Navigation drops it before closing the viewport.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

impl Web {
    pub(super) fn open(
        ctx: &Context,
        hwnd: isize,
        rect: Rect,
        url: &str,
        verify: bool,
    ) -> anyhow::Result<Self> {
        let initial = secure_url(url).ok_or_else(|| anyhow::anyhow!("invalid provider URL"))?;
        let parent = Parent(NonZeroIsize::new(hwnd).ok_or_else(|| anyhow::anyhow!("no window"))?);
        let bounds = to_bounds(ctx, rect);
        let (events_tx, events) = mpsc::sync_channel(1);
        let nav_tx = events_tx.clone();
        let repaint = ctx.clone();
        let origin = initial.origin();
        let origin_literal = serde_json::to_string(&origin.ascii_serialization())?;
        let mut builder = wry::WebViewBuilder::new()
            .with_incognito(true)
            .with_general_autofill_enabled(false)
            .with_devtools(false)
            .with_bounds(bounds)
            .with_url(initial.as_str())
            .with_permission_handler(|_| wry::PermissionResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_navigation_handler(move |target| {
                let url = secure_url(&target);
                if verify && telegram_return(&target, url.as_ref()) {
                    if nav_tx.try_send(Event::VerificationReturned).is_ok() {
                        repaint.request_repaint();
                    }
                    return false;
                }
                url.is_some()
            });
        if !verify {
            let repaint = ctx.clone();
            // Telegram's provider writes payment_form_submit with tokenized
            // credentials. Only its original HTTPS top-level origin can use it.
            let script = format!(
                r#"if (window === window.top && location.origin === {origin_literal}) {{
                    window.TelegramWebviewProxy = {{
                        postEvent(type, data) {{
                            if (type === "payment_form_submit")
                                window.ipc.postMessage(JSON.stringify([type, data]));
                        }}
                    }};
                    if (window.external)
                        window.external.invoke = value => window.ipc.postMessage(value);
                }}"#
            );
            builder = builder
                .with_initialization_script(script)
                .with_ipc_handler(move |request| {
                    let Some(source) = secure_url(&request.uri().to_string()) else {
                        return;
                    };
                    if source.origin() == origin
                        && let Some(token) = card_token(request.body())
                        && events_tx.try_send(Event::Token(token)).is_ok()
                    {
                        repaint.request_repaint();
                    }
                });
        }
        let view = builder.build_as_child(&parent)?;
        Ok(Self {
            view,
            events,
            bounds,
        })
    }

    pub(super) fn place(&mut self, ctx: &Context, rect: Rect) {
        let bounds = to_bounds(ctx, rect);
        if bounds != self.bounds && self.view.set_bounds(bounds).is_ok() {
            self.bounds = bounds;
        }
    }

    pub(super) fn event(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }
}

fn secure_url(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    (url.scheme() == "https"
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}

fn telegram_return(target: &str, url: Option<&Url>) -> bool {
    target.starts_with("tg://")
        || url.is_some_and(|url| matches!(url.host_str(), Some("t.me" | "telegram.me")))
}

fn to_bounds(ctx: &Context, rect: Rect) -> wry::Rect {
    let scale = ctx.pixels_per_point();
    wry::Rect {
        position: wry::dpi::PhysicalPosition::new(
            (rect.left() * scale).round() as i32,
            (rect.top() * scale).round() as i32,
        )
        .into(),
        size: wry::dpi::PhysicalSize::new(
            (rect.width() * scale).round().max(1.) as u32,
            (rect.height() * scale).round().max(1.) as u32,
        )
        .into(),
    }
}

fn card_token(body: &str) -> Option<CardToken> {
    const LIMIT: usize = 32 * 1024;
    if body.len() > LIMIT {
        return None;
    }
    let (event, value): (String, serde_json::Value) = serde_json::from_str(body).ok()?;
    if event != "payment_form_submit" {
        return None;
    }
    let parsed = if let Some(json) = value.as_str() {
        serde_json::from_str(json).ok()?
    } else {
        value
    };
    let credentials = parsed.get("credentials")?.as_object()?;
    if credentials.is_empty() {
        return None;
    }
    let title: String = parsed
        .get("title")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("Новая карта")
        .chars()
        .filter(|ch| !ch.is_control())
        .take(80)
        .collect();
    Some(CardToken {
        title,
        data: serde_json::to_string(credentials).ok()?,
    })
}

#[cfg(test)]
#[test]
fn provider_messages_require_payment_event_and_token_payload() {
    assert!(card_token(r#"["web_app_close",{}]"#).is_none());
    assert!(card_token(r#"["payment_form_submit",{"title":"Test", "credentials":[] }]"#).is_none());
    let card = card_token(
        r#"["payment_form_submit","{\"title\":\"Test\",\"credentials\":{\"token\":\"test\"}}"]"#,
    )
    .expect("Telegram's encoded event");
    assert_eq!(card.title, "Test");
    assert_eq!(card.data, r#"{"token":"test"}"#);
    assert!(secure_url("https://user@provider.example/").is_none());
}
