//! Adaptive foregrounds of Info::Profile::TopBar. The text of a collectible
//! always follows its own style, while the icons still depend on the edge.
use super::{Color32, color, rgb};

#[derive(Clone, Copy)]
pub(in crate::ui::peer_info) struct Inks {
    pub title: Color32,
    pub status: Option<Color32>,
    pub badge: Color32,
    pub star: Color32,
    pub check: Color32,
    pub rating_digits: Option<Color32>,
}

fn luminance(rgb: Color32) -> f64 {
    let linear = |c: u8| {
        let c = f64::from(c) / 255.;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let [r, g, b, _] = rgb.to_srgba_unmultiplied();
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

fn needs_override(a: f64, b: f64) -> bool {
    (a.max(b) + 0.05) / (a.min(b) + 0.05) < 5.5
}

fn check_tint(from: Color32, toward: Color32) -> Color32 {
    // Ui::BlendColors truncates each sRGB channel at 20%.
    let mix = |a, b| ((u16::from(a) * 4 + u16::from(b)) / 5) as u8;
    Color32::from_rgb(
        mix(from.r(), toward.r()),
        mix(from.g(), toward.g()),
        mix(from.b(), toward.b()),
    )
}

impl Inks {
    pub(in crate::ui::peer_info) fn new(
        colors: Option<[i32; 2]>,
        collectible_text: Option<i32>,
        palette: &[i32],
    ) -> Self {
        let title = color("windowBoldFg");
        let badge = color("profileVerifiedCheckBg");
        let mut out = Self {
            title,
            status: None,
            badge,
            star: badge,
            check: color("profileVerifiedCheckFg"),
            rating_digits: None,
        };
        let Some([center, edge]) = colors else {
            return out;
        };
        let edge = rgb(edge);
        let brightness = luminance(edge);
        let low = |fg| needs_override(brightness, luminance(fg));
        if let Some(text) = collectible_text {
            out.title = rgb(text);
            out.status = Some(out.title);
        } else {
            let low_title = low(title);
            if low_title {
                out.title = color("groupCallMembersFg");
            }
            if low_title || low(color("windowSubTextFg")) {
                out.status = Some(color("groupCallVideoSubTextFg"));
            }
        }
        if low(badge) {
            out.star = color("groupCallMembersFg");
            out.badge = color("groupCallVideoSubTextFg");
            out.check = if collectible_text.is_some() {
                check_tint(edge, rgb(center))
            } else if let Some(last) = palette.last() {
                check_tint(
                    rgb(*last),
                    if palette.len() == 1 {
                        Color32::WHITE
                    } else {
                        Color32::BLACK
                    },
                )
            } else {
                out.badge
            };
        }
        if low(color("windowBgActive")) {
            out.rating_digits = Some(edge);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uncolored_header_keeps_normal_online_and_verified_roles() {
        let ink = Inks::new(None, None, &[]);
        assert_eq!(ink.title, color("windowBoldFg"));
        assert!(ink.status.is_none());
        assert_eq!(ink.star, color("profileVerifiedCheckBg"));
        assert_eq!(ink.check, color("profileVerifiedCheckFg"));
        assert!(ink.rating_digits.is_none());
    }
    #[test]
    fn collectible_text_does_not_replace_the_check_or_rating_digits() {
        let edge = color("profileVerifiedCheckBg");
        let value = i32::from_be_bytes([0, edge.r(), edge.g(), edge.b()]);
        let ink = Inks::new(Some([0x284470, value]), Some(0xbedeff), &[0xff0000]);
        assert_eq!(ink.title, rgb(0xbedeff));
        assert_eq!(ink.status, Some(ink.title));
        assert_eq!(ink.badge, color("groupCallVideoSubTextFg"));
        assert_eq!(ink.check, check_tint(rgb(value), rgb(0x284470)));
        let [r, g, b, _] = color("windowBgActive").to_srgba_unmultiplied();
        let ink = Inks::new(Some([0, i32::from_be_bytes([0, r, g, b])]), None, &[]);
        assert_eq!(ink.rating_digits, Some(Color32::from_rgb(r, g, b)));
    }
    #[test]
    fn single_and_multi_color_palettes_tint_the_check_in_opposite_directions() {
        let [r, g, b, _] = color("profileVerifiedCheckBg").to_srgba_unmultiplied();
        let bg = Some([0, i32::from_be_bytes([0, r, g, b])]);
        assert_eq!(Inks::new(bg, None, &[0x324150]).check, rgb(0x5b6773));
        assert_eq!(
            Inks::new(bg, None, &[0x121212, 0x324150]).check,
            rgb(0x283440)
        );
        assert!(!needs_override(
            luminance(Color32::BLACK),
            luminance(Color32::WHITE)
        ));
        assert!(needs_override(
            luminance(rgb(0x888888)),
            luminance(Color32::WHITE)
        ));
    }
}
