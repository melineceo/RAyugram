use super::*;
use crate::telegram::store_settings::bot_payments::valid_slug;
use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use std::{num::NonZeroIsize, sync::mpsc};
use windows_sys::Win32::Graphics::Gdi::*;
use wry::WebViewExtWindows;

struct Parent(NonZeroIsize);
impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = RawWindowHandle::Win32(Win32WindowHandle::new(self.0));
        // eframe owns the viewport. Its WebView is dropped before removing that viewport.
        Ok(unsafe { WindowHandle::borrow_raw(handle) })
    }
}

pub(super) fn valid(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str().is_some()
            && u.username().is_empty()
            && u.password().is_none()
    })
}

#[derive(Debug)]
pub(super) enum Event {
    Close,
    Escape,
    Dismiss,
    Reload,
    Ready,
    Full(bool),
    Invoice(String),
    Header(Value),
    Body(Value),
    Bottom(Value),
    Settings(bool),
    Back(bool),
    Confirm(bool),
    Button(bool, Value),
    Popup(Value),
    Link(String, bool),
}

fn parse_event(body: &str) -> Option<Event> {
    if body.len() > 16384 {
        return None;
    }
    let (name, args): (String, Value) = serde_json::from_str(body).ok()?;
    let visible = || args["is_visible"].as_bool().unwrap_or(false);
    Some(match name.as_str() {
        "web_app_close" => Event::Close,
        "host_escape" => Event::Escape,
        "host_dismiss" => Event::Dismiss,
        "host_reload" => Event::Reload,
        "web_app_ready" => Event::Ready,
        "web_app_request_fullscreen" => Event::Full(true),
        "web_app_exit_fullscreen" => Event::Full(false),
        "web_app_open_invoice" => {
            let slug = args.as_str().filter(|s| valid_slug(s))?;
            Event::Invoice(slug.into())
        }
        "web_app_set_header_color" => Event::Header(args),
        "web_app_set_background_color" => Event::Body(args),
        "web_app_set_bottom_bar_color" => Event::Bottom(args),
        "web_app_setup_settings_button" => Event::Settings(visible()),
        "web_app_setup_back_button" => Event::Back(visible()),
        "web_app_setup_closing_behavior" => Event::Confirm(args["need_confirmation"].as_bool()?),
        "web_app_setup_main_button" => Event::Button(false, args),
        "web_app_setup_secondary_button" => Event::Button(true, args),
        "web_app_open_popup" => Event::Popup(args),
        "web_app_open_link" => {
            Event::Link(args["url"].as_str().filter(|url| valid(url))?.into(), false)
        }
        "web_app_open_tg_link" => {
            let path = args["path_full"].as_str().filter(|p| p.starts_with('/'))?;
            Event::Link(format!("https://t.me{path}"), true)
        }
        _ => return None,
    })
}

// Wry hosts a native child HWND above the egui surface. Clip only the overlapping
// menu and fullscreen controls, leaving the page running, including video and input.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Cut {
    Menu(Rect),
    Toast(Rect),
    Circle(Rect),
}
impl Cut {
    fn rect(&self) -> Rect {
        match *self {
            Self::Menu(r) | Self::Toast(r) | Self::Circle(r) => r,
        }
    }
}

pub(super) struct Bridge {
    view: wry::WebView,
    bounds: wry::Rect,
    pub events: mpsc::Receiver<Event>,
    origin: String,
    cuts: Vec<Cut>,
    visible: bool,
}

fn bounds(s: f32, r: Rect) -> wry::Rect {
    wry::Rect {
        position: wry::dpi::PhysicalPosition::new(
            (r.min.x * s).round() as i32,
            (r.min.y * s).round() as i32,
        )
        .into(),
        size: wry::dpi::PhysicalSize::new(
            (r.width() * s).round().max(1.) as u32,
            (r.height() * s).round().max(1.) as u32,
        )
        .into(),
    }
}

impl Bridge {
    pub fn open(
        ctx: &egui::Context,
        window: isize,
        r: Rect,
        url: &str,
        full: bool,
    ) -> anyhow::Result<Self> {
        anyhow::ensure!(valid(url), "Некорректный адрес");
        let parent = Parent(NonZeroIsize::new(window).ok_or_else(|| anyhow::anyhow!("Нет окна"))?);
        let origin = reqwest::Url::parse(url)?.origin();
        let origin_string = origin.ascii_serialization();
        let (tx, events) = mpsc::sync_channel(128);
        let repaint = ctx.clone();
        let bounds = bounds(ctx.pixels_per_point(), r);
        let script = include_str!("proxy.js")
            .replace("__DESKTOP_THEME__", &web_theme())
            .replace("__APP_ORIGIN__", &json!(origin_string).to_string())
            .replace("__FULL__", if full { "true" } else { "false" });
        let view = wry::WebViewBuilder::new()
            .with_url(url)
            .with_incognito(true)
            .with_devtools(false)
            .with_bounds(bounds)
            .with_general_autofill_enabled(false)
            .with_permission_handler(|_| wry::PermissionResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_navigation_handler(|target| valid(&target))
            .with_initialization_script(script)
            .with_ipc_handler(move |request| {
                if reqwest::Url::parse(&request.uri().to_string())
                    .is_ok_and(|u| u.origin() == origin)
                    && let Some(event) = parse_event(request.body())
                    && tx.try_send(event).is_ok()
                {
                    repaint.request_repaint_of(egui::ViewportId::ROOT);
                }
            })
            .build_as_child(&parent)?;
        Ok(Self {
            view,
            bounds,
            events,
            origin: origin_string,
            cuts: Vec::new(),
            visible: true,
        })
    }
    pub fn emit(&self, name: &str, data: Value) {
        let origin = json!(self.origin);
        let name = json!(name);
        let _ = self.view.evaluate_script(&format!(
            "if(location.origin==={origin}) window.__raReceive?.({name},{data});"
        ));
    }
    pub fn reload(&self) -> wry::Result<()> {
        self.view.reload()
    }
    pub fn layout(
        &mut self,
        scale: f32,
        r: Rect,
        cuts: Vec<Cut>,
        visible: bool,
    ) -> anyhow::Result<()> {
        if visible != self.visible {
            if !visible { let _ = self.view.focus_parent(); }
            self.view.set_visible(visible)?;
            if visible { let _ = self.view.focus(); }
            self.visible = visible;
        }
        let rect = bounds(scale, r);
        if self.bounds == rect && cuts == self.cuts {
            return Ok(());
        }
        if self.bounds != rect {
            self.view.set_bounds(rect)?;
            self.bounds = rect;
        }
        let menu = |items: &[Cut]| items.iter().any(|c| matches!(c, Cut::Menu(_)));
        if menu(&cuts) != menu(&self.cuts) {
            self.emit("host_menu", json!(menu(&cuts)));
        }
        let hwnd = self.view.hwnd().0;
        // SetWindowRgn takes ownership of the final region only if it succeeds.
        unsafe {
            if cuts.is_empty() {
                SetWindowRgn(hwnd, std::ptr::null_mut(), 1);
            } else {
                let region = CreateRectRgn(
                    0,
                    0,
                    (r.width() * scale).ceil() as i32,
                    (r.height() * scale).ceil() as i32,
                );
                anyhow::ensure!(!region.is_null());
                for cut in &cuts {
                    let local = cut.rect().translate(-r.min.to_vec2());
                    let [l, t, w, h] = [local.left(), local.top(), local.right(), local.bottom()]
                        .map(|x| (x * scale).round() as i32);
                    let radius = (12. * scale).round() as i32;
                    let hole = match cut {
                        Cut::Menu(_) => CreateRoundRectRgn(l, t, w + 1, h + 1, radius, radius),
                        Cut::Toast(_) => {
                            let diameter = (16. * scale).round() as i32;
                            CreateRoundRectRgn(l, t, w + 1, h + 1, diameter, diameter)
                        }
                        Cut::Circle(_) => CreateEllipticRgn(l, t, w, h),
                    };
                    if !hole.is_null() {
                        CombineRgn(region, region, hole, RGN_DIFF);
                        DeleteObject(hole);
                    }
                }
                if SetWindowRgn(hwnd, region, 1) == 0 {
                    DeleteObject(region);
                    anyhow::bail!("Не удалось обновить панель");
                }
            }
        }
        self.cuts = cuts;
        Ok(())
    }
}

#[test]
fn only_receive_invoice_slugs_from_mini_apps() {
    assert!(
        matches!(parse_event(r#"["web_app_open_invoice","a_b-9"]"#),Some(Event::Invoice(s)) if s=="a_b-9")
    );
    for invalid in [
        r#"["web_app_open_invoice","a/b"]"#,
        r#"["web_app_open_invoice","a",5]"#,
        r#"["payment_form_submit","token"]"#,
        r#"["web_app_open_invoice",{"slug":"ok","amount":1}]"#,
        r#"["web_app_open_link",{"url":"file:///etc"}]"#,
        r#"["web_app_open_tg_link",{"path_full":"@bad"}]"#,
    ] {
        assert!(parse_event(invalid).is_none());
    }
    assert!(!valid("file:///C:/private"));
    assert!(!valid("https://name@host.test/"));
}
