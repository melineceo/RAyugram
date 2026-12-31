use std::{env, error::Error, path::Path};
#[path = "src/ui/theme/build_palette.rs"]
mod build_palette;
#[path = "src/ui/emoji/build_sprites.rs"]
mod build_sprites;
#[path = "src/ui/app_icons/catalog.rs"]
mod icon_catalog;

// Shell, Explorer and Task Manager read the PE resources before winit
// creates a window. Keep the file version in sync with the About dialog.
fn windows_resources() -> Result<(), Box<dyn Error>> {
    use std::fmt::Write;
    println!("cargo:rerun-if-changed=src/ui/app_icons/catalog.rs");
    let mut icons = String::new();
    for (index, (_, path)) in icon_catalog::WINDOWS_ICONS.iter().enumerate() {
        println!("cargo:rerun-if-changed={path}");
        writeln!(icons, "{} ICON \"{path}\"", index + 1)?;
    }
    println!("cargo:rerun-if-changed=assets/brand/rayugram.rc.in");
    let rc = Path::new(&env::var("OUT_DIR")?).join("rayugram.rc");
    let script = format!(
        include_str!("assets/brand/rayugram.rc.in"),
        icons = icons,
        major = env!("CARGO_PKG_VERSION_MAJOR").parse::<u16>()?,
        minor = env!("CARGO_PKG_VERSION_MINOR").parse::<u16>()?,
        patch = env!("CARGO_PKG_VERSION_PATCH").parse::<u16>()?,
        version = env!("CARGO_PKG_VERSION"),
    );
    std::fs::write(&rc, script)?;
    embed_resource::compile_for(&rc, ["rayugram"], embed_resource::NONE)
        .manifest_required()
        .map_err(|err| format!("Windows icon and version resources: {err:?}"))?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        windows_resources()?;
    }
    // Unoptimized UI and protocol frames can exceed the default MSVC main stack.
    // Reserve address space for debug runs only. Windows commits pages on demand.
    if env::var("PROFILE").as_deref() == Ok("debug")
        && env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        println!("cargo:rustc-link-arg-bin=rayugram=/STACK:16777216");
    }
    build_palette::generate()?;
    build_sprites::generate()?;
    println!("cargo:rustc-check-cfg=cfg(rayugram_release_input)");
    println!("cargo:rerun-if-env-changed=RAYUGRAM_RELEASE_INPUT");
    if let Some(input) = env::var_os("RAYUGRAM_RELEASE_INPUT") {
        // The release tool holds this file open only while compiling. Never put its
        // contents in build-script output, compiler arguments or Cargo's env cache.
        let input = Path::new(&input);
        if !input.is_absolute() || !input.is_file() {
            return Err("Release input is unavailable".into());
        }
        println!("cargo:rustc-cfg=rayugram_release_input");
        return Ok(());
    }
    println!("cargo:rerun-if-changed=.env");
    println!("cargo:rerun-if-env-changed=RAYUGRAM_API_ID");
    println!("cargo:rerun-if-env-changed=RAYUGRAM_API_HASH");
    if Path::new(".env").exists() {
        for entry in dotenvy::from_path_iter(".env")? {
            let Ok((key, value)) = entry else {
                eprintln!("Не удалось разобрать одну из строк .env");
                continue;
            };
            if matches!(key.as_str(), "RAYUGRAM_API_ID" | "RAYUGRAM_API_HASH") {
                println!("cargo:rustc-env={key}={value}");
            }
        }
    }
    for key in ["RAYUGRAM_API_ID", "RAYUGRAM_API_HASH"] {
        if let Ok(value) = env::var(key) {
            println!("cargo:rustc-env={key}={value}");
        }
    }
    Ok(())
}
