mod app;
mod ayu;
mod chat_ordering;
mod config;
mod crash;
#[cfg(windows)]
mod desktop;
mod media;
mod model;
mod reactions;
mod security;
mod storage;
mod telegram;
mod text;
mod ui;

use app::accounts::Application;
use eframe::egui;

fn main() -> Result<(), eframe::Error> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "rayugram=info,grammers=warn".into()),
        )
        .with_target(false)
        .init();

    #[cfg(windows)]
    let Some(instance) = desktop::Instance::start(
        &config::AppPaths::discover().map_err(|e|eframe::Error::AppCreation(e.into()))?,
    ).map_err(|e|eframe::Error::AppCreation(e.into()))? else{return Ok(())};

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RAyugram")
            .with_decorations(true)
            .with_inner_size([
                ui::window::WINDOW_DEFAULT_WIDTH,
                ui::window::WINDOW_DEFAULT_HEIGHT + ui::window::CAPTION_HEIGHT,
            ])
            .with_min_inner_size([
                ui::window::WINDOW_MIN_WIDTH,
                ui::window::WINDOW_MIN_HEIGHT + ui::window::CAPTION_HEIGHT,
            ])
            .with_icon(ui::app_icon()),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        "RAyugram",
        options,
        Box::new(move |creation_context| Ok(Box::new(Application::new(
            &creation_context.egui_ctx,
            #[cfg(windows)] instance,
        )?))),
    )?;
    if ui::language::restart_requested() {
        // run_native has already released the single-instance guard and
        // flushed the account sessions. Do not replay files or protocol URLs.
        std::process::Command::new(std::env::current_exe()
            .map_err(|e|eframe::Error::AppCreation(e.into()))?)
            .spawn().map_err(|e|eframe::Error::AppCreation(e.into()))?;
    }
    Ok(())
}
