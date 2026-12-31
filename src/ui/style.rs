#![allow(dead_code)]

use eframe::egui::{self, Color32, FontId, Painter, Pos2, Rect, Response, TextureHandle, Vec2};

use crate::ui::{Assets, paint_icon};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InteractionState {
    pub hovered: bool,
    pub pressed: bool,
    pub selected: bool,
    pub enabled: bool,
    pub focused: bool,
}

impl InteractionState {
    pub const fn normal() -> Self {
        Self {
            hovered: false,
            pressed: false,
            selected: false,
            enabled: true,
            focused: false,
        }
    }

    pub const fn disabled() -> Self {
        Self {
            enabled: false,
            ..Self::normal()
        }
    }

    pub fn from_response(response: &Response, selected: bool) -> Self {
        Self {
            hovered: response.hovered(),
            pressed: response.is_pointer_button_down_on(),
            selected,
            enabled: response.enabled(),
            focused: response.has_focus(),
        }
    }

    pub const fn hovered() -> Self {
        Self {
            hovered: true,
            ..Self::normal()
        }
    }

    pub const fn pressed() -> Self {
        Self {
            pressed: true,
            ..Self::normal()
        }
    }

    pub const fn selected() -> Self {
        Self {
            selected: true,
            ..Self::normal()
        }
    }

    pub const fn active(self) -> bool {
        self.enabled && (self.hovered || self.pressed || self.selected || self.focused)
    }
}

impl Default for InteractionState {
    fn default() -> Self {
        Self::normal()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StateColors {
    pub background: Color32,
    pub foreground: Color32,
    pub secondary: Color32,
    pub icon: Color32,
}

/// Night palette verbatim.
///
/// Values are taken from `.upstream/themes/night/colors.tdesktop-theme`; a
/// missing entry there falls back to `.upstream/.../lib_ui/ui/colors.palette`
/// and to `ui/chat/chat.style`, `dialogs/dialogs.style`,
/// `window/window.style`, `ui/widgets/widgets.style`.
///
/// Every colour below is stored **unmultiplied** (straight alpha), exactly like
/// the `#rrggbbaa` literals upstream, so `Color32::from_rgba_unmultiplied` is
/// the only correct constructor for translucent entries.
pub mod colors {
    use eframe::egui::Color32;

    const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
        Color32::from_rgb(r, g, b)
    }

    const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
        // Straight (non-premultiplied) alpha, exactly like Qt's `#rrggbbaa`.
        Color32::from_rgba_unmultiplied_const(r, g, b, a)
    }

    // window
    pub const WINDOW_BG: Color32 = rgb(0x17, 0x21, 0x2b); // #17212b
    pub const WINDOW_FG: Color32 = rgb(0xf5, 0xf5, 0xf5); // #f5f5f5
    pub const WINDOW_BG_OVER: Color32 = rgb(0x23, 0x2e, 0x3c); // #232e3c
    pub const WINDOW_BG_RIPPLE: Color32 = rgb(0x24, 0x30, 0x3d); // #24303d
    pub const WINDOW_FG_OVER: Color32 = rgb(0xe9, 0xec, 0xf0); // #e9ecf0
    pub const WINDOW_SUB_TEXT_FG: Color32 = rgb(0x70, 0x84, 0x99); // #708499
    pub const WINDOW_SUB_TEXT_FG_OVER: Color32 = rgb(0x7c, 0x90, 0xa4); // #7c90a4
    pub const WINDOW_BOLD_FG: Color32 = rgb(0xe9, 0xe8, 0xe8); // #e9e8e8
    pub const WINDOW_BOLD_FG_OVER: Color32 = rgb(0xe9, 0xe9, 0xe9); // #e9e9e9
    pub const WINDOW_BG_ACTIVE: Color32 = rgb(0x52, 0x88, 0xc1); // #5288c1
    pub const WINDOW_FG_ACTIVE: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff
    pub const WINDOW_ACTIVE_TEXT_FG: Color32 = rgb(0x6a, 0xb3, 0xf3); // #6ab3f3
    pub const WINDOW_SHADOW_FG: Color32 = rgb(0x00, 0x00, 0x00); // #000000
    pub const SHADOW_FG: Color32 = rgba(0x04, 0x08, 0x0e, 0x56); // #04080e56

    // buttons
    pub const ACTIVE_BUTTON_BG: Color32 = rgb(0x2f, 0x6e, 0xa5); // #2f6ea5
    pub const ACTIVE_BUTTON_BG_OVER: Color32 = rgb(0x34, 0x76, 0xab); // #3476ab
    pub const ACTIVE_BUTTON_BG_RIPPLE: Color32 = rgb(0x3b, 0x7c, 0xb1); // #3b7cb1
    pub const ACTIVE_BUTTON_FG: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff
    pub const ACTIVE_BUTTON_SECONDARY_FG: Color32 = rgb(0x9a, 0xbf, 0xe7); // #9abfe7
    pub const ACTIVE_LINE_FG: Color32 = rgb(0x63, 0x96, 0xcb); // #6396cb
    pub const ACTIVE_LINE_FG_ERROR: Color32 = rgb(0xef, 0x59, 0x59); // #ef5959
    pub const LIGHT_BUTTON_BG: Color32 = rgb(0x17, 0x21, 0x2b); // #17212b
    pub const LIGHT_BUTTON_BG_OVER: Color32 = rgb(0x1d, 0x2a, 0x39); // #1d2a39
    pub const LIGHT_BUTTON_BG_RIPPLE: Color32 = rgb(0x22, 0x31, 0x43); // #223143
    pub const LIGHT_BUTTON_FG: Color32 = rgb(0x6a, 0xb2, 0xf2); // #6ab2f2
    pub const ATTENTION_BUTTON_FG: Color32 = rgb(0xec, 0x39, 0x42); // #ec3942
    pub const ATTENTION_BUTTON_BG_OVER: Color32 = rgba(0x59, 0x2a, 0x2a, 0x64); // #592a2a64
    pub const ATTENTION_BUTTON_BG_RIPPLE: Color32 = rgba(0x68, 0x32, 0x32, 0x64); // #68323264

    // menu
    pub const MENU_BG: Color32 = rgb(0x17, 0x21, 0x2b); // #17212b
    pub const MENU_BG_OVER: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff (night override)
    pub const MENU_BG_RIPPLE: Color32 = rgb(0x1f, 0x29, 0x34); // #1f2934
    pub const MENU_ICON_FG: Color32 = rgb(0x6c, 0x78, 0x83); // #6c7883
    pub const MENU_ICON_FG_OVER: Color32 = rgb(0xdc, 0xdc, 0xdc); // #dcdcdc
    pub const MENU_FG_DISABLED: Color32 = rgb(0x3d, 0x4e, 0x5c); // #3d4e5c
    pub const MENU_SEPARATOR_FG: Color32 = rgb(0x23, 0x2f, 0x39); // #232f39
    pub const MENU_SUBMENU_ARROW_FG: Color32 = rgb(0x63, 0x7c, 0x95); // #637c95

    // scroll bars (`ui/widgets/widgets.style: defaultScrollArea`)
    pub const SCROLL_BAR_BG: Color32 = rgba(0xff, 0xff, 0xff, 0x53); // #ffffff53
    pub const SCROLL_BAR_BG_OVER: Color32 = rgba(0xff, 0xff, 0xff, 0x7a); // #ffffff7a
    pub const SCROLL_BG: Color32 = rgba(0xff, 0xff, 0xff, 0x1a); // #ffffff1a
    pub const SCROLL_BG_OVER: Color32 = rgba(0xff, 0xff, 0xff, 0x2c); // #ffffff2c

    // inputs, checkboxes, sliders, tooltips
    pub const PLACEHOLDER_FG: Color32 = rgb(0x6d, 0x78, 0x83); // #6d7883
    pub const PLACEHOLDER_FG_ACTIVE: Color32 = rgb(0x4f, 0x5b, 0x67); // #4f5b67
    pub const INPUT_BORDER_FG: Color32 = rgb(0x31, 0x3c, 0x49); // #313c49
    pub const FILTER_INPUT_BORDER_FG: Color32 = rgb(0x24, 0x2f, 0x3d); // #242f3d
    pub const FILTER_INPUT_INACTIVE_BG: Color32 = rgb(0x24, 0x2f, 0x3d); // #242f3d
    pub const FILTER_INPUT_ACTIVE_BG: Color32 = rgb(0x24, 0x2f, 0x3d); // #242f3d
    pub const CHECKBOX_FG: Color32 = rgb(0x4f, 0x62, 0x76); // #4f6276
    pub const SLIDER_BG_INACTIVE: Color32 = rgb(0x36, 0x45, 0x54); // #364554
    pub const SLIDER_BG_ACTIVE: Color32 = rgb(0x4a, 0x81, 0xbc); // #4a81bc
    pub const TOOLTIP_BG: Color32 = rgb(0x16, 0x22, 0x2d); // #16222d
    pub const TOOLTIP_FG: Color32 = rgb(0xd4, 0xe0, 0xea); // #d4e0ea
    pub const TOOLTIP_BORDER_FG: Color32 = rgb(0x16, 0x22, 0x2d); // #16222d

    // custom window title (Windows)
    pub const TITLE_BG: Color32 = rgb(0x1f, 0x29, 0x36); // #1f2936
    pub const TITLE_BG_ACTIVE: Color32 = rgb(0x24, 0x2f, 0x3d); // #242f3d
    pub const TITLE_FG: Color32 = rgb(0x6a, 0x76, 0x80); // #6a7680
    pub const TITLE_FG_ACTIVE: Color32 = rgb(0x91, 0xa3, 0xb3); // #91a3b3
    pub const TITLE_BUTTON_FG: Color32 = rgb(0x57, 0x66, 0x73); // #576673
    pub const TITLE_BUTTON_FG_OVER: Color32 = rgb(0xe0, 0xe0, 0xe0); // #e0e0e0

    // toast
    pub const TOAST_BG: Color32 = rgba(0x00, 0x00, 0x00, 0xb2); // #000000b2
    pub const TOAST_FG: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff

    // search results bar
    pub const SEARCHED_BAR_BG: Color32 = rgb(0x20, 0x2b, 0x38); // #202b38
    pub const SEARCHED_BAR_FG: Color32 = rgb(0x8c, 0x98, 0xa4); // #8c98a4

    // shared-media checkboxes (`defaultCheckboxIcon` tick colour)
    pub const OVERVIEW_CHECK_BG: Color32 = rgba(0x00, 0x00, 0x00, 0x40); // #00000040
    pub const OVERVIEW_CHECK_FG_ACTIVE: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff

    // main menu (drawer) cover
    pub const MAIN_MENU_COVER_BG: Color32 = rgb(0x27, 0x68, 0x99); // #276899
    pub const MAIN_MENU_CLOUD_BG: Color32 = rgb(0x18, 0x56, 0x80); // #185680

    // boxes
    pub const BOX_TEXT_FG_GOOD: Color32 = rgb(0x55, 0x98, 0xdb); // #5598db
    pub const BOX_TEXT_FG_ERROR: Color32 = rgb(0xdc, 0x3d, 0x3d); // #dc3d3d

    // dialogs
    pub const DIALOGS_BG: Color32 = rgb(0x17, 0x21, 0x2b); // #17212b
    pub const DIALOGS_BG_OVER: Color32 = rgb(0x20, 0x2b, 0x36); // #202b36
    pub const DIALOGS_BG_ACTIVE: Color32 = rgb(0x2b, 0x52, 0x78); // #2b5278
    pub const DIALOGS_RIPPLE_BG: Color32 = rgb(0x25, 0x31, 0x3d); // #25313d
    pub const DIALOGS_RIPPLE_BG_ACTIVE: Color32 = rgb(0x31, 0x5a, 0x80); // #315a80
    pub const DIALOGS_NAME_FG: Color32 = rgb(0xf5, 0xf5, 0xf5); // #f5f5f5
    pub const DIALOGS_NAME_FG_OVER: Color32 = rgb(0xe9, 0xe9, 0xe9); // #e9e9e9
    pub const DIALOGS_NAME_FG_ACTIVE: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff
    pub const DIALOGS_TEXT_FG: Color32 = rgb(0x7f, 0x91, 0xa4); // #7f91a4
    pub const DIALOGS_TEXT_FG_OVER: Color32 = rgb(0x91, 0xa3, 0xb5); // #91a3b5
    pub const DIALOGS_TEXT_FG_ACTIVE: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff
    pub const DIALOGS_TEXT_FG_SERVICE: Color32 = rgb(0x73, 0xb9, 0xf5); // #73b9f5
    pub const DIALOGS_DATE_FG: Color32 = rgb(0x86, 0x96, 0xa8); // #8696a8
    pub const DIALOGS_DATE_FG_OVER: Color32 = rgb(0x84, 0x95, 0xa9); // #8495a9
    pub const DIALOGS_DATE_FG_ACTIVE: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff
    pub const DIALOGS_DRAFT_FG: Color32 = rgb(0xff, 0x52, 0x5d); // #ff525d
    pub const DIALOGS_DRAFT_FG_ACTIVE: Color32 = rgb(0xa9, 0xca, 0xf0); // #a9caf0
    pub const DIALOGS_UNREAD_BG: Color32 = rgb(0x40, 0x82, 0xbc); // #4082bc
    pub const DIALOGS_UNREAD_BG_MUTED: Color32 = rgb(0x3e, 0x54, 0x6a); // #3e546a
    pub const DIALOGS_UNREAD_BG_MUTED_OVER: Color32 = rgb(0x4d, 0x57, 0x62); // #4d5762
    pub const DIALOGS_UNREAD_BG_MUTED_ACTIVE: Color32 = rgb(0x7a, 0xa3, 0xca); // #7aa3ca
    pub const DIALOGS_UNREAD_FG: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff
    pub const DIALOGS_UNREAD_FG_ACTIVE: Color32 = rgb(0x2a, 0x53, 0x78); // #2a5378
    pub const DIALOGS_ONLINE_BADGE_FG: Color32 = rgb(0x63, 0xb6, 0xff); // #63b6ff
    pub const DIALOGS_ONLINE_BADGE_FG_ACTIVE: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff
    pub const DIALOGS_VERIFIED_ICON_BG: Color32 = rgb(0x6a, 0xb3, 0xf3); // #6ab3f3
    pub const DIALOGS_VERIFIED_ICON_FG: Color32 = rgb(0x17, 0x21, 0x2b); // #17212b
    pub const DIALOGS_SENDING_ICON_FG: Color32 = rgb(0x64, 0x7d, 0x96); // #647d96
    pub const DIALOGS_SENT_ICON_FG: Color32 = rgb(0x72, 0xbc, 0xfd); // #72bcfd
    pub const DIALOGS_MENTION_ICON_FG: Color32 = DIALOGS_VERIFIED_ICON_BG; // #6ab3f3
    pub const DIALOGS_REACTION_ICON_FG: Color32 = ATTENTION_BUTTON_FG; // #ec3942
    pub const DIALOGS_POLL_ICON_FG: Color32 = rgb(0xb4, 0x8b, 0xf2); // historyPeer5NameFg

    // filters side bar
    pub const SIDE_BAR_BG: Color32 = rgb(0x0e, 0x16, 0x21); // #0e1621
    pub const SIDE_BAR_BG_ACTIVE: Color32 = rgb(0x25, 0x30, 0x3e); // #25303e
    pub const SIDE_BAR_BG_RIPPLE: Color32 = rgb(0x1e, 0x27, 0x33); // #1e2733
    pub const SIDE_BAR_TEXT_FG: Color32 = rgb(0x76, 0x8c, 0x9e); // #768c9e
    pub const SIDE_BAR_TEXT_FG_ACTIVE: Color32 = rgb(0x64, 0xb9, 0xfa); // #64b9fa
    pub const SIDE_BAR_ICON_FG: Color32 = rgb(0x76, 0x8c, 0x9e); // #768c9e
    pub const SIDE_BAR_ICON_FG_ACTIVE: Color32 = rgb(0x5e, 0xb5, 0xf7); // #5eb5f7
    pub const SIDE_BAR_BADGE_BG: Color32 = rgb(0x5e, 0xb5, 0xf7); // #5eb5f7
    pub const SIDE_BAR_BADGE_BG_MUTED: Color32 = rgb(0x76, 0x8c, 0x9e); // #768c9e
    pub const SIDE_BAR_BADGE_FG: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff

    // history
    pub const TOP_BAR_BG: Color32 = rgb(0x17, 0x21, 0x2b); // #17212b
    pub const HISTORY_TEXT_IN_FG: Color32 = rgb(0xf5, 0xf5, 0xf5); // #f5f5f5
    pub const HISTORY_TEXT_OUT_FG: Color32 = rgb(0xe4, 0xec, 0xf2); // #e4ecf2
    pub const HISTORY_TEXT_IN_FG_SELECTED: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff
    pub const HISTORY_TEXT_OUT_FG_SELECTED: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff
    pub const HISTORY_LINK_IN_FG: Color32 = rgb(0x70, 0xba, 0xf5); // #70baf5
    pub const HISTORY_LINK_OUT_FG: Color32 = rgb(0x83, 0xca, 0xff); // #83caff
    pub const HISTORY_LINK_IN_FG_SELECTED: Color32 = rgb(0xaa, 0xdc, 0xff); // #aadcff
    pub const HISTORY_LINK_OUT_FG_SELECTED: Color32 = rgb(0xaa, 0xdc, 0xff); // #aadcff
    pub const HISTORY_OUT_ICON_FG: Color32 = rgb(0x6b, 0xbf, 0xff); // #6bbfff
    pub const HISTORY_OUT_ICON_FG_SELECTED: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff
    pub const HISTORY_UNREAD_BAR_BG: Color32 = rgb(0x18, 0x24, 0x33); // #182433
    pub const HISTORY_UNREAD_BAR_FG: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff
    pub const HISTORY_COMPOSE_AREA_BG: Color32 = rgb(0x17, 0x21, 0x2b); // #17212b
    pub const HISTORY_COMPOSE_ICON_FG: Color32 = rgb(0x6c, 0x78, 0x83); // #6c7883
    pub const HISTORY_COMPOSE_ICON_FG_OVER: Color32 = rgb(0xdc, 0xdc, 0xdc); // #dcdcdc
    pub const HISTORY_SEND_ICON_FG: Color32 = rgb(0x52, 0x88, 0xc1); // windowBgActive
    pub const HISTORY_PINNED_BG: Color32 = rgb(0x1b, 0x27, 0x34); // #1b2734
    pub const HISTORY_TO_DOWN_BG: Color32 = rgb(0x1d, 0x2b, 0x3a); // #1d2b3a
    pub const HISTORY_TO_DOWN_BG_OVER: Color32 = rgb(0x24, 0x34, 0x46); // #243446
    pub const HISTORY_TO_DOWN_FG: Color32 = rgb(0xad, 0xb4, 0xba); // #adb4ba
    pub const HISTORY_SCROLL_BAR_BG: Color32 = rgba(0x7f, 0x84, 0x89, 0x7a); // #7f84897a
    pub const HISTORY_SCROLL_BAR_BG_OVER: Color32 = rgba(0x64, 0x68, 0x6c, 0xbc); // #64686cbc
    pub const HISTORY_SCROLL_BG: Color32 = rgba(0x56, 0x5a, 0x5e, 0x4c); // #565a5e4c
    pub const HISTORY_SCROLL_BG_OVER: Color32 = rgba(0x5a, 0x5d, 0x61, 0x6b); // #5a5d616b

    // messages
    pub const MSG_IN_BG: Color32 = rgb(0x18, 0x25, 0x33); // #182533
    pub const MSG_IN_BG_SELECTED: Color32 = rgb(0x2e, 0x70, 0xa5); // #2e70a5
    pub const MSG_OUT_BG: Color32 = rgb(0x2b, 0x52, 0x78); // #2b5278
    pub const MSG_OUT_BG_SELECTED: Color32 = rgb(0x2e, 0x70, 0xa5); // #2e70a5
    pub const MSG_IN_SERVICE_FG: Color32 = rgb(0x71, 0xba, 0xfa); // #71bafa
    pub const MSG_OUT_SERVICE_FG: Color32 = rgb(0x90, 0xca, 0xff); // #90caff
    pub const MSG_IN_SERVICE_FG_SELECTED: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff
    pub const MSG_OUT_SERVICE_FG_SELECTED: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff
    pub const MSG_SERVICE_FG: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff
    pub const MSG_SERVICE_BG: Color32 = rgba(0x21, 0x30, 0x40, 0xd5); // #213040d5
    pub const MSG_SERVICE_BG_SELECTED: Color32 = rgb(0x2e, 0x7a, 0xb4); // #2e7ab4
    pub const MSG_IN_DATE_FG: Color32 = rgb(0x6d, 0x7f, 0x8f); // #6d7f8f
    pub const MSG_OUT_DATE_FG: Color32 = rgb(0x7d, 0xa8, 0xd3); // #7da8d3
    pub const MSG_IN_DATE_FG_SELECTED: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff
    pub const MSG_OUT_DATE_FG_SELECTED: Color32 = rgb(0xff, 0xff, 0xff); // #ffffff
    pub const MSG_IN_REPLY_BAR_COLOR: Color32 = rgb(0x42, 0x9b, 0xdb); // #429bdb
    pub const MSG_OUT_REPLY_BAR_COLOR: Color32 = rgb(0x65, 0xb9, 0xf4); // #65b9f4
    pub const MSG_SELECT_OVERLAY: Color32 = rgba(0x35, 0x85, 0xd4, 0x4c); // #3585d44c
    pub const MSG_DATE_IMG_FG: Color32 = rgba(0xff, 0xff, 0xff, 0xf2); // #fffffff2
    pub const MSG_DATE_IMG_BG: Color32 = rgba(0x00, 0x00, 0x00, 0x54); // #00000054
    pub const MSG_DATE_IMG_BG_OVER: Color32 = rgba(0x00, 0x00, 0x00, 0x74); // #00000074
    pub const MSG_IN_MONO_FG: Color32 = rgb(0x5a, 0x8c, 0xb7); // #5a8cb7
    pub const MSG_OUT_MONO_FG: Color32 = rgb(0xae, 0xd1, 0xf3); // #aed1f3
    pub const MSG_FILE_IN_BG: Color32 = rgb(0x3f, 0x96, 0xd0); // #3f96d0
    pub const MSG_FILE_OUT_BG: Color32 = rgb(0x4c, 0x9c, 0xe2); // #4c9ce2
    pub const MSG_FILE_THUMB_LINK_IN_FG: Color32 = rgb(0x6a, 0xb2, 0xf2); // lightButtonFg
    pub const MSG_FILE_THUMB_LINK_OUT_FG: Color32 = rgb(0x6c, 0x9e, 0xcf); // #6c9ecf

    // emoji panel
    pub const EMOJI_PAN_BG: Color32 = rgb(0x17, 0x21, 0x2b); // #17212b
    pub const EMOJI_PAN_CATEGORIES: Color32 = rgb(0x17, 0x21, 0x2b); // #17212b
    pub const EMOJI_PAN_HEADER_FG: Color32 = rgb(0x7c, 0x8d, 0x9e); // #7c8d9e
    pub const EMOJI_PAN_HEADER_BG: Color32 = rgba(0xff, 0xff, 0xff, 0xf2); // #fffffff2
    pub const EMOJI_ICON_FG: Color32 = rgb(0x6c, 0x78, 0x83); // #6c7883
    pub const EMOJI_ICON_FG_ACTIVE: Color32 = rgb(0x51, 0xa0, 0xe5); // #51a0e5

    // profile
    pub const PROFILE_STATUS_FG: Color32 = rgb(0x67, 0x7a, 0x8b); // contactsStatusFg
    pub const PROFILE_STATUS_FG_OVER: Color32 = rgb(0x67, 0x7a, 0x8b); // profileStatusFgOver
    pub const PROFILE_STATUS_FG_ONLINE: Color32 = rgb(0x55, 0x9b, 0xe0); // contactsStatusFgOnline

    // intro / login
    pub const INTRO_TITLE_FG: Color32 = rgb(0xee, 0xee, 0xee); // #eeeeee
    pub const INTRO_DESCRIPTION_FG: Color32 = rgb(0x72, 0x87, 0x9b); // #72879b
    pub const INTRO_ERROR_FG: Color32 = rgb(0xe9, 0x40, 0x40); // #e94040
    pub const INTRO_COVER_TOP_BG: Color32 = rgb(0x12, 0x4a, 0x82); // #124a82
    pub const INTRO_COVER_BOTTOM_BG: Color32 = rgb(0x23, 0x65, 0x9f); // #23659f
    /// `intro_qr.cpp: QrActiveColor()` fallback, also the light-theme mention icon.
    pub const QR_ACTIVE: Color32 = rgb(0x40, 0xa7, 0xe3); // #40a7e3

    // userpic gradients (`ui/empty_userpic.cpp: UserpicColor`, night palette)
    pub const HISTORY_PEER_USERPIC_FG: Color32 = rgb(0xff, 0xff, 0xff); // windowFgActive
    pub const HISTORY_PEER_USERPIC_BG: [Color32; 8] = [
        rgb(0xff, 0x84, 0x5e), // 1 #ff845e
        rgb(0x9a, 0xd1, 0x64), // 2 #9ad164
        rgb(0xe5, 0xca, 0x77), // 3 #e5ca77
        rgb(0x5c, 0xaf, 0xfa), // 4 #5caffa
        rgb(0xb6, 0x94, 0xf9), // 5 #b694f9
        rgb(0xff, 0x8a, 0xac), // 6 #ff8aac
        rgb(0x5b, 0xcb, 0xe3), // 7 #5bcbe3
        rgb(0xfe, 0xbb, 0x5b), // 8 #febb5b
    ];
    pub const HISTORY_PEER_USERPIC_BG2: [Color32; 8] = [
        rgb(0xd4, 0x52, 0x46), // 1 #d45246
        rgb(0x46, 0xba, 0x43), // 2 #46ba43
        rgb(0xe5, 0xca, 0x77), // 3 #e5ca77
        rgb(0x40, 0x8a, 0xcf), // 4 #408acf
        rgb(0x6c, 0x61, 0xdf), // 5 #6c61df
        rgb(0xd9, 0x55, 0x74), // 6 #d95574
        rgb(0x35, 0x9a, 0xd4), // 7 #359ad4
        rgb(0xf6, 0x81, 0x36), // 8 #f68136
    ];
    /// `historyPeerSavedMessagesBg` = `historyPeer4UserpicBg`.
    pub const HISTORY_PEER_SAVED_MESSAGES_BG: Color32 = HISTORY_PEER_USERPIC_BG[3];
    /// `historyPeerSavedMessagesBg2` = `historyPeer4UserpicBg2`.
    pub const HISTORY_PEER_SAVED_MESSAGES_BG2: Color32 = HISTORY_PEER_USERPIC_BG2[3];
    /// `historyPeerArchiveUserpicBg: dialogsUnreadBgMuted`.
    pub const HISTORY_PEER_ARCHIVE_USERPIC_BG: Color32 = DIALOGS_UNREAD_BG_MUTED;
}

#[derive(Clone, Debug, PartialEq)]
pub struct SemanticPalette {
    pub window_bg: Color32,
    pub window_fg: Color32,
    pub window_bg_over: Color32,
    pub window_bg_ripple: Color32,
    pub window_sub_text_fg: Color32,
    pub window_sub_text_fg_over: Color32,
    pub window_bold_fg: Color32,
    pub window_bold_fg_over: Color32,
    pub window_bg_active: Color32,
    pub window_fg_active: Color32,
    pub window_active_text_fg: Color32,
    pub active_button_bg: Color32,
    pub active_button_bg_over: Color32,
    pub active_button_bg_ripple: Color32,
    pub active_button_fg: Color32,
    pub light_button_bg_over: Color32,
    pub light_button_fg: Color32,
    pub attention_fg: Color32,
    pub attention_bg_over: Color32,
    pub attention_bg_ripple: Color32,
    pub menu_bg: Color32,
    pub menu_bg_over: Color32,
    pub menu_bg_ripple: Color32,
    pub menu_icon_fg: Color32,
    pub menu_icon_fg_over: Color32,
    pub menu_fg_disabled: Color32,
    pub menu_separator_fg: Color32,
    pub dialogs_bg: Color32,
    pub dialogs_bg_over: Color32,
    pub dialogs_bg_active: Color32,
    pub dialogs_ripple_bg: Color32,
    pub dialogs_ripple_bg_active: Color32,
    pub dialogs_name_fg: Color32,
    pub dialogs_name_fg_over: Color32,
    pub dialogs_name_fg_active: Color32,
    pub dialogs_text_fg: Color32,
    pub dialogs_text_fg_over: Color32,
    pub dialogs_text_fg_active: Color32,
    pub dialogs_text_service_fg: Color32,
    pub dialogs_date_fg: Color32,
    pub dialogs_date_fg_over: Color32,
    pub dialogs_date_fg_active: Color32,
    pub dialogs_draft_fg: Color32,
    pub dialogs_draft_fg_active: Color32,
    pub dialogs_unread_bg: Color32,
    pub dialogs_unread_bg_over: Color32,
    pub dialogs_unread_bg_active: Color32,
    pub dialogs_unread_bg_muted: Color32,
    pub dialogs_unread_bg_muted_over: Color32,
    pub dialogs_unread_bg_muted_active: Color32,
    pub dialogs_unread_fg: Color32,
    pub dialogs_unread_fg_active: Color32,
    pub dialogs_pinned_bg: Color32,
    pub dialogs_pinned_bg_over: Color32,
    pub dialogs_pinned_bg_active: Color32,
    pub side_bar_bg: Color32,
    pub side_bar_bg_active: Color32,
    pub side_bar_ripple: Color32,
    pub side_bar_text_fg: Color32,
    pub side_bar_text_fg_active: Color32,
    pub side_bar_icon_fg: Color32,
    pub side_bar_icon_fg_active: Color32,
    pub side_bar_badge_bg: Color32,
    pub side_bar_badge_fg: Color32,
    pub history_text_in_fg: Color32,
    pub history_text_out_fg: Color32,
    pub history_text_fg_selected: Color32,
    pub history_link_in_fg: Color32,
    pub history_link_out_fg: Color32,
    pub history_link_fg_selected: Color32,
    pub msg_in_bg: Color32,
    pub msg_out_bg: Color32,
    pub msg_in_bg_selected: Color32,
    pub msg_out_bg_selected: Color32,
    pub msg_in_service_fg: Color32,
    pub msg_out_service_fg: Color32,
    pub msg_service_fg_selected: Color32,
    pub msg_in_date_fg: Color32,
    pub msg_out_date_fg: Color32,
    pub msg_date_fg_selected: Color32,
    pub msg_service_bg: Color32,
    pub msg_service_bg_selected: Color32,
    pub msg_service_fg: Color32,
    pub msg_date_img_fg: Color32,
    pub msg_date_img_bg: Color32,
    pub history_out_icon_fg: Color32,
    pub history_out_icon_fg_selected: Color32,
    pub history_compose_bg: Color32,
    pub history_compose_icon_fg: Color32,
    pub history_compose_icon_fg_over: Color32,
    pub history_send_icon_fg: Color32,
    pub emoji_pan_bg: Color32,
    pub emoji_pan_categories: Color32,
    pub emoji_pan_header_fg: Color32,
    pub emoji_pan_hover: Color32,
    pub emoji_pan_selected_bg: Color32,
    pub emoji_icon_fg: Color32,
    pub emoji_icon_fg_active: Color32,
    pub profile_status_fg: Color32,
    pub toast_bg: Color32,
    pub toast_fg: Color32,
    pub placeholder_fg: Color32,
    pub placeholder_fg_active: Color32,
    pub input_border_fg: Color32,
    pub active_line_fg: Color32,
    pub active_line_fg_error: Color32,
    pub filter_input_bg: Color32,
    pub filter_input_border_fg: Color32,
    pub scroll_bar_bg: Color32,
    pub scroll_bar_bg_over: Color32,
    pub scroll_bg: Color32,
    pub scroll_bg_over: Color32,
    pub shadow_fg: Color32,
    // --- additive upstream entries (night theme + base palette fallbacks) ---
    pub window_fg_over: Color32,
    pub window_shadow_fg: Color32,
    pub active_button_secondary_fg: Color32,
    pub light_button_bg: Color32,
    pub light_button_bg_ripple: Color32,
    pub menu_submenu_arrow_fg: Color32,
    pub checkbox_fg: Color32,
    pub slider_bg_inactive: Color32,
    pub slider_bg_active: Color32,
    pub tooltip_bg: Color32,
    pub tooltip_fg: Color32,
    pub tooltip_border_fg: Color32,
    pub title_bg: Color32,
    pub title_bg_active: Color32,
    pub title_fg: Color32,
    pub title_fg_active: Color32,
    pub title_button_fg: Color32,
    pub title_button_fg_over: Color32,
    pub searched_bar_bg: Color32,
    pub searched_bar_fg: Color32,
    pub overview_check_bg: Color32,
    pub overview_check_fg_active: Color32,
    pub box_text_fg_good: Color32,
    pub box_text_fg_error: Color32,
    pub dialogs_online_badge_fg: Color32,
    pub dialogs_online_badge_fg_active: Color32,
    pub dialogs_verified_icon_bg: Color32,
    pub dialogs_verified_icon_fg: Color32,
    pub dialogs_sending_icon_fg: Color32,
    pub dialogs_sent_icon_fg: Color32,
    pub dialogs_mention_icon_fg: Color32,
    pub dialogs_reaction_icon_fg: Color32,
    pub dialogs_poll_icon_fg: Color32,
    pub side_bar_badge_bg_muted: Color32,
    pub history_text_in_fg_selected: Color32,
    pub history_text_out_fg_selected: Color32,
    pub history_unread_bar_bg: Color32,
    pub history_unread_bar_fg: Color32,
    pub history_pinned_bg: Color32,
    pub history_to_down_bg: Color32,
    pub history_to_down_bg_over: Color32,
    pub history_to_down_fg: Color32,
    pub history_scroll_bar_bg: Color32,
    pub history_scroll_bar_bg_over: Color32,
    pub history_scroll_bg: Color32,
    pub history_scroll_bg_over: Color32,
    pub msg_in_reply_bar_color: Color32,
    pub msg_out_reply_bar_color: Color32,
    pub msg_select_overlay: Color32,
    pub msg_date_img_bg_over: Color32,
    pub msg_in_mono_fg: Color32,
    pub msg_out_mono_fg: Color32,
    pub msg_file_in_bg: Color32,
    pub msg_file_out_bg: Color32,
    pub msg_file_thumb_link_in_fg: Color32,
    pub msg_file_thumb_link_out_fg: Color32,
    pub emoji_pan_header_bg: Color32,
    pub profile_status_fg_over: Color32,
    pub profile_status_fg_online: Color32,
    pub intro_title_fg: Color32,
    pub intro_description_fg: Color32,
    pub intro_error_fg: Color32,
    pub intro_cover_top_bg: Color32,
    pub intro_cover_bottom_bg: Color32,
    pub qr_active: Color32,
    pub history_peer_userpic_fg: Color32,
    pub history_peer_saved_messages_bg: Color32,
    pub history_peer_saved_messages_bg2: Color32,
    pub history_peer_archive_userpic_bg: Color32,
}

macro_rules! semantic_values {
    ($role:ident) => {
        Self {
            window_bg: $role!(WINDOW_BG, "windowBg"),
            window_fg: $role!(WINDOW_FG, "windowFg"),
            window_bg_over: $role!(WINDOW_BG_OVER, "windowBgOver"),
            window_bg_ripple: $role!(WINDOW_BG_RIPPLE, "windowBgRipple"),
            window_sub_text_fg: $role!(WINDOW_SUB_TEXT_FG, "windowSubTextFg"),
            window_sub_text_fg_over: $role!(WINDOW_SUB_TEXT_FG_OVER, "windowSubTextFgOver"),
            window_bold_fg: $role!(WINDOW_BOLD_FG, "windowBoldFg"),
            window_bold_fg_over: $role!(WINDOW_BOLD_FG_OVER, "windowBoldFgOver"),
            window_bg_active: $role!(WINDOW_BG_ACTIVE, "windowBgActive"),
            window_fg_active: $role!(WINDOW_FG_ACTIVE, "windowFgActive"),
            window_active_text_fg: $role!(WINDOW_ACTIVE_TEXT_FG, "windowActiveTextFg"),
            active_button_bg: $role!(ACTIVE_BUTTON_BG, "activeButtonBg"),
            active_button_bg_over: $role!(ACTIVE_BUTTON_BG_OVER, "activeButtonBgOver"),
            active_button_bg_ripple: $role!(ACTIVE_BUTTON_BG_RIPPLE, "activeButtonBgRipple"),
            active_button_fg: $role!(ACTIVE_BUTTON_FG, "activeButtonFg"),
            light_button_bg_over: $role!(LIGHT_BUTTON_BG_OVER, "lightButtonBgOver"),
            light_button_fg: $role!(LIGHT_BUTTON_FG, "lightButtonFg"),
            attention_fg: $role!(ATTENTION_BUTTON_FG, "attentionButtonFg"),
            attention_bg_over: $role!(ATTENTION_BUTTON_BG_OVER, "attentionButtonBgOver"),
            attention_bg_ripple: $role!(ATTENTION_BUTTON_BG_RIPPLE, "attentionButtonBgRipple"),
            menu_bg: $role!(MENU_BG, "menuBg"),
            menu_bg_over: $role!(MENU_BG_OVER, "menuBgOver"),
            menu_bg_ripple: $role!(MENU_BG_RIPPLE, "menuBgRipple"),
            menu_icon_fg: $role!(MENU_ICON_FG, "menuIconFg"),
            menu_icon_fg_over: $role!(MENU_ICON_FG_OVER, "menuIconFgOver"),
            menu_fg_disabled: $role!(MENU_FG_DISABLED, "menuFgDisabled"),
            menu_separator_fg: $role!(MENU_SEPARATOR_FG, "menuSeparatorFg"),
            dialogs_bg: $role!(DIALOGS_BG, "dialogsBg"),
            dialogs_bg_over: $role!(DIALOGS_BG_OVER, "dialogsBgOver"),
            dialogs_bg_active: $role!(DIALOGS_BG_ACTIVE, "dialogsBgActive"),
            dialogs_ripple_bg: $role!(DIALOGS_RIPPLE_BG, "dialogsRippleBg"),
            dialogs_ripple_bg_active: $role!(DIALOGS_RIPPLE_BG_ACTIVE, "dialogsRippleBgActive"),
            dialogs_name_fg: $role!(DIALOGS_NAME_FG, "dialogsNameFg"),
            dialogs_name_fg_over: $role!(DIALOGS_NAME_FG_OVER, "dialogsNameFgOver"),
            dialogs_name_fg_active: $role!(DIALOGS_NAME_FG_ACTIVE, "dialogsNameFgActive"),
            dialogs_text_fg: $role!(DIALOGS_TEXT_FG, "dialogsTextFg"),
            dialogs_text_fg_over: $role!(DIALOGS_TEXT_FG_OVER, "dialogsTextFgOver"),
            dialogs_text_fg_active: $role!(DIALOGS_TEXT_FG_ACTIVE, "dialogsTextFgActive"),
            dialogs_text_service_fg: $role!(DIALOGS_TEXT_FG_SERVICE, "dialogsTextFgService"),
            dialogs_date_fg: $role!(DIALOGS_DATE_FG, "dialogsDateFg"),
            dialogs_date_fg_over: $role!(DIALOGS_DATE_FG_OVER, "dialogsDateFgOver"),
            dialogs_date_fg_active: $role!(DIALOGS_DATE_FG_ACTIVE, "dialogsDateFgActive"),
            dialogs_draft_fg: $role!(DIALOGS_DRAFT_FG, "dialogsDraftFg"),
            dialogs_draft_fg_active: $role!(DIALOGS_DRAFT_FG_ACTIVE, "dialogsDraftFgActive"),
            dialogs_unread_bg: $role!(DIALOGS_UNREAD_BG, "dialogsUnreadBg"),
            dialogs_unread_bg_over: $role!(DIALOGS_UNREAD_BG, "dialogsUnreadBg"),
            dialogs_unread_bg_active: $role!(DIALOGS_TEXT_FG_ACTIVE, "dialogsTextFgActive"),
            dialogs_unread_bg_muted: $role!(DIALOGS_UNREAD_BG_MUTED, "dialogsUnreadBgMuted"),
            dialogs_unread_bg_muted_over: $role!(
                DIALOGS_UNREAD_BG_MUTED_OVER,
                "dialogsUnreadBgMutedOver"
            ),
            dialogs_unread_bg_muted_active: $role!(
                DIALOGS_UNREAD_BG_MUTED_ACTIVE,
                "dialogsUnreadBgMutedActive"
            ),
            dialogs_unread_fg: $role!(DIALOGS_UNREAD_FG, "dialogsUnreadFg"),
            dialogs_unread_fg_active: $role!(DIALOGS_UNREAD_FG_ACTIVE, "dialogsUnreadFgActive"),
            dialogs_pinned_bg: $role!(DIALOGS_UNREAD_BG_MUTED, "dialogsUnreadBgMuted"),
            dialogs_pinned_bg_over: $role!(
                DIALOGS_UNREAD_BG_MUTED_OVER,
                "dialogsUnreadBgMutedOver"
            ),
            dialogs_pinned_bg_active: $role!(
                DIALOGS_UNREAD_BG_MUTED_ACTIVE,
                "dialogsUnreadBgMutedActive"
            ),
            side_bar_bg: $role!(SIDE_BAR_BG, "sideBarBg"),
            side_bar_bg_active: $role!(SIDE_BAR_BG_ACTIVE, "sideBarBgActive"),
            side_bar_ripple: $role!(SIDE_BAR_BG_RIPPLE, "sideBarBgRipple"),
            side_bar_text_fg: $role!(SIDE_BAR_TEXT_FG, "sideBarTextFg"),
            side_bar_text_fg_active: $role!(SIDE_BAR_TEXT_FG_ACTIVE, "sideBarTextFgActive"),
            side_bar_icon_fg: $role!(SIDE_BAR_ICON_FG, "sideBarIconFg"),
            side_bar_icon_fg_active: $role!(SIDE_BAR_ICON_FG_ACTIVE, "sideBarIconFgActive"),
            side_bar_badge_bg: $role!(SIDE_BAR_BADGE_BG, "sideBarBadgeBg"),
            side_bar_badge_fg: $role!(SIDE_BAR_BADGE_FG, "sideBarBadgeFg"),
            history_text_in_fg: $role!(HISTORY_TEXT_IN_FG, "historyTextInFg"),
            history_text_out_fg: $role!(HISTORY_TEXT_OUT_FG, "historyTextOutFg"),
            history_text_fg_selected: $role!(
                HISTORY_TEXT_IN_FG_SELECTED,
                "historyTextInFgSelected"
            ),
            history_link_in_fg: $role!(HISTORY_LINK_IN_FG, "historyLinkInFg"),
            history_link_out_fg: $role!(HISTORY_LINK_OUT_FG, "historyLinkOutFg"),
            history_link_fg_selected: $role!(
                HISTORY_LINK_IN_FG_SELECTED,
                "historyLinkInFgSelected"
            ),
            msg_in_bg: $role!(MSG_IN_BG, "msgInBg"),
            msg_out_bg: $role!(MSG_OUT_BG, "msgOutBg"),
            msg_in_bg_selected: $role!(MSG_IN_BG_SELECTED, "msgInBgSelected"),
            msg_out_bg_selected: $role!(MSG_OUT_BG_SELECTED, "msgOutBgSelected"),
            msg_in_service_fg: $role!(MSG_IN_SERVICE_FG, "msgInServiceFg"),
            msg_out_service_fg: $role!(MSG_OUT_SERVICE_FG, "msgOutServiceFg"),
            msg_service_fg_selected: $role!(MSG_IN_SERVICE_FG_SELECTED, "msgInServiceFgSelected"),
            msg_in_date_fg: $role!(MSG_IN_DATE_FG, "msgInDateFg"),
            msg_out_date_fg: $role!(MSG_OUT_DATE_FG, "msgOutDateFg"),
            msg_date_fg_selected: $role!(MSG_IN_DATE_FG_SELECTED, "msgInDateFgSelected"),
            msg_service_bg: $role!(MSG_SERVICE_BG, "msgServiceBg"),
            msg_service_bg_selected: $role!(MSG_SERVICE_BG_SELECTED, "msgServiceBgSelected"),
            msg_service_fg: $role!(MSG_SERVICE_FG, "msgServiceFg"),
            msg_date_img_fg: $role!(MSG_DATE_IMG_FG, "msgDateImgFg"),
            msg_date_img_bg: $role!(MSG_DATE_IMG_BG, "msgDateImgBg"),
            history_out_icon_fg: $role!(HISTORY_OUT_ICON_FG, "historyOutIconFg"),
            history_out_icon_fg_selected: $role!(
                HISTORY_OUT_ICON_FG_SELECTED,
                "historyOutIconFgSelected"
            ),
            history_compose_bg: $role!(HISTORY_COMPOSE_AREA_BG, "historyComposeAreaBg"),
            history_compose_icon_fg: $role!(HISTORY_COMPOSE_ICON_FG, "historyComposeIconFg"),
            history_compose_icon_fg_over: $role!(
                HISTORY_COMPOSE_ICON_FG_OVER,
                "historyComposeIconFgOver"
            ),
            history_send_icon_fg: $role!(HISTORY_SEND_ICON_FG, "historySendIconFg"),
            emoji_pan_bg: $role!(EMOJI_PAN_BG, "emojiPanBg"),
            emoji_pan_categories: $role!(EMOJI_PAN_CATEGORIES, "emojiPanCategories"),
            emoji_pan_header_fg: $role!(EMOJI_PAN_HEADER_FG, "emojiPanHeaderFg"),
            emoji_pan_hover: $role!(WINDOW_BG_OVER, "windowBgOver"),
            emoji_pan_selected_bg: $role!(WINDOW_BG_ACTIVE, "windowBgActive"),
            emoji_icon_fg: $role!(EMOJI_ICON_FG, "emojiIconFg"),
            emoji_icon_fg_active: $role!(EMOJI_ICON_FG_ACTIVE, "emojiSubIconFgActive"),
            profile_status_fg: $role!(PROFILE_STATUS_FG, "contactsStatusFg"),
            toast_bg: $role!(TOAST_BG, "toastBg"),
            toast_fg: $role!(TOAST_FG, "toastFg"),
            placeholder_fg: $role!(PLACEHOLDER_FG, "placeholderFg"),
            placeholder_fg_active: $role!(PLACEHOLDER_FG_ACTIVE, "placeholderFgActive"),
            input_border_fg: $role!(INPUT_BORDER_FG, "inputBorderFg"),
            active_line_fg: $role!(ACTIVE_LINE_FG, "activeLineFg"),
            active_line_fg_error: $role!(ACTIVE_LINE_FG_ERROR, "activeLineFgError"),
            filter_input_bg: $role!(FILTER_INPUT_INACTIVE_BG, "filterInputInactiveBg"),
            filter_input_border_fg: $role!(FILTER_INPUT_BORDER_FG, "filterInputBorderFg"),
            scroll_bar_bg: $role!(SCROLL_BAR_BG, "scrollBarBg"),
            scroll_bar_bg_over: $role!(SCROLL_BAR_BG_OVER, "scrollBarBgOver"),
            scroll_bg: $role!(SCROLL_BG, "scrollBg"),
            scroll_bg_over: $role!(SCROLL_BG_OVER, "scrollBgOver"),
            shadow_fg: $role!(SHADOW_FG, "shadowFg"),
            window_fg_over: $role!(WINDOW_FG_OVER, "windowFgOver"),
            window_shadow_fg: $role!(WINDOW_SHADOW_FG, "windowShadowFg"),
            active_button_secondary_fg: $role!(
                ACTIVE_BUTTON_SECONDARY_FG,
                "activeButtonSecondaryFg"
            ),
            light_button_bg: $role!(LIGHT_BUTTON_BG, "lightButtonBg"),
            light_button_bg_ripple: $role!(LIGHT_BUTTON_BG_RIPPLE, "lightButtonBgRipple"),
            menu_submenu_arrow_fg: $role!(MENU_SUBMENU_ARROW_FG, "menuSubmenuArrowFg"),
            checkbox_fg: $role!(CHECKBOX_FG, "checkboxFg"),
            slider_bg_inactive: $role!(SLIDER_BG_INACTIVE, "sliderBgInactive"),
            slider_bg_active: $role!(SLIDER_BG_ACTIVE, "sliderBgActive"),
            tooltip_bg: $role!(TOOLTIP_BG, "tooltipBg"),
            tooltip_fg: $role!(TOOLTIP_FG, "tooltipFg"),
            tooltip_border_fg: $role!(TOOLTIP_BORDER_FG, "tooltipBorderFg"),
            title_bg: $role!(TITLE_BG, "titleBg"),
            title_bg_active: $role!(TITLE_BG_ACTIVE, "titleBgActive"),
            title_fg: $role!(TITLE_FG, "titleFg"),
            title_fg_active: $role!(TITLE_FG_ACTIVE, "titleFgActive"),
            title_button_fg: $role!(TITLE_BUTTON_FG, "titleButtonFg"),
            title_button_fg_over: $role!(TITLE_BUTTON_FG_OVER, "titleButtonFgOver"),
            searched_bar_bg: $role!(SEARCHED_BAR_BG, "searchedBarBg"),
            searched_bar_fg: $role!(SEARCHED_BAR_FG, "searchedBarFg"),
            overview_check_bg: $role!(OVERVIEW_CHECK_BG, "overviewCheckBg"),
            overview_check_fg_active: $role!(OVERVIEW_CHECK_FG_ACTIVE, "overviewCheckFgActive"),
            box_text_fg_good: $role!(BOX_TEXT_FG_GOOD, "boxTextFgGood"),
            box_text_fg_error: $role!(BOX_TEXT_FG_ERROR, "boxTextFgError"),
            dialogs_online_badge_fg: $role!(DIALOGS_ONLINE_BADGE_FG, "dialogsOnlineBadgeFg"),
            dialogs_online_badge_fg_active: $role!(
                DIALOGS_ONLINE_BADGE_FG_ACTIVE,
                "dialogsOnlineBadgeFgActive"
            ),
            dialogs_verified_icon_bg: $role!(DIALOGS_VERIFIED_ICON_BG, "dialogsVerifiedIconBg"),
            dialogs_verified_icon_fg: $role!(DIALOGS_VERIFIED_ICON_FG, "dialogsVerifiedIconFg"),
            dialogs_sending_icon_fg: $role!(DIALOGS_SENDING_ICON_FG, "dialogsSendingIconFg"),
            dialogs_sent_icon_fg: $role!(DIALOGS_SENT_ICON_FG, "dialogsSentIconFg"),
            dialogs_mention_icon_fg: $role!(DIALOGS_MENTION_ICON_FG, "dialogsMentionIconFg"),
            dialogs_reaction_icon_fg: $role!(DIALOGS_REACTION_ICON_FG, "dialogsReactionIconFg"),
            dialogs_poll_icon_fg: $role!(DIALOGS_POLL_ICON_FG, "dialogsPollIconFg"),
            side_bar_badge_bg_muted: $role!(SIDE_BAR_BADGE_BG_MUTED, "sideBarBadgeBgMuted"),
            history_text_in_fg_selected: $role!(
                HISTORY_TEXT_IN_FG_SELECTED,
                "historyTextInFgSelected"
            ),
            history_text_out_fg_selected: $role!(
                HISTORY_TEXT_OUT_FG_SELECTED,
                "historyTextOutFgSelected"
            ),
            history_unread_bar_bg: $role!(HISTORY_UNREAD_BAR_BG, "historyUnreadBarBg"),
            history_unread_bar_fg: $role!(HISTORY_UNREAD_BAR_FG, "historyUnreadBarFg"),
            history_pinned_bg: $role!(HISTORY_PINNED_BG, "historyPinnedBg"),
            history_to_down_bg: $role!(HISTORY_TO_DOWN_BG, "historyToDownBg"),
            history_to_down_bg_over: $role!(HISTORY_TO_DOWN_BG_OVER, "historyToDownBgOver"),
            history_to_down_fg: $role!(HISTORY_TO_DOWN_FG, "historyToDownFg"),
            history_scroll_bar_bg: $role!(HISTORY_SCROLL_BAR_BG, "historyScrollBarBg"),
            history_scroll_bar_bg_over: $role!(
                HISTORY_SCROLL_BAR_BG_OVER,
                "historyScrollBarBgOver"
            ),
            history_scroll_bg: $role!(HISTORY_SCROLL_BG, "historyScrollBg"),
            history_scroll_bg_over: $role!(HISTORY_SCROLL_BG_OVER, "historyScrollBgOver"),
            msg_in_reply_bar_color: $role!(MSG_IN_REPLY_BAR_COLOR, "msgInReplyBarColor"),
            msg_out_reply_bar_color: $role!(MSG_OUT_REPLY_BAR_COLOR, "msgOutReplyBarColor"),
            msg_select_overlay: $role!(MSG_SELECT_OVERLAY, "msgSelectOverlay"),
            msg_date_img_bg_over: $role!(MSG_DATE_IMG_BG_OVER, "msgDateImgBgOver"),
            msg_in_mono_fg: $role!(MSG_IN_MONO_FG, "msgInMonoFg"),
            msg_out_mono_fg: $role!(MSG_OUT_MONO_FG, "msgOutMonoFg"),
            msg_file_in_bg: $role!(MSG_FILE_IN_BG, "msgFileInBg"),
            msg_file_out_bg: $role!(MSG_FILE_OUT_BG, "msgFileOutBg"),
            msg_file_thumb_link_in_fg: $role!(MSG_FILE_THUMB_LINK_IN_FG, "msgFileThumbLinkInFg"),
            msg_file_thumb_link_out_fg: $role!(MSG_FILE_THUMB_LINK_OUT_FG, "msgFileThumbLinkOutFg"),
            emoji_pan_header_bg: $role!(EMOJI_PAN_HEADER_BG, "emojiPanHeaderBg"),
            profile_status_fg_over: $role!(PROFILE_STATUS_FG_OVER, "profileStatusFgOver"),
            profile_status_fg_online: $role!(PROFILE_STATUS_FG_ONLINE, "contactsStatusFgOnline"),
            intro_title_fg: $role!(INTRO_TITLE_FG, "introTitleFg"),
            intro_description_fg: $role!(INTRO_DESCRIPTION_FG, "introDescriptionFg"),
            intro_error_fg: $role!(INTRO_ERROR_FG, "introDescriptionFg"),
            intro_cover_top_bg: $role!(INTRO_COVER_TOP_BG, "introCoverTopBg"),
            intro_cover_bottom_bg: $role!(INTRO_COVER_BOTTOM_BG, "introCoverBottomBg"),
            qr_active: $role!(QR_ACTIVE, "QR_ACTIVE"),
            history_peer_userpic_fg: $role!(HISTORY_PEER_USERPIC_FG, "historyPeerUserpicFg"),
            history_peer_saved_messages_bg: $role!(
                HISTORY_PEER_SAVED_MESSAGES_BG,
                "historyPeerSavedMessagesBg"
            ),
            history_peer_saved_messages_bg2: $role!(
                HISTORY_PEER_SAVED_MESSAGES_BG2,
                "historyPeerSavedMessagesBg2"
            ),
            history_peer_archive_userpic_bg: $role!(
                HISTORY_PEER_ARCHIVE_USERPIC_BG,
                "historyPeerArchiveUserpicBg"
            ),
        }
    };
}

impl SemanticPalette {
    pub const fn night() -> Self {
        macro_rules! role {
            ($id:ident, $key:literal) => {
                colors::$id
            };
        }
        semantic_values!(role)
    }

    pub fn current() -> std::sync::Arc<Self> {
        use crate::ui::theme::Embedded;
        use std::sync::Arc;
        type Cached = (Embedded, Option<u32>, Arc<SemanticPalette>);
        thread_local! {static CACHE: std::cell::RefCell<Option<Cached>> = const { std::cell::RefCell::new(None) };}
        let theme = Embedded::current();
        let accent = Embedded::active_accent();
        CACHE.with_borrow_mut(|cached| {
            if let Some((t, a, value)) = cached.as_ref()
                && *t == theme
                && *a == accent
            {
                return value.clone();
            }
            macro_rules! role {
                (QR_ACTIVE, $key:literal) => {
                    colors::QR_ACTIVE
                };
                ($id:ident, $key:literal) => {
                    theme.color($key)
                };
            }
            let result = Arc::new(semantic_values!(role));
            *cached = Some((theme, accent, result.clone()));
            result
        })
    }

    /// `dialogs/dialogs.style` + `ui/chat/chat_style.cpp`: `Dialogs::Layout`
    /// paints the row background, then name (`dialogs_name_*`), message text
    /// (`dialogs_text_*`), date (`dialogs_date_*`) and the chat-type icon
    /// (`dialogsChatIconFg*`). Ripple colours are additive over the row.
    pub fn dialog_row(&self, state: InteractionState) -> StateColors {
        if !state.enabled {
            return StateColors {
                background: self.dialogs_bg,
                foreground: self.menu_fg_disabled,
                secondary: self.menu_fg_disabled,
                icon: self.menu_fg_disabled,
            };
        }
        if state.selected {
            return StateColors {
                // Ripple over an active row uses `dialogsRippleBgActive`.
                background: if state.pressed {
                    self.dialogs_ripple_bg_active
                } else {
                    self.dialogs_bg_active
                },
                foreground: self.dialogs_name_fg_active,
                secondary: self.dialogs_text_fg_active,
                icon: self.dialogs_name_fg_active,
            };
        }
        if state.pressed {
            return StateColors {
                background: self.dialogs_ripple_bg,
                foreground: self.dialogs_name_fg_over,
                secondary: self.dialogs_text_fg_over,
                icon: self.dialogs_name_fg_over,
            };
        }
        StateColors {
            background: if state.hovered {
                self.dialogs_bg_over
            } else {
                self.dialogs_bg
            },
            foreground: if state.hovered {
                self.dialogs_name_fg_over
            } else {
                self.dialogs_name_fg
            },
            secondary: if state.hovered {
                self.dialogs_text_fg_over
            } else {
                self.dialogs_text_fg
            },
            icon: if state.hovered {
                self.dialogs_name_fg_over
            } else {
                self.dialogs_name_fg
            },
        }
    }

    /// `ui/widgets/widgets.style: defaultMenu` (+ `menuWithIcons`):
    /// `itemBg: windowBg`, `itemBgOver: windowBgOver`, `itemFg: windowFg`,
    /// `itemFgOver: windowFgOver`, `itemFgShortcut: windowSubTextFg*`,
    /// `itemBgRipple: menuBgRipple`, icons `menuIconFg*`.
    /// The main menu overrides only the foreground with `windowBoldFg*`.
    pub fn menu_item(&self, state: InteractionState) -> StateColors {
        if !state.enabled {
            return StateColors {
                background: self.menu_bg,
                foreground: self.menu_fg_disabled,
                secondary: self.menu_fg_disabled,
                icon: self.menu_fg_disabled,
            };
        }
        StateColors {
            background: if state.pressed {
                self.menu_bg_ripple
            } else if state.active() {
                self.window_bg_over
            } else {
                self.menu_bg
            },
            foreground: if state.active() {
                self.window_fg_over
            } else {
                self.window_fg
            },
            secondary: if state.active() {
                self.window_sub_text_fg_over
            } else {
                self.window_sub_text_fg
            },
            icon: if state.active() {
                self.menu_icon_fg_over
            } else {
                self.menu_icon_fg
            },
        }
    }

    /// `ui/widgets/widgets.style: defaultActiveButton` per state.
    ///
    /// `textFg: activeButtonFg`, `textBg: activeButtonBg`,
    /// `textBgOver: activeButtonBgOver`, ripple `activeButtonBgRipple`,
    /// secondary numbers `activeButtonSecondaryFg`.
    pub fn active_button(&self, state: InteractionState) -> StateColors {
        if !state.enabled {
            return StateColors {
                background: self.light_button_bg,
                foreground: self.menu_fg_disabled,
                secondary: self.menu_fg_disabled,
                icon: self.menu_fg_disabled,
            };
        }
        StateColors {
            background: if state.pressed {
                self.active_button_bg_ripple
            } else if state.hovered {
                self.active_button_bg_over
            } else {
                self.active_button_bg
            },
            foreground: self.active_button_fg,
            secondary: self.active_button_secondary_fg,
            icon: self.active_button_fg,
        }
    }

    /// `ui/widgets/widgets.style: defaultLightButton` per state.
    pub fn light_button(&self, state: InteractionState) -> StateColors {
        if !state.enabled {
            return StateColors {
                background: self.light_button_bg,
                foreground: self.menu_fg_disabled,
                secondary: self.menu_fg_disabled,
                icon: self.menu_fg_disabled,
            };
        }
        StateColors {
            background: if state.pressed {
                self.light_button_bg_ripple
            } else if state.hovered {
                self.light_button_bg_over
            } else {
                self.light_button_bg
            },
            foreground: self.light_button_fg,
            secondary: self.light_button_fg,
            icon: self.light_button_fg,
        }
    }

    pub fn bubble_colors(&self, outgoing: bool, selected: bool) -> StateColors {
        match (outgoing, selected) {
            (false, false) => StateColors {
                background: self.msg_in_bg,
                foreground: self.history_text_in_fg,
                secondary: self.msg_in_date_fg,
                icon: self.msg_in_service_fg,
            },
            (true, false) => StateColors {
                background: self.msg_out_bg,
                foreground: self.history_text_out_fg,
                secondary: self.msg_out_date_fg,
                icon: self.history_out_icon_fg,
            },
            (false, true) => StateColors {
                background: self.msg_in_bg_selected,
                foreground: self.history_text_fg_selected,
                secondary: self.msg_date_fg_selected,
                icon: self.msg_service_fg_selected,
            },
            (true, true) => StateColors {
                background: self.msg_out_bg_selected,
                foreground: self.history_text_fg_selected,
                secondary: self.msg_date_fg_selected,
                icon: self.history_out_icon_fg_selected,
            },
        }
    }

    pub fn toggle_track(&self, checked: bool) -> Color32 {
        if checked {
            self.window_bg_active
        } else {
            self.menu_icon_fg
        }
    }

    pub fn toggle_knob(&self) -> Color32 {
        self.window_bg
    }

    pub fn focus_stroke(&self) -> egui::Stroke {
        egui::Stroke::new(1.0, self.window_active_text_fg)
    }
}

impl Default for SemanticPalette {
    fn default() -> Self {
        Self::night()
    }
}

/// Font roles and metrics from upstream.
///
/// Family names match the registered `FontDefinitions`; sizes are the pixel
/// sizes used by the corresponding `*.style` entries.
pub mod fonts {
    /// `lib_ui/ui/basic.style: fsize`
    pub const FSIZE: f32 = 13.0;
    /// `lib_ui/ui/basic.style: boxFontSize`
    pub const BOX_FONT_SIZE: f32 = 14.0;
    /// `lib_ui/ui/layers/layers.style: boxTitleFont: font(16px semibold)`
    pub const BOX_TITLE_FONT_SIZE: f32 = 16.0;
    /// `lib_ui/ui/layers/layers.style: separatePanelTitleFont: font(18px semibold)`
    pub const SEPARATE_PANEL_TITLE_FONT_SIZE: f32 = 18.0;
    /// `dialogs/dialogs.style: dialogsUnreadFont: font(12px bold)`
    pub const DIALOGS_UNREAD_FONT_SIZE: f32 = 12.0;
    /// `ui/chat/chat.style: msgDateFont: font(13px)`
    pub const MSG_DATE_FONT_SIZE: f32 = 13.0;
    /// `ui/widgets/widgets.style: defaultWindowTitle` style `font(12px semibold)`
    pub const WINDOW_TITLE_FONT_SIZE: f32 = 12.0;
    /// `ui/layers/layers.style: defaultSubsectionTitle` (boxFontSize semibold)
    pub const SUBSECTION_TITLE_FONT_SIZE: f32 = 14.0;
    /// `dialogs/dialogs.style: dialogsScamFont: font(9px semibold)`
    pub const DIALOGS_SCAM_FONT_SIZE: f32 = 9.0;
    /// `ui/basic.style: emojiSize`
    pub const EMOJI_SIZE: f32 = 18.0;
    /// `lib_ui/fonts/OpenSans-*.ttf` hhea metrics: (2189 + 600) / 2048.
    pub const OPEN_SANS_HEIGHT_RATIO: f32 = 1.362;
    /// `QFontMetrics::height()` of Open Sans at `fsize` (18px upstream).
    pub const LINE_HEIGHT_FSIZE: f32 = 18.0;
    /// Open Sans line height at `boxFontSize` (19px).
    pub const LINE_HEIGHT_BOX: f32 = 19.0;
    /// `ui/layers/layers.style: boxLabelStyle: lineHeight: 22px`
    pub const BOX_LABEL_LINE_HEIGHT: f32 = 22.0;

    /// Rounded line height for an arbitrary Open Sans pixel size, mirroring
    /// `QFontMetrics::height()`.
    pub fn line_height(size: f32) -> f32 {
        (size * OPEN_SANS_HEIGHT_RATIO).round()
    }

    pub fn normal() -> eframe::egui::FontId {
        eframe::egui::FontId::proportional(FSIZE)
    }

    pub fn semibold() -> eframe::egui::FontId {
        super::semibold_font(FSIZE)
    }

    pub fn box_normal() -> eframe::egui::FontId {
        eframe::egui::FontId::proportional(BOX_FONT_SIZE)
    }

    pub fn box_semibold() -> eframe::egui::FontId {
        super::semibold_font(BOX_FONT_SIZE)
    }

    pub fn box_title() -> eframe::egui::FontId {
        super::semibold_font(BOX_TITLE_FONT_SIZE)
    }

    pub fn unread() -> eframe::egui::FontId {
        super::semibold_font(DIALOGS_UNREAD_FONT_SIZE)
    }

    pub fn msg_date() -> eframe::egui::FontId {
        eframe::egui::FontId::proportional(MSG_DATE_FONT_SIZE)
    }
}

pub fn normal_font(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn semibold_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("OpenSansSemibold".into()))
}

/// `font(fsize italic)` — Open Sans Italic.
pub fn italic_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("OpenSansItalic".into()))
}

/// Open Sans SemiBold Italic.
pub fn semibold_italic_font(size: f32) -> FontId {
    FontId::new(
        size,
        egui::FontFamily::Name("OpenSansSemiboldItalic".into()),
    )
}

/// `style::MonospaceFont()`: Cascadia Mono / Consolas on Windows, with the
/// Open Sans fallback registered in `install_theme` for Cyrillic.
pub fn mono_font(size: f32) -> FontId {
    FontId::monospace(size)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeIcon {
    Attach,
    Smile,
    Record,
    Send,
    QrPlane,
    CountryDropdown,
    Back,
    Search,
    SearchClear,
    Profile,
    MenuSettings,
    FoldersAll,
    DialogsMenu,
    Archive,
    Pinned,
    HistorySent,
    HistoryReceived,
    VideoPlayBackground,
    VideoPlay,
    BubbleTail,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeIconMetrics {
    pub upstream_path: &'static str,
    pub size: Vec2,
}

impl NativeIcon {
    pub fn metrics(self) -> NativeIconMetrics {
        let (upstream_path, width, height) = match self {
            Self::Attach => ("chat/input_attach.png", 40.0, 40.0),
            Self::Smile => ("chat/input_smile_face.png", 40.0, 40.0),
            Self::Record => ("chat/input_record.png", 40.0, 40.0),
            Self::Send => ("chat/input_send.png", 24.0, 24.0),
            Self::QrPlane => ("intro_qr_plane.png", 35.0, 35.0),
            Self::CountryDropdown => ("intro_country_dropdown.png", 12.0, 8.0),
            Self::Back => ("title_back.png", 16.0, 16.0),
            Self::Search => ("top_bar_search.png", 32.0, 32.0),
            Self::SearchClear => ("dialogs/dialogs_cancel_search.png", 18.0, 18.0),
            Self::Profile => ("top_bar_profile.png", 32.0, 32.0),
            Self::MenuSettings => ("menu_settings.png", 28.0, 28.0),
            Self::FoldersAll => ("folders/folders_all.png", 36.0, 36.0),
            Self::DialogsMenu => ("dialogs/dialogs_menu.png", 32.0, 32.0),
            Self::Archive => ("archive_userpic.png", 24.0, 24.0),
            Self::Pinned => ("dialogs/dialogs_pinned.png", 20.0, 20.0),
            Self::HistorySent => ("history_sent.png", 13.0, 11.0),
            Self::HistoryReceived => ("history_received.png", 18.0, 11.0),
            Self::VideoPlayBackground => ("media_video_play_bg.png", 60.0, 60.0),
            Self::VideoPlay => ("media_video_play.png", 36.0, 36.0),
            Self::BubbleTail => ("bubble_tail.png", 6.0, 10.0),
        };
        NativeIconMetrics {
            upstream_path,
            size: Vec2::new(width, height),
        }
    }

    pub fn texture(self, assets: &Assets) -> &TextureHandle {
        match self {
            Self::Attach => &assets.attach,
            Self::Smile => &assets.smile,
            Self::Record => &assets.record,
            Self::Send => &assets.send,
            Self::QrPlane => &assets.qr_plane,
            Self::CountryDropdown => &assets.country_dropdown,
            Self::Back => &assets.back,
            Self::Search => &assets.search,
            Self::SearchClear => &assets.search_clear,
            Self::Profile => &assets.profile,
            Self::MenuSettings => &assets.menu_settings,
            Self::FoldersAll => &assets.folders_all,
            Self::DialogsMenu => &assets.dialogs_menu,
            Self::Archive => &assets.archive,
            Self::Pinned => &assets.pinned,
            Self::HistorySent => &assets.history_sent,
            Self::HistoryReceived => &assets.history_received,
            Self::VideoPlayBackground => &assets.video_play_bg,
            Self::VideoPlay => &assets.video_play,
            Self::BubbleTail => &assets.bubble_tail,
        }
    }

    pub fn paint(self, painter: &Painter, assets: &Assets, center: Pos2, color: Color32) {
        paint_icon(
            painter,
            self.texture(assets),
            Rect::from_center_size(center, self.metrics().size),
            color,
        );
    }

    pub fn paint_within(self, painter: &Painter, assets: &Assets, rect: Rect, color: Color32) {
        let native = self.metrics().size;
        let factor = (rect.width() / native.x)
            .min(rect.height() / native.y)
            .max(0.0);
        paint_icon(
            painter,
            self.texture(assets),
            Rect::from_center_size(rect.center(), native * factor),
            color,
        );
    }
}

/// Scroll-area presets matching `lib_ui/ui/widgets/widgets.style` and
/// `ui/chat/chat.style`. Apply per `ScrollArea` with
/// `ui.style_mut().spacing.scroll = style::scroll::solid()`.
pub mod scroll {
    use eframe::egui::style::ScrollStyle;

    use super::metrics;

    /// `defaultScrollArea`: width 10, round 2, delta 3, minHeight 20.
    pub fn default_area() -> ScrollStyle {
        let mut style = ScrollStyle::floating();
        style.bar_width = metrics::SCROLL_AREA_WIDTH;
        style.handle_min_length = metrics::SCROLL_AREA_MIN_HEIGHT;
        style.bar_inner_margin = metrics::SCROLL_AREA_DELTA_X;
        style.bar_outer_margin = 0.0;
        style.foreground_color = false;
        style
    }

    /// `defaultSolidScroll`: width 14, deltax 5, deltat/deltab 6.
    pub fn solid() -> ScrollStyle {
        let mut style = default_area();
        style.floating = false;
        style.bar_width = metrics::SOLID_SCROLL_WIDTH;
        style.bar_inner_margin = metrics::SOLID_SCROLL_DELTA_X;
        style
    }

    /// `ui/chat/chat.style: historyScroll`: width 12, round 3.
    pub fn history() -> ScrollStyle {
        let mut style = default_area();
        style.bar_width = metrics::HISTORY_SCROLL_WIDTH;
        style
    }
}

/// Verified metrics, named after the upstream style constant. Each entry
/// carries the source file so future edits stay anchored to AyuGram.
pub mod metrics {
    // --- typography -------------------------------------------------------
    /// `lib_ui/ui/basic.style: fsize`
    pub const FONT_SIZE: f32 = 13.0;
    /// `lib_ui/ui/basic.style: boxFontSize`
    pub const BOX_FONT_SIZE: f32 = 14.0;
    /// `ui/chat/chat.style: msgDateFont: font(13px)`
    pub const DATE_FONT_SIZE: f32 = MSG_DATE_FONT_SIZE;
    /// `dialogs/dialogs.style: dialogsUnreadFont: font(12px bold)`
    pub const DIALOG_UNREAD_FONT_SIZE: f32 = 12.0;
    /// `ui/empty_userpic.cpp: fontsize = (size * 13) / 33`
    pub const AVATAR_LETTER_NUMERATOR: f32 = 13.0;
    pub const AVATAR_LETTER_DENOMINATOR: f32 = 33.0;

    // --- dialog rows (`dialogs/dialogs.style: defaultDialogRow`) ----------
    pub const DIALOG_ROW_HEIGHT: f32 = 62.0; // dialogsRowHeight
    pub const DIALOG_PHOTO_SIZE: f32 = 46.0; // photoSize
    pub const DIALOG_PADDING_LEFT: f32 = 10.0; // padding.left
    pub const DIALOG_PADDING_TOP: f32 = 8.0; // padding.top
    pub const DIALOG_PADDING_RIGHT: f32 = 10.0; // padding.right
    pub const DIALOG_PADDING_BOTTOM: f32 = 8.0; // padding.bottom
    pub const DIALOG_NAME_LEFT: f32 = 68.0; // nameLeft
    pub const DIALOG_NAME_TOP: f32 = 10.0; // nameTop
    pub const DIALOG_TEXT_LEFT: f32 = 68.0; // textLeft
    pub const DIALOG_TEXT_TOP: f32 = 34.0; // textTop
    pub const DIALOG_UNREAD_HEIGHT: f32 = 19.0; // dialogsUnreadHeight
    pub const DIALOG_UNREAD_PADDING: f32 = 5.0; // dialogsUnreadPadding
    pub const DIALOG_DATE_SKIP: f32 = 5.0; // dialogsDateSkip
    /// `dialogs/dialogs.style: dialogsOnlineBadgeSize`
    pub const DIALOG_ONLINE_BADGE_SIZE: f32 = 12.0;
    /// `dialogs/dialogs.style: dialogsOnlineBadgeStroke`
    pub const DIALOG_ONLINE_BADGE_STROKE: f32 = 3.0;

    // --- top bar / compose ------------------------------------------------
    /// `info/info.style:908 topBarHeight` (chat + info top bar)
    pub const TOP_BAR_HEIGHT: f32 = 54.0;
    /// `chat_helpers/chat_helpers.style:1307 historyAttach: width/height`
    pub const COMPOSE_BUTTON_WIDTH: f32 = 44.0;
    pub const COMPOSE_BUTTON_HEIGHT: f32 = 46.0;

    // --- message bubbles (`ui/chat/chat.style`) ---------------------------
    /// `chat.style:14 msgMaxWidth`
    pub const MSG_MAX_WIDTH: f32 = 430.0;
    /// `chat.style:23 msgMinWidth`
    pub const MSG_MIN_WIDTH: f32 = 160.0;
    /// `chat.style:24 msgPhotoSize`
    pub const MSG_PHOTO_SIZE: f32 = 33.0;
    /// `chat.style:26 msgPadding: margins(11px, 8px, 11px, 8px)`
    pub const MSG_PADDING_LEFT: f32 = 11.0;
    pub const MSG_PADDING_TOP: f32 = 8.0;
    pub const MSG_PADDING_RIGHT: f32 = 11.0;
    pub const MSG_PADDING_BOTTOM: f32 = 8.0;
    /// `chat.style:53 msgMargin: margins(16px, 6px, 56px, 2px)`
    pub const MSG_MARGIN_LEFT: f32 = 16.0;
    pub const MSG_MARGIN_TOP: f32 = 6.0;
    pub const MSG_MARGIN_RIGHT: f32 = 56.0;
    pub const MSG_MARGIN_BOTTOM: f32 = 2.0;
    /// `chat.style:55 msgShadow`
    pub const MSG_SHADOW: f32 = 2.0;
    /// `chat.style:56 msgSelectionOffset`
    pub const MSG_SELECTION_OFFSET: f32 = 30.0;
    /// `chat.style:96 msgServicePadding: margins(12px, 3px, 12px, 4px)`
    pub const MSG_SERVICE_PADDING_LEFT: f32 = 12.0;
    pub const MSG_SERVICE_PADDING_TOP: f32 = 3.0;
    pub const MSG_SERVICE_PADDING_RIGHT: f32 = 12.0;
    pub const MSG_SERVICE_PADDING_BOTTOM: f32 = 4.0;
    /// `chat.style:100 msgDateSpace`
    pub const MSG_DATE_SPACE: f32 = 12.0;
    /// `chat.style:101 msgDateDelta: point(2px, 5px)`
    pub const MSG_DATE_DELTA_X: f32 = 2.0;
    pub const MSG_DATE_DELTA_Y: f32 = 5.0;
    /// `chat.style:326 bubbleRadiusLarge`
    pub const MSG_BUBBLE_RADIUS_LARGE: f32 = 16.0;
    /// `chat.style:325 bubbleRadiusSmall: roundRadiusLarge`
    pub const MSG_BUBBLE_RADIUS_SMALL: f32 = 6.0;
    /// `chat.style:22 msgDateFont: font(13px)`
    pub const MSG_DATE_FONT_SIZE: f32 = 13.0;

    // --- popup menu (`lib_ui/ui/widgets/widgets.style`) -------------------
    /// `defaultMenu: widthMin`
    pub const MENU_WIDTH_MIN: f32 = 156.0;
    /// `defaultMenu: widthMax`
    pub const MENU_WIDTH_MAX: f32 = 300.0;
    /// `defaultPopupMenu: radius`
    pub const MENU_RADIUS: f32 = 6.0;
    /// `menuWithIcons: itemPadding` top/bottom
    pub const MENU_ITEM_PADDING_VERTICAL: f32 = 8.0;
    /// `menuWithIcons: itemPadding.left`
    pub const MENU_ITEM_TEXT_LEFT: f32 = 54.0;
    /// `menuWithIcons: itemIconPosition.x`
    pub const MENU_ITEM_ICON_LEFT: f32 = 15.0;
    /// `defaultMenu: itemPadding.right`
    pub const MENU_ITEM_RIGHT: f32 = 17.0;
    /// `defaultMenu: itemPadding.top + itemStyle.font->height + bottom`
    pub const MENU_ITEM_HEIGHT: f32 = 34.0;
    /// `defaultMenuSeparator: padding` top/bottom
    pub const MENU_SEPARATOR_PADDING_VERTICAL: f32 = 5.0;
    /// `defaultPopupMenu: showDuration`
    pub const MENU_SHOW_DURATION_MS: u64 = 200;
    /// `defaultPopupMenu: duration`
    pub const MENU_HIDE_DURATION_MS: u64 = 150;

    // --- main menu / drawer (`window/window_main_menu.style`) -------------
    /// `mainMenuWidth`
    pub const MAIN_MENU_WIDTH: f32 = 274.0;
    /// `mainMenuCoverHeight`
    pub const MAIN_MENU_COVER_HEIGHT: f32 = 134.0;
    /// `mainMenu: itemPadding` top/bottom
    pub const MAIN_MENU_ITEM_PADDING_VERTICAL: f32 = 13.0;
    /// `mainMenu: itemPadding.left`
    pub const MAIN_MENU_ITEM_TEXT_LEFT: f32 = 76.0;
    /// `mainMenu: itemIconPosition.x`
    pub const MAIN_MENU_ITEM_ICON_LEFT: f32 = 26.0;
    /// `mainMenu: itemPadding.right`
    pub const MAIN_MENU_ITEM_RIGHT: f32 = 28.0;
    /// `mainMenu: itemToggleShift`
    pub const MAIN_MENU_ITEM_TOGGLE_SHIFT: f32 = 11.0;
    /// `mainMenu: itemPadding.top + itemStyle.font->height + bottom`
    pub const MAIN_MENU_ITEM_HEIGHT: f32 = 44.0;
    /// `mainMenuSkip`
    pub const MAIN_MENU_SKIP: f32 = 6.0;

    // --- settings rows (`settings/settings.style` + `info/info.style`) ----
    /// `defaultSettingsButton: height + padding.top + padding.bottom`
    pub const SETTINGS_ROW_HEIGHT: f32 = 38.0;
    /// `defaultSettingsButton: height`
    pub const SETTINGS_ROW_CONTENT_HEIGHT: f32 = 20.0;
    /// `settingsButtonNoIcon: padding.left`
    pub const SETTINGS_TEXT_LEFT: f32 = 22.0;
    /// `settingsButton: padding.left`
    pub const SETTINGS_ICON_TEXT_LEFT: f32 = 60.0;
    /// `settingsButton: iconLeft`
    pub const SETTINGS_ICON_LEFT: f32 = 20.0;
    /// `settingsButton` inherits `infoProfileButton.toggleSkip` (info/info.style).
    pub const SETTINGS_TOGGLE_SKIP: f32 = 20.0;
    /// `settingsButtonNoIcon: padding.right`
    pub const SETTINGS_PADDING_RIGHT: f32 = 22.0;
    /// `settings/settings.style: settingsButtonRightSkip`
    pub const SETTINGS_RIGHT_SKIP: f32 = 23.0;
    /// `defaultSubsectionTitlePadding` left/right
    pub const SUBSECTION_TITLE_PADDING_LEFT: f32 = 22.0;
    /// `defaultSubsectionTitlePadding` top
    pub const SUBSECTION_TITLE_PADDING_TOP: f32 = 7.0;
    /// `defaultBoxDividerLabelPadding` left/right
    pub const DIVIDER_LABEL_PADDING_LEFT: f32 = 22.0;
    /// `defaultBoxDividerLabelPadding` top
    pub const DIVIDER_LABEL_PADDING_TOP: f32 = 8.0;
    /// `defaultBoxDividerLabelPadding` bottom
    pub const DIVIDER_LABEL_PADDING_BOTTOM: f32 = 16.0;
    /// `boxDividerHeight`
    pub const DIVIDER_HEIGHT: f32 = 8.0;

    // --- toggles / checks / sliders ---------------------------------------
    /// `defaultToggle: diameter`
    pub const TOGGLE_DIAMETER: f32 = 14.0;
    /// `defaultToggle: shift`
    pub const TOGGLE_SHIFT: f32 = -2.0;
    /// `defaultToggle: border`
    pub const TOGGLE_BORDER: f32 = 2.0;
    /// `defaultToggle: width`
    pub const TOGGLE_TRAVEL: f32 = 14.0;
    /// `defaultToggle: animPadding` (AyuGram material switches)
    pub const TOGGLE_ANIM_PADDING: f32 = 2.0;
    /// `getSize(): 2 * border + diameter + width`
    pub const TOGGLE_WIDTH: f32 = 32.0;
    /// `getSize(): 2 * border + diameter`
    pub const TOGGLE_HEIGHT: f32 = 18.0;
    /// `defaultToggle: duration`
    pub const TOGGLE_DURATION_MS: u64 = 150;
    /// `defaultCheck: diameter`
    pub const CHECK_DIAMETER: f32 = 22.0;
    /// `defaultCheck: thickness`
    pub const CHECK_THICKNESS: f32 = 2.0;
    /// `checkbox.cpp: CheckView::paint` — `roundRadiusSmall - thickness / 2`
    pub const CHECK_RADIUS: f32 = 2.0;
    /// `defaultCheck: duration: universalDuration`
    pub const CHECK_DURATION_MS: u64 = 120;
    /// `defaultCheck: rippleAreaPadding`
    pub const CHECK_RIPPLE_PADDING: f32 = 8.0;
    /// `widgets.style:839 defaultCheckboxIcon` tick offset `point(4px, 7px)`
    pub const CHECK_ICON_LEFT: f32 = 4.0;
    pub const CHECK_ICON_TOP: f32 = 7.0;
    /// `lib_ui/icons/default_checkbox_check.png` is 14x10
    pub const CHECK_ICON_WIDTH: f32 = 14.0;
    pub const CHECK_ICON_HEIGHT: f32 = 10.0;
    /// `widgets.style:882 defaultCheckbox: checkPosition: point(8px, 8px)`
    pub const CHECKBOX_CHECK_LEFT: f32 = 8.0;
    pub const CHECKBOX_CHECK_TOP: f32 = 8.0;
    /// `defaultCheckbox: textPosition: point(10px, 2px)`
    pub const CHECKBOX_TEXT_LEFT: f32 = 10.0;
    pub const CHECKBOX_TEXT_TOP: f32 = 2.0;
    /// `defaultCheckbox: margin: margins(8px, 8px, 8px, 8px)`
    pub const CHECKBOX_MARGIN: f32 = 8.0;
    /// `defaultCheckbox: width: -44px` (row width = parent width - 44)
    pub const CHECKBOX_WIDTH_OFFSET: f32 = 44.0;
    /// `defaultCheckbox: disabledOpacity: 0.5`
    pub const CHECKBOX_DISABLED_OPACITY: f32 = 0.5;
    /// `lib_ui/ui/widgets/widgets.style: buttonRadius`
    pub const BUTTON_RADIUS: f32 = 4.0;
    /// `settings/settings.style: settingsScale` seekSize
    pub const SLIDER_SEEK_SIZE: f32 = 15.0;
    /// `defaultContinuousSlider: width`
    pub const SLIDER_TRACK_WIDTH: f32 = 3.0;
    /// `defaultContinuousSlider` rounded track radius
    pub const SLIDER_TRACK_RADIUS: f32 = 1.0;
    /// `defaultContinuousSlider: duration`
    pub const SLIDER_DURATION_MS: u64 = 150;

    // --- scroll areas (`defaultScrollArea` / `defaultSolidScroll`) --------
    /// `defaultScrollArea: width`
    pub const SCROLL_AREA_WIDTH: f32 = 10.0;
    /// `defaultScrollArea: round`
    pub const SCROLL_AREA_ROUND: f32 = 2.0;
    /// `defaultScrollArea: deltax`
    pub const SCROLL_AREA_DELTA_X: f32 = 3.0;
    /// `defaultScrollArea: deltat`
    pub const SCROLL_AREA_DELTA_T: f32 = 3.0;
    /// `defaultScrollArea: deltab`
    pub const SCROLL_AREA_DELTA_B: f32 = 3.0;
    /// `defaultScrollArea: minHeight`
    pub const SCROLL_AREA_MIN_HEIGHT: f32 = 20.0;
    /// `lib_ui/ui/widgets/widgets.style: scrollBarMin` (ElasticScroll).
    pub const ELASTIC_SCROLL_BAR_MIN: f32 = 40.0;
    /// `defaultScrollArea: duration`
    pub const SCROLL_AREA_DURATION_MS: u64 = 150;
    /// `defaultScrollArea: hiding`
    pub const SCROLL_AREA_HIDING_MS: u64 = 1000;
    /// `defaultSolidScroll: width`
    pub const SOLID_SCROLL_WIDTH: f32 = 14.0;
    /// `defaultSolidScroll: deltax`
    pub const SOLID_SCROLL_DELTA_X: f32 = 5.0;
    /// `defaultSolidScroll: deltat`
    pub const SOLID_SCROLL_DELTA_T: f32 = 6.0;
    /// `defaultSolidScroll: deltab`
    pub const SOLID_SCROLL_DELTA_B: f32 = 6.0;
    /// `ui/chat/chat.style: historyScroll.width` / `round`
    pub const HISTORY_SCROLL_WIDTH: f32 = 12.0;
    pub const HISTORY_SCROLL_ROUND: f32 = 3.0;

    // --- tooltips / layers ------------------------------------------------
    /// `defaultTooltip: textPadding` horizontal
    pub const TOOLTIP_PADDING_X: f32 = 5.0;
    /// `defaultTooltip: textPadding` vertical
    pub const TOOLTIP_PADDING_Y: f32 = 2.0;
    /// `ui/basic.style: roundRadiusSmall` (tooltip corner radius)
    pub const TOOLTIP_RADIUS: f32 = 3.0;
    /// `defaultTooltip: skip`
    pub const TOOLTIP_SKIP: f32 = 10.0;
    /// `ui/layers/layers.style: boxRadius`
    pub const BOX_RADIUS: f32 = 6.0;
    /// `ui/layers/layers.style: boxDuration`
    pub const BOX_DURATION_MS: u64 = 200;

    // --- animations -------------------------------------------------------
    /// `defaultRippleAnimation: showDuration`
    pub const RIPPLE_SHOW_DURATION_MS: u64 = 650;
    /// `defaultRippleAnimation: hideDuration`
    pub const RIPPLE_HIDE_DURATION_MS: u64 = 200;
    /// `ui/basic.style: slideDuration`
    pub const SLIDE_DURATION_MS: u64 = 240;
    /// `ui/basic.style: slideShift`
    pub const SLIDE_SHIFT: f32 = 100.0;
    /// `ui/basic.style: slideWrapDuration`
    pub const SLIDE_WRAP_DURATION_MS: u64 = 150;
    /// `ui/basic.style: fadeWrapDuration`
    pub const FADE_WRAP_DURATION_MS: u64 = 200;
    /// `ui/basic.style: universalDuration`
    pub const UNIVERSAL_DURATION_MS: u64 = 120;
    /// `ui/basic.style: activeFadeInDuration` / `activeFadeOutDuration`
    pub const ACTIVE_FADE_IN_DURATION_MS: u64 = 400;
    pub const ACTIVE_FADE_OUT_DURATION_MS: u64 = 2000;
    /// `dialogs/dialogs.style: dialogsOnlineBadgeDuration`
    pub const DIALOG_ONLINE_BADGE_DURATION_MS: u64 = 150;
    /// `dialogs/dialogs.style: dialogsFilterSlideDuration`
    pub const DIALOGS_FILTER_SLIDE_DURATION_MS: u64 = 200;
    /// `dialogs/dialogs.style: dialogsFilterSwipeSlideDuration`
    pub const DIALOGS_FILTER_SWIPE_SLIDE_DURATION_MS: u64 = 140;
}
