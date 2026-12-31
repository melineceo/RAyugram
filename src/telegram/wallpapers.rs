pub(crate) mod render;
use super::media::ThumbnailLadder;
use anyhow::{Result, ensure};
use grammers_client::{
    Client,
    media::{Document, Downloadable},
};
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Paper {
    pub id: i64,
    pub access_hash: Option<i64>,
    pub slug: String,
    pub server_settings: Option<tl::enums::WallPaperSettings>,
    pub pattern: bool,
    pub dark: bool,
    pub blurred: bool,
    pub colors: Vec<i32>,
    pub rotation: i32,
    pub intensity: i32,
    pub document: Option<Document>,
}
impl Paper {
    pub fn share_url(&self, blurred: bool) -> Option<String> {
        if self.slug.is_empty() {
            return None;
        }
        let mut params = Vec::new();
        if self.pattern {
            if !self.colors.is_empty() {
                params.push(format!(
                    "bg_color={}",
                    self.colors
                        .iter()
                        .map(|c| format!("{:06x}", c & 0xffffff))
                        .collect::<Vec<_>>()
                        .join(if self.colors.len() > 2 { "~" } else { "-" })
                ));
            }
            if self.intensity != 0 {
                params.push(format!("intensity={}", self.intensity));
            }
        }
        if self.rotation != 0 && self.colors.len() == 2 {
            params.push(format!("rotation={}", self.rotation));
        }
        if blurred {
            params.push("mode=blur".into());
        }
        Some(format!(
            "https://t.me/bg/{}{}{}",
            self.slug,
            if params.is_empty() { "" } else { "?" },
            params.join("&")
        ))
    }
    pub fn install_request(&self, blur: bool) -> tl::functions::account::InstallWallPaper {
        let wallpaper = match self.access_hash {
            Some(access_hash) => tl::types::InputWallPaper {
                id: self.id,
                access_hash,
            }
            .into(),
            None => tl::types::InputWallPaperNoFile { id: self.id }.into(),
        };
        let mut settings = match &self.server_settings {
            Some(tl::enums::WallPaperSettings::Settings(s)) => s.clone(),
            None => tl::types::WallPaperSettings {
                blur: false,
                motion: false,
                background_color: None,
                second_background_color: None,
                third_background_color: None,
                fourth_background_color: None,
                intensity: None,
                rotation: None,
                emoticon: None,
            },
        };
        settings.blur = blur;
        tl::functions::account::InstallWallPaper {
            wallpaper,
            settings: settings.into(),
        }
    }
    pub(crate) fn from_raw(raw: tl::enums::WallPaper) -> Option<Self> {
        let dark = raw.dark();
        let (access_hash, slug) = match &raw {
            tl::enums::WallPaper::Paper(p) => (Some(p.access_hash), p.slug.clone()),
            _ => (None, String::new()),
        };
        let (id, pattern, doc, settings) = match raw {
            tl::enums::WallPaper::Paper(p) => (p.id, p.pattern, Some(p.document), p.settings),
            tl::enums::WallPaper::NoFile(p) => (p.id, false, None, p.settings),
        };
        let mut paper = Self {
            id,
            access_hash,
            slug,
            server_settings: settings.clone(),
            pattern,
            dark,
            blurred: false,
            colors: vec![],
            rotation: 0,
            intensity: 50,
            document: doc.map(super::media::from_raw_document),
        };
        if let Some(tl::enums::WallPaperSettings::Settings(s)) = settings {
            paper.colors = [
                s.background_color,
                s.second_background_color,
                s.third_background_color,
                s.fourth_background_color,
            ]
            .into_iter()
            .flatten()
            .collect();
            paper.rotation = if paper.colors.len() < 3 {
                s.rotation.unwrap_or(0)
            } else {
                0
            };
            paper.intensity = s.intensity.unwrap_or(50);
            paper.blurred = s.blur;
        }
        (paper.document.is_some() || !paper.colors.is_empty()).then_some(paper)
    }
}

#[derive(Clone, Debug)]
pub struct ChatTheme {
    pub emoji: String,
    pub paper: Option<Paper>,
    pub sent: Vec<i32>,
}

#[derive(Clone, Debug)]
pub struct ChatAppearance {
    pub peer: ChatAppearancePeer,
    pub themes: Vec<ChatTheme>,
    pub selected: Option<String>,
    pub wallpaper: Option<i64>,
    pub custom_document: bool,
    pub suppress_custom: bool,
    pub image: Option<render::Rendered>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ChatAppearancePeer {
    pub inaccessible: bool,
    pub requires_premium: bool,
    pub has_appearance: bool,
    pub protection: ContentProtection,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContentProtection {
    #[default]
    Off,
    Own,
    Peer,
}

impl From<&tl::types::UserFull> for ContentProtection {
    fn from(user: &tl::types::UserFull) -> Self {
        if user.noforwards_peer_enabled {
            Self::Peer
        } else if user.noforwards_my_enabled {
            Self::Own
        } else {
            Self::Off
        }
    }
}

pub(super) async fn full_user(
    client: &Client,
    peer: PeerRef,
) -> Result<tl::types::users::UserFull> {
    let tl::enums::users::UserFull::Full(result) = client
        .invoke(&tl::functions::users::GetFullUser { id: peer.into() })
        .await?;
    Ok(result)
}

#[derive(Clone, Debug)]
pub enum ChatSelection {
    Theme(Option<String>),
    Wallpaper(Option<Paper>, bool),
    File(Arc<image::RgbaImage>, bool),
}

/// The QR palette picker uses the light variant, even for night windows.
/// Keep the server order and only include four-colour papers.
pub(super) async fn qr_palettes(client: &Client) -> Result<Vec<[[u8; 3]; 4]>> {
    use tl::enums as e;
    let e::account::Themes::Themes(reply) = client
        .invoke(&tl::functions::account::GetChatThemes { hash: 0 })
        .await?
    else {
        return Ok(Vec::new());
    };
    Ok(reply
        .themes
        .into_iter()
        .filter_map(|e::Theme::Theme(theme)| {
            let setting = theme
                .settings?
                .into_iter()
                .map(|e::ThemeSettings::Settings(s)| s)
                .find(|s| !matches!(s.base_theme, e::BaseTheme::Night | e::BaseTheme::Tinted))?;
            let paper = Paper::from_raw(setting.wallpaper?)?;
            let colors: [i32; 4] = paper.colors.try_into().ok()?;
            Some(colors.map(|n| [(n >> 16) as u8, (n >> 8) as u8, n as u8]))
        })
        .collect())
}

fn paper_emoji(raw: &tl::enums::WallPaper) -> Option<&str> {
    use tl::enums::{WallPaper, WallPaperSettings};
    let WallPaperSettings::Settings(settings) = match raw {
        WallPaper::Paper(p) => p.settings.as_ref(),
        WallPaper::NoFile(p) => p.settings.as_ref(),
    }?;
    settings.emoticon.as_deref().filter(|s| !s.is_empty())
}

/// Window::WallPaperResolved first resolves a paper containing just a theme
/// emoji. Only a document from the per-chat override can be suppressed; a
/// theme's own wallpaper and palette remain active.
fn active_paper(
    raw: Option<tl::enums::WallPaper>,
    themes: &[ChatTheme],
    selected: Option<&str>,
    suppress: bool,
) -> (Option<Paper>, bool) {
    let by_theme = |name: &str| {
        themes
            .iter()
            .find(|theme| theme.emoji == name)
            .and_then(|theme| theme.paper.clone())
    };
    let peer = raw.and_then(|p| match paper_emoji(&p) {
        Some(id) => by_theme(id),
        None => Paper::from_raw(p),
    });
    let document = peer.as_ref().is_some_and(|p| p.document.is_some());
    (
        peer.filter(|_| !suppress || !document)
            .or_else(|| selected.and_then(by_theme)),
        document,
    )
}

pub async fn chat_appearance(
    client: &Client,
    peer: PeerRef,
    dark: bool,
    catalog: bool,
    suppress_custom: bool,
) -> Result<ChatAppearance> {
    use tl::{enums as e, functions as f};
    let result = full_user(client, peer).await?;
    let e::UserFull::Full(user) = result.full_user;
    let inaccessible = result.users.iter().any(|account| match account {
        e::User::User(account) => account.id == user.id && account.deleted,
        e::User::Empty(account) => account.id == user.id,
    });
    let peer = ChatAppearancePeer {
        inaccessible,
        requires_premium: user.contact_require_premium,
        has_appearance: user.wallpaper.is_some() || user.theme.is_some(),
        protection: ContentProtection::from(&user),
    };
    let selected = match user.theme {
        Some(e::ChatTheme::Theme(theme)) => Some(theme.emoticon),
        _ => None,
    };
    let mut themes = Vec::new();
    if catalog || selected.is_some() || user.wallpaper.as_ref().and_then(paper_emoji).is_some() {
        if let e::account::Themes::Themes(list) = client
            .invoke(&f::account::GetChatThemes { hash: 0 })
            .await?
        {
            for e::Theme::Theme(theme) in list.themes {
                let Some(emoji) = theme.emoticon else {
                    continue;
                };
                let settings = theme.settings.unwrap_or_default();
                let choose = settings
                    .iter()
                    .map(|e::ThemeSettings::Settings(setting)| setting)
                    .find(|settings| {
                        matches!(
                            settings.base_theme,
                            e::BaseTheme::Night | e::BaseTheme::Tinted
                        ) == dark
                    })
                    .or_else(|| {
                        settings
                            .first()
                            .map(|e::ThemeSettings::Settings(setting)| setting)
                    });
                let Some(setting) = choose else { continue };
                themes.push(ChatTheme {
                    emoji,
                    paper: setting.wallpaper.clone().and_then(Paper::from_raw),
                    sent: setting.message_colors.clone().unwrap_or_else(|| {
                        vec![setting.outbox_accent_color.unwrap_or(setting.accent_color)]
                    }),
                });
            }
        }
    }
    let wallpaper = user.wallpaper.as_ref().map(|p| p.id());
    let (paper, custom_document) = active_paper(
        user.wallpaper,
        &themes,
        selected.as_deref(),
        suppress_custom,
    );
    let image = if let Some(paper) = paper {
        let blur = paper.blurred;
        image(client, paper, false).await.ok().map(|mut data| {
            if blur && data.gradient.is_none() {
                data.bitmap = Arc::new(render::blur(&data.bitmap));
            }
            data
        })
    } else {
        None
    };
    Ok(ChatAppearance {
        peer,
        themes,
        selected,
        wallpaper,
        custom_document,
        suppress_custom,
        image,
    })
}

pub async fn set_chat_appearance(
    client: &Client,
    peer: PeerRef,
    selection: ChatSelection,
) -> Result<()> {
    use tl::{functions as f, types as t};
    let request = match selection {
        ChatSelection::Theme(value) => {
            let theme = t::InputChatTheme {
                emoticon: value.unwrap_or_default(),
            }
            .into();
            client
                .invoke(&f::messages::SetChatTheme {
                    peer: peer.into(),
                    theme,
                })
                .await?;
            None
        }
        ChatSelection::Wallpaper(paper, blurred) => {
            paper.map(|paper| paper.install_request(blurred))
        }
        ChatSelection::File(bitmap, blur) => {
            let settings = t::WallPaperSettings {
                blur,
                motion: false,
                background_color: None,
                second_background_color: None,
                third_background_color: None,
                fourth_background_color: None,
                intensity: None,
                rotation: None,
                emoticon: None,
            };
            let jpeg = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
                let mut out = Vec::new();
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 87).encode_image(
                    &image::DynamicImage::ImageRgba8(Arc::unwrap_or_clone(bitmap)),
                )?;
                Ok(out)
            })
            .await??;
            let size = jpeg.len();
            let file = client
                .upload_stream(
                    &mut std::io::Cursor::new(jpeg),
                    size,
                    "wallpaper.jpg".into(),
                )
                .await?;
            let uploaded = client
                .invoke(&f::account::UploadWallPaper {
                    for_chat: true,
                    file: file.raw,
                    mime_type: "image/jpeg".into(),
                    settings: settings.into(),
                })
                .await?;
            Some(
                Paper::from_raw(uploaded)
                    .ok_or_else(|| anyhow::anyhow!("Telegram не вернул данные обоев"))?
                    .install_request(blur),
            )
        }
    };
    let (wallpaper, settings) = request.map_or((None, None), |request| {
        (Some(request.wallpaper), Some(request.settings))
    });
    client
        .invoke(&f::messages::SetChatWallPaper {
            for_both: false,
            revert: false,
            peer: peer.into(),
            wallpaper,
            settings,
            id: None,
        })
        .await?;
    Ok(())
}
pub async fn list(client: &Client) -> Result<Vec<Paper>> {
    let response = client
        .invoke(&tl::functions::account::GetWallPapers { hash: 0 })
        .await?;
    let papers = match response {
        tl::enums::account::WallPapers::Papers(p) => p.wallpapers,
        _ => vec![],
    };
    Ok(papers.into_iter().filter_map(Paper::from_raw).collect())
}

async fn bytes(client: &Client, item: &impl Downloadable) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut iter = client.iter_download(item);
    while let Some(chunk) = iter.next().await? {
        ensure!(
            out.len() + chunk.len() <= 32 * 1024 * 1024,
            "Изображение слишком велико"
        );
        out.extend(chunk);
    }
    Ok(out)
}
pub async fn image(client: &Client, paper: Paper, small: bool) -> Result<render::Rendered> {
    let data = if let Some(doc) = &paper.document {
        let ladder = ThumbnailLadder::from_document(doc, 193);
        if small && let Some(thumb) = ladder.preferred_image() {
            Some(bytes(client, &thumb.source).await?)
        } else {
            Some(bytes(client, doc).await?)
        }
    } else {
        None
    };
    tokio::task::spawn_blocking(move || render::prepare(&paper, data, small)).await?
}

#[test]
fn custom_paper_switch_resolves_emoji_and_keeps_themes() {
    use tl::types as t;
    let raw: tl::enums::WallPaper = (t::WallPaper {
        id: 7,
        creator: Default::default(),
        default: Default::default(),
        pattern: Default::default(),
        dark: Default::default(),
        access_hash: Default::default(),
        slug: Default::default(),
        document: t::DocumentEmpty { id: 1 }.into(),
        settings: Default::default(),
    })
    .into();
    let theme = ChatTheme {
        emoji: "🌸".into(),
        paper: Some(Paper {
            id: 9,
            ..Paper::from_raw(raw.clone()).unwrap()
        }),
        sent: vec![0x123456],
    };
    let which = |paper: Option<tl::enums::WallPaper>, selected: Option<&str>, suppress| {
        let (chosen, custom_document) =
            active_paper(paper, std::slice::from_ref(&theme), selected, suppress);
        (chosen.map(|p| p.id), custom_document)
    };
    assert_eq!(which(Some(raw.clone()), None, true), (None, true));
    assert_eq!(which(Some(raw.clone()), Some("🌸"), true), (Some(9), true));
    assert_eq!(which(Some(raw), Some("🌸"), false), (Some(7), true));
    assert_eq!(which(None, Some("🌸"), true), (Some(9), false));
    let emoji: tl::enums::WallPaper = (t::WallPaperNoFile {
        id: 6,
        default: Default::default(),
        dark: Default::default(),
        settings: Some(
            (t::WallPaperSettings {
                blur: Default::default(),
                motion: Default::default(),
                background_color: Default::default(),
                second_background_color: Default::default(),
                third_background_color: Default::default(),
                fourth_background_color: Default::default(),
                intensity: Default::default(),
                rotation: Default::default(),
                emoticon: Some("🌸".into()),
            })
            .into(),
        ),
    })
    .into();
    assert_eq!(which(Some(emoji.clone()), None, false), (Some(9), true));
    assert_eq!(which(Some(emoji), None, true), (None, true));
}
