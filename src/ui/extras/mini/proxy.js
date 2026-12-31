// Only the top-level app may talk to the host. Never expose the launch URL to frames.
if (window === window.top && location.origin === __APP_ORIGIN__) {
    const theme = __DESKTOP_THEME__;
    let fullscreen = __FULL__, menu = false;
    const send = (type, args = {}) => window.ipc.postMessage(JSON.stringify([type, args]));
    const receive = (type, data) => window.Telegram?.WebView?.receiveEvent(type, data);
    const viewport = () => receive("viewport_changed", {
        height: window.innerHeight, is_state_stable: true, is_expanded: true
    });
    const safe = (content) => receive(content ? "content_safe_area_changed" : "safe_area_changed", {
        top: content && fullscreen ? 56 : 0, bottom: 0, left: 0, right: 0
    });
    window.__raReceive = (type, data) => {
        if (type === "host_menu") { menu = data; return; }
        if (type === "fullscreen_changed") fullscreen = data.is_fullscreen;
        receive(type, data);
        if (type === "fullscreen_changed") { safe(true); viewport(); }
    };
    window.addEventListener("resize", viewport);
    window.addEventListener("pointerdown", e => {
        if (menu) {
            e.preventDefault();
            e.stopImmediatePropagation();
            send("host_dismiss");
        }
    }, true);
    window.addEventListener("keydown", e => {
        if (e.key === "Escape" || e.key === "F5" || (e.ctrlKey && e.key === "r")) {
            e.preventDefault();
            e.stopImmediatePropagation();
            if (!e.repeat) send(e.key === "Escape" ? "host_escape" : "host_reload");
        }
    }, true);
    window.TelegramWebviewProxy = { postEvent(type, data) {
        let args;
        try { args = typeof data === "string" && data ? JSON.parse(data) : data || {}; }
        catch { return; }
        switch (type) {
        case "web_app_request_viewport":
        case "web_app_expand": viewport(); break;
        case "web_app_request_theme": receive("theme_changed", {theme_params:theme}); break;
        case "web_app_request_safe_area": safe(false); break;
        case "web_app_request_content_safe_area": safe(true); break;
        case "web_app_open_invoice": if (typeof args?.slug === "string") send(type, args.slug); break;
        case "web_app_open_link":
        case "web_app_open_tg_link": if (navigator.userActivation.isActive) send(type, args); break;
        default: if (typeof type === "string" && type.startsWith("web_app_")) send(type, args);
        }
    }};
}
