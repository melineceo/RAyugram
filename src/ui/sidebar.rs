use crate::ui::theme::color as palette_color;
use std::collections::HashMap;

use eframe::egui::{
    Color32, ColorImage, Context, Painter, Pos2, Rect, TextureHandle, TextureOptions, Vec2,
};

use crate::telegram::filters::{ALL_CHATS_FILTER_ID, ChatFilter, FilterKind, FilterRules};

pub const FOLDER_ICON_SIZE: f32 = 36.0;
pub const FOLDER_ICON_TOP: f32 = 6.0;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum FolderIcon {
    Cat,
    Book,
    Money,
    Game,
    Light,
    Like,
    Note,
    Palette,
    Travel,
    Sport,
    Favorite,
    Study,
    Airplane,
    Private,
    Groups,
    All,
    Unread,
    Bots,
    Crown,
    Flower,
    Home,
    Love,
    Mask,
    Party,
    Trade,
    Work,
    Unmuted,
    Channels,
    Custom,
    Setup,
}

struct FolderDefinition {
    icon: FolderIcon,
    emoticon: &'static str,
    name: &'static str,
    bytes: &'static [u8],
    bytes_2x: &'static [u8],
    tabs: &'static [u8],
}

struct FolderTextures {
    normal: TextureHandle,
    active: TextureHandle,
}

pub struct SidebarAssets {
    folders: HashMap<FolderIcon, FolderTextures>,
    edit: TextureHandle,
}

impl SidebarAssets {
    pub fn new(context: &Context) -> Self {
        let folders = FOLDER_DEFINITIONS
            .iter()
            .map(|definition| {
                let textures = FolderTextures {
                    normal: load_folder_texture(
                        context,
                        format!("sidebar-folder-{}-normal", definition.name),
                        definition.bytes,
                        definition.bytes_2x,
                        palette_color("sideBarIconFg"),
                    ),
                    active: load_folder_texture(
                        context,
                        format!("sidebar-folder-{}-active", definition.name),
                        definition.bytes,
                        definition.bytes_2x,
                        palette_color("sideBarIconFgActive"),
                    ),
                };
                (definition.icon, textures)
            })
            .collect();
        let edit = load_folder_texture(
            context,
            "sidebar-edit-folders".to_owned(),
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/folders/folders_edit.png"
            ),
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/folders/folders_edit@2x.png"
            ),
            palette_color("sideBarIconFg"),
        );
        Self { folders, edit }
    }

    pub fn edit_icon(&self) -> &TextureHandle {
        &self.edit
    }

    pub fn folder_icon(&self, filter: &ChatFilter, selected: bool) -> Option<&TextureHandle> {
        self.folders.get(&compute_folder_icon(filter)).map(|icons| {
            if selected {
                &icons.active
            } else {
                &icons.normal
            }
        })
    }
}

pub fn folder_icon_rect(button_rect: Rect) -> Rect {
    Rect::from_center_size(
        Pos2::new(
            button_rect.center().x,
            button_rect.top() + FOLDER_ICON_TOP + FOLDER_ICON_SIZE / 2.0,
        ),
        Vec2::splat(FOLDER_ICON_SIZE),
    )
}

pub fn paint_folder_icon(painter: &Painter, texture: &TextureHandle, button_rect: Rect) {
    painter.image(
        texture.id(),
        folder_icon_rect(button_rect),
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
}

fn compute_folder_icon(filter: &ChatFilter) -> FolderIcon {
    if filter.id == ALL_CHATS_FILTER_ID || matches!(&filter.kind, FilterKind::Default) {
        return FolderIcon::All;
    }
    filter
        .emoticon
        .as_deref()
        .and_then(lookup_emoticon)
        .unwrap_or_else(|| compute_default_folder_icon(filter))
}

fn lookup_emoticon(emoticon: &str) -> Option<FolderIcon> {
    let emoticon = emoticon.trim_end_matches('\u{fe0f}');
    FOLDER_DEFINITIONS
        .iter()
        .find(|definition| definition.emoticon.trim_end_matches('\u{fe0f}') == emoticon)
        .map(|definition| definition.icon)
}

pub(super) fn draft_icon(draft: &crate::telegram::settings_folders::FolderEdit) -> (&'static str,&'static str) {
    use crate::telegram::settings_folders::Membership;
    let icon=if draft.ids(Membership::Include).is_empty() && draft.ids(Membership::Exclude).is_empty() {
        rules_icon(&draft.rules)
    } else { FolderIcon::Custom };
    let title = match icon {
        FolderIcon::Private if draft.rules.non_contacts => "Личные",
        FolderIcon::Private => "Контакты",
        FolderIcon::Groups => "Группы",
        FolderIcon::Channels => "Каналы",
        FolderIcon::Bots => "Боты",
        FolderIcon::Unread => "Новые",
        FolderIcon::Unmuted => "Со звуком",
        _=>"",
    };
    let display = draft.emoticon.as_deref().and_then(lookup_emoticon).unwrap_or(icon);
    (FOLDER_DEFINITIONS.iter().find(|d|d.icon==display).map_or("📁", |d| d.emoticon),title)
}

pub(super) fn tab_icon(ctx: &Context, filter: &ChatFilter) -> Option<TextureHandle> {
    let icon = compute_folder_icon(filter);
    let d = FOLDER_DEFINITIONS.iter().find(|d| d.icon == icon)?;
    Some(super::assets::load_svg_mask(ctx, d.name, d.tabs, 36))
}

pub(super) fn filter_mask(ctx: &Context, filter: &ChatFilter) -> Option<TextureHandle> {
    let icon = compute_folder_icon(filter);
    let index = FOLDER_DEFINITIONS.iter().position(|d| d.icon == icon)?;
    choice_icon(ctx, index).map(|(_, texture)| texture)
}

pub(super) fn draft_texture(ctx:&Context,emoticon:&str)->Option<TextureHandle> {
    let index=FOLDER_DEFINITIONS.iter().position(|d|d.emoticon==emoticon)?;
    choice_icon(ctx,index).map(|(_,t)|t)
}

pub(super) fn choice_icon(ctx:&Context,index:usize)->Option<(&'static str,TextureHandle)> {
    let d=FOLDER_DEFINITIONS.get(index)?;
    let id=eframe::egui::Id::unique(("choose-folder-icon",d.name,ctx.pixels_per_point()>1.));
    let existing=ctx.data(|data| data.get_temp::<TextureHandle>(id));
    let image=existing.unwrap_or_else(||{
        let image=super::assets::load_mask_for_dpr(ctx,d.name,d.bytes,d.bytes_2x);
        ctx.data_mut(|data|data.insert_temp(id,image.clone()));
        image
    });
    Some((d.emoticon,image))
}

fn compute_default_folder_icon(filter: &ChatFilter) -> FolderIcon {
    let FilterKind::Rules(rules) = &filter.kind else {
        return FolderIcon::Custom;
    };
    if !filter.include_peers.is_empty()
        || !filter.exclude_peers.is_empty()
        || !filter.pinned_peers.is_empty()
    {
        return FolderIcon::Custom;
    }

    rules_icon(rules)
}

fn rules_icon(rules:&crate::telegram::filters::FilterRules) -> FolderIcon {
    const CONTACTS: u8 = 1 << 0;
    const NON_CONTACTS: u8 = 1 << 1;
    const GROUPS: u8 = 1 << 2;
    const CHANNELS: u8 = 1 << 3;
    const BOTS: u8 = 1 << 4;

    let types = folder_type_flags(rules);
    if types == 0 {
        return FolderIcon::Custom;
    }
    if types == CONTACTS || types == NON_CONTACTS || types == CONTACTS | NON_CONTACTS {
        return FolderIcon::Private;
    }
    match types {
        GROUPS => return FolderIcon::Groups,
        CHANNELS => return FolderIcon::Channels,
        BOTS => return FolderIcon::Bots,
        _ => {}
    }

    match (rules.exclude_read, rules.exclude_muted) {
        (true, false) => FolderIcon::Unread,
        (false, true) => FolderIcon::Unmuted,
        _ => FolderIcon::Custom,
    }
}

fn folder_type_flags(rules: &FilterRules) -> u8 {
    u8::from(rules.contacts)
        | (u8::from(rules.non_contacts) << 1)
        | (u8::from(rules.groups) << 2)
        | (u8::from(rules.broadcasts) << 3)
        | (u8::from(rules.bots) << 4)
}

fn load_folder_texture(
    context: &Context,
    name: String,
    bytes: &[u8],
    bytes_2x: &[u8],
    color: Color32,
) -> TextureHandle {
    let bytes = if context.pixels_per_point() > 1.0 {
        bytes_2x
    } else {
        bytes
    };
    let mut image = image::load_from_memory(bytes)
        .expect("embedded Telegram folder icon must decode")
        .into_rgba8();
    for pixel in image.pixels_mut() {
        let opacity = (u16::from(pixel[0]) * u16::from(pixel[3]) / 255) as u8;
        *pixel = image::Rgba([color.r(), color.g(), color.b(), opacity]);
    }
    let size = [image.width() as usize, image.height() as usize];
    let image = ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    context.load_texture(name, image, TextureOptions::LINEAR)
}

macro_rules! folder_definitions {
    ($($icon:ident => ($emoticon:literal, $name:literal)),+ $(,)?) => {
        &[
            $(
                FolderDefinition {
                    icon: FolderIcon::$icon,
                    emoticon: $emoticon,
                    name: $name,
                    bytes: include_bytes!(concat!(
                        "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/folders/",
                        $name,
                        ".png"
                    )),
                    tabs: include_bytes!(concat!(
                        "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/folders/svg/",
                        $name, ".svg"
                    )),
                    bytes_2x: include_bytes!(concat!(
                        "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/folders/",
                        $name,
                        "@2x.png"
                    )),
                },
            )+
        ]
    };
}

static FOLDER_DEFINITIONS: &[FolderDefinition] = folder_definitions! {
    Cat => ("🐱", "folders_cat"),
    Book => ("📕", "folders_book"),
    Money => ("💰", "folders_money"),
    Game => ("🎮", "folders_game"),
    Light => ("💡", "folders_light"),
    Like => ("👌", "folders_like"),
    Note => ("🎵", "folders_note"),
    Palette => ("🎨", "folders_palette"),
    Travel => ("✈️", "folders_travel"),
    Sport => ("⚽️", "folders_sport"),
    Favorite => ("⭐", "folders_favorite"),
    Study => ("🎓", "folders_study"),
    Airplane => ("🛫", "folders_airplane"),
    Private => ("👤", "folders_private"),
    Groups => ("👥", "folders_group"),
    All => ("💬", "folders_all"),
    Unread => ("✅", "folders_unread"),
    Bots => ("🤖", "folders_bots"),
    Crown => ("👑", "folders_crown"),
    Flower => ("🌹", "folders_flower"),
    Home => ("🏠", "folders_home"),
    Love => ("❤", "folders_love"),
    Mask => ("🎭", "folders_mask"),
    Party => ("🍸", "folders_party"),
    Trade => ("📈", "folders_trade"),
    Work => ("💼", "folders_work"),
    Unmuted => ("🔔", "folders_unmuted"),
    Channels => ("📢", "folders_channels"),
    Custom => ("📁", "folders_custom"),
    Setup => ("📋", "folders_setup"),
};
