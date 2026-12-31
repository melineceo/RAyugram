//! Group icons in the Windows executable, in the same order as the picker.
//! The shell's IconLocation uses zero-based indices. Keep the default first.
pub const DEFAULT_ICO: &str = "assets/brand/cosmos/07-veil-andromeda.ico";

macro_rules! upstream {
    ($key:literal) => {
        concat!(
            ".upstream/AyuGramDesktop/Telegram/Resources/art/ayu/",
            $key,
            "/app_icon.ico"
        )
    };
}

pub const WINDOWS_ICONS: &[(&str, &str)] = &[
    ("default", DEFAULT_ICO),
    ("alt", upstream!("alt")),
    ("discord", upstream!("discord")),
    ("spotify", upstream!("spotify")),
    ("extera", upstream!("extera")),
    ("nothing", upstream!("nothing")),
    ("bard", upstream!("bard")),
    ("yaplus", upstream!("yaplus")),
    ("win95", upstream!("win95")),
    ("chibi", upstream!("chibi")),
    ("chibi2", upstream!("chibi2")),
    ("extera2", upstream!("extera2")),
    ("orbit", "assets/brand/RAyugram.ico"),
    ("ayugram", upstream!("default")),
];
