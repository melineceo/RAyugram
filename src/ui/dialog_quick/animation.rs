use eframe::egui::{self, Color32, Painter, Pos2, Rect, TextureHandle};
use std::io::Read;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Icon {
    Archive,
    Delete,
    Disabled,
    Mute,
    Pin,
    Read,
    Unarchive,
    Unmute,
    Unpin,
    Unread,
}
impl Icon {
    fn bytes(self) -> &'static [u8] {
        macro_rules! asset {
            ($name:literal) => {
                include_bytes!(concat!("../../../assets/swipe_action/", $name, ".tgs"))
            };
        }
        match self {
            Self::Archive => asset!("archive"),
            Self::Delete => asset!("delete"),
            Self::Disabled => asset!("disabled"),
            Self::Mute => asset!("mute"),
            Self::Pin => asset!("pin"),
            Self::Read => asset!("read"),
            Self::Unarchive => asset!("unarchive"),
            Self::Unmute => asset!("unmute"),
            Self::Unpin => asset!("unpin"),
            Self::Unread => asset!("unread"),
        }
    }
}
// A one-pixel gutter prevents interpolation between adjacent frames.
const SIDE: usize = 64;
#[cfg(test)]
const CELL: usize = SIDE + 2;
const COLUMNS: usize = 8;
struct Frames {
    image: egui::ColorImage,
    count: usize,
    fps: f32,
}
// Only called for the bundled device masks. For Safari the ellipse is entirely
// inside the compass needle. An even-odd compound path makes the same cut-out.
// The iPhone casing already has tangents at every vertex; the exported Round
// Corners operator only affects vertices with two zero tangents.
fn device_paths(source: &mut serde_json::Value) {
    let Some(layers) = source["layers"].as_array_mut() else {
        return;
    };
    for layer in layers {
        let Some(groups) = layer.get_mut("shapes").and_then(|v| v.as_array_mut()) else {
            continue;
        };
        for group in groups {
            let Some(items) = group.get_mut("it").and_then(|v| v.as_array_mut()) else {
                continue;
            };
            if items.len() == 5
                && items[0]["ty"] == "sh"
                && items[1]["ty"] == "rd"
                && items[2]["ty"] == "st"
            {
                items.remove(1);
            } else if items.len() == 5
                && items[0]["ty"] == "sh"
                && items[1]["ty"] == "el"
                && items[2]["mm"] == 3
                && items[3]["ty"] == "fl"
            {
                items[2]["mm"] = 1.into();
                items[3]["r"] = 2.into();
            }
        }
    }
}
#[cfg(test)]
fn render(bytes: &'static [u8], animate: bool) -> anyhow::Result<Frames> {
    render_sized(bytes, animate, SIDE)
}

fn render_sized(bytes: &'static [u8], animate: bool, side: usize) -> anyhow::Result<Frames> {
    let mut json = String::new();
    let mask = !bytes.starts_with(&[0x1f, 0x8b]);
    if mask {
        let mut source: serde_json::Value = serde_json::from_slice(bytes)?;
        device_paths(&mut source);
        json = source.to_string();
        if let Some(reduced) = crate::telegram::stickers::tgs_compat::reduce(&json) {
            json = reduced;
        }
    } else {
        flate2::read::GzDecoder::new(bytes).read_to_string(&mut json)?;
        if json.contains("\"ty\":\"mm\"") {
            let mut source: serde_json::Value = serde_json::from_str(&json)?;
            remove_single_path_merges(&mut source);
            json = serde_json::to_string(&source)?;
        }
    }
    let anim = rasterlottie::Animation::from_json_str(&json)?;
    let prepared = rasterlottie::Renderer::default().prepare(&anim)?;
    let count = if animate {
        (anim.out_point - anim.in_point).ceil() as usize
    } else {
        1
    };
    let cell = side + 2;
    let width = count.min(COLUMNS) * cell;
    let height = count.div_ceil(COLUMNS) * cell;
    let mut image = egui::ColorImage::filled([width, height], Color32::TRANSPARENT);
    let mut cfg = rasterlottie::RenderConfig::default();
    cfg.scale = side as f32 / anim.width.max(anim.height) as f32;
    for n in 0..count {
        let frame = prepared.render_frame(anim.in_point + n as f32, cfg)?;
        anyhow::ensure!(frame.width as usize <= side && frame.height as usize <= side);
        let (x, y) = (n % COLUMNS * cell + 1, n / COLUMNS * cell + 1);
        for (dy, row) in frame
            .pixels
            .chunks_exact(4 * frame.width as usize)
            .enumerate()
        {
            for (dx, p) in row.chunks_exact(4).enumerate() {
                image.pixels[(y + dy) * width + x + dx] = if mask {
                    // style::colorizeImage samples the first BGRA byte over black.
                    Color32::from_white_alpha(p[2])
                } else {
                    Color32::from_rgba_premultiplied(p[0], p[1], p[2], p[3])
                };
            }
        }
    }
    Ok(Frames {
        image,
        count,
        fps: anim.frame_rate,
    })
}

fn remove_single_path_merges(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(object) => {
            if object.get("ty").and_then(serde_json::Value::as_str) == Some("gr")
                && let Some(items) = object
                    .get_mut("it")
                    .and_then(serde_json::Value::as_array_mut)
                && items
                    .iter()
                    .filter(|item| {
                        matches!(item["ty"].as_str(), Some("sh" | "gr" | "rc" | "el" | "sr"))
                    })
                    .count()
                    == 1
            {
                // Several editor icons export a Merge operator after a single path.
                items.retain(|item| item["ty"] != "mm" || item["mm"] != 1);
            }
            for child in object.values_mut() {
                remove_single_path_merges(child);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                remove_single_path_merges(item);
            }
        }
        _ => {}
    }
}

#[test]
fn paint_tools_render_their_original_idle_frames() {
    macro_rules! icon {
        ($name:literal) => {
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/.upstream/AyuGramDesktop/Telegram/Resources/animations/photo_editor/",
                $name,
                ".tgs"
            )) as &[u8]
        };
    }
    for bytes in [
        icon!("pen"),
        icon!("marker"),
        icon!("eraser"),
        icon!("blur"),
        icon!("arrow"),
    ] {
        let rendered = render(bytes, false).unwrap();
        assert!(rendered.image.pixels.iter().any(|pixel| pixel.a() > 16));
    }
}
#[derive(Clone)]
struct Atlas {
    texture: TextureHandle,
    count: usize,
    fps: f32,
}
#[derive(Clone)]
enum Load {
    Pending,
    Ready(Atlas),
    Failed,
}
fn atlas(ctx: &egui::Context, bytes: &'static [u8], animate: bool, side: usize) -> Option<Atlas> {
    let animation_id = egui::Id::unique(("interface-tgs", bytes, side, true));
    let id = if animate {
        animation_id
    } else {
        egui::Id::unique(("interface-tgs", bytes, side, false))
    };
    match ctx.data_mut(|d| {
        if !animate
            && let Some(animated @ (Load::Ready(_) | Load::Pending)) = d.get_temp(animation_id)
        {
            return Some(animated);
        }
        let old = d.get_temp::<Load>(id);
        if old.is_none() {
            d.insert_temp(id, Load::Pending);
        }
        old
    }) {
        Some(Load::Ready(a)) => Some(a),
        Some(Load::Pending | Load::Failed) => None,
        None => {
            let ctx = ctx.clone();
            std::thread::spawn(move || match render_sized(bytes, animate, side) {
                Ok(Frames { image, count, fps }) => {
                    let texture = ctx.load_texture(
                        format!("interface-animation-{id:?}"),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    ctx.data_mut(|d| {
                        d.insert_temp(
                            id,
                            Load::Ready(Atlas {
                                texture,
                                count,
                                fps,
                            }),
                        )
                    });
                    ctx.request_repaint();
                }
                Err(e) => {
                    ctx.data_mut(|d| d.insert_temp(id, Load::Failed));
                    tracing::warn!("Failed to render embedded interface icon: {e}");
                }
            });
            None
        }
    }
}
pub(super) fn paint(p: &Painter, icon: Icon, rect: Rect, elapsed: f64) {
    paint_asset(p, icon.bytes(), rect, elapsed, None);
}

pub(in crate::ui) fn paint_asset(
    p: &Painter,
    bytes: &'static [u8],
    rect: Rect,
    elapsed: f64,
    duration: Option<f32>,
) {
    draw_asset(p, bytes, rect, elapsed, duration, Color32::WHITE);
}

pub(in crate::ui) fn draw_asset(
    p: &Painter,
    bytes: &'static [u8],
    rect: Rect,
    elapsed: f64,
    duration: Option<f32>,
    tint: Color32,
) -> bool {
    let animate = crate::ui::power::effective(p.ctx()).interface;
    // normalBoxLottieSize illustrations have a 120 px source slot.
    // Keep the small toolbar and device atlases at their existing budget.
    let side = if rect.width() >= 120. && rect.height() >= 120. {
        120
    } else if rect.width() >= 100. && rect.height() >= 100. {
        100
    } else {
        SIDE
    };
    let cell = side + 2;
    let Some(a) = atlas(p.ctx(), bytes, animate, side) else {
        return false;
    };
    let fps = duration.map_or(a.fps, |seconds| a.count as f32 / seconds);
    let frame = if animate {
        ((elapsed.max(0.) * f64::from(fps)) as usize).min(a.count - 1)
    } else {
        0
    };
    let [w, h] = a.texture.size();
    let x = (frame % COLUMNS * cell + 1) as f32;
    let y = (frame / COLUMNS * cell + 1) as f32;
    let uv = Rect::from_min_max(
        Pos2::new(x / w as f32, y / h as f32),
        Pos2::new((x + side as f32) / w as f32, (y + side as f32) / h as f32),
    );
    p.image(a.texture.id(), rect, uv, tint);
    if animate && elapsed >= 0. && frame + 1 < a.count {
        p.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f32(1. / fps));
    }
    true
}
pub(super) fn preload(ctx: &egui::Context, icon: Icon) {
    let _ = atlas(
        ctx,
        icon.bytes(),
        crate::ui::power::effective(ctx).interface,
        SIDE,
    );
}

#[test]
fn gift_empty_state_rasterizes_at_dialog_size() {
    let bytes = include_bytes!(
        "../../../.upstream/AyuGramDesktop/Telegram/Resources/animations/my_gifts_empty.tgs"
    );
    let frames = render_sized(bytes, false, 120).unwrap();
    assert_eq!(frames.image.size, [122, 122]);
    assert!(frames.image.pixels.iter().any(|c| c.a() > 0));
}

#[test]
fn session_devices_all_have_visible_native_frames() {
    macro_rules! assets {
        ($($name:literal),*) => {
            [$(($name,include_bytes!(concat!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/settings/devices/device_",$name,".lottie")) as &'static [u8])),*]
        }
    }
    for (name, bytes) in assets!(
        "desktop_win",
        "desktop_mac",
        "linux",
        "linux_ubuntu",
        "phone_android",
        "phone_ios",
        "tablet_ios",
        "web_chrome",
        "web_edge",
        "web_firefox",
        "web_safari"
    ) {
        let frames = render(bytes, true).unwrap_or_else(|e| panic!("{name} {e}"));
        assert!(frames.count > 1, "{name}");
        let center = frames.image[(SIDE / 2 + 1, SIDE / 2 + 1)].a();
        if name == "desktop_win" {
            assert!(center < 20, "Windows logo must be cut out");
        }
        if name == "web_safari" {
            assert!(center > 220, "Safari compass pivot must stay visible");
        }
        let sums = (0..frames.count)
            .map(|n| {
                let x = n % COLUMNS * CELL + 1;
                let y = n / COLUMNS * CELL + 1;
                (y..y + SIDE)
                    .flat_map(|j| (x..x + SIDE).map(move |i| (i, j)))
                    .map(|xy| usize::from(frames.image[xy].a()))
                    .sum::<usize>()
            })
            .collect::<Vec<_>>();
        assert!(
            sums[0] > 0 && sums[frames.count - 1] > 0 && sums.windows(2).any(|w| w[0] != w[1]),
            "{name} missing frames"
        );
    }
}

#[test]
fn quick_dialog_native_tgs_render_visible_and_distinct_frames() {
    use std::hash::{Hash, Hasher};
    let still = render(Icon::Archive.bytes(), false).unwrap();
    assert_eq!(still.count, 1);
    assert_eq!(still.image.size, [CELL, CELL]);
    assert!(still.image.pixels.iter().any(|pixel| pixel.a() > 16));

    for (icon, count) in [
        (Icon::Archive, 50),
        (Icon::Delete, 38),
        (Icon::Disabled, 30),
        (Icon::Mute, 35),
        (Icon::Pin, 31),
        (Icon::Read, 35),
        (Icon::Unarchive, 50),
        (Icon::Unmute, 35),
        (Icon::Unpin, 48),
        (Icon::Unread, 36),
    ] {
        let a = render(icon.bytes(), true).unwrap();
        assert_eq!(a.count, count);
        assert_eq!(a.fps, 60.);
        let mut seen = std::collections::HashSet::new();
        for n in 0..count {
            let x = n % COLUMNS * CELL + 1;
            let y = n / COLUMNS * CELL + 1;
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            let mut opaque = 0;
            for row in 0..SIDE {
                let start = (y + row) * a.image.size[0] + x;
                let pixels = &a.image.pixels[start..start + SIDE];
                opaque += pixels.iter().filter(|c| c.a() > 16).count();
                pixels.hash(&mut hash);
            }
            if n == 0 || n + 1 == count {
                assert!(opaque > 8, "{icon:?} frame {n} is empty");
            }
            seen.insert(hash.finish());
        }
        assert!(seen.len() > 2, "{icon:?} remained static");
    }
}

#[test]
fn archive_search_illustrations_have_playable_frames(){
    for asset in [include_bytes!("../../../assets/icons/dialogs-search.tgs").as_slice(),
        include_bytes!("../../../assets/icons/dialogs-noresults.tgs").as_slice()] {
        let frames=render_sized(asset,true,100).unwrap();
        assert!(frames.count>1 && frames.fps>0.);
        assert!(frames.image.pixels.iter().filter(|p|p.a()!=0).count()>frames.count*100);
    }
}
