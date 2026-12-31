//! AyuGram (Radolyn), Ayu::Ui::Palette and ColorCutQuantizer. Reduce the thumbnail to 16
//! population-weighted swatches before scoring the six exclusive targets.
use eframe::egui::Color32;

#[derive(Clone, Copy)]
struct Bin {
    rgb: [u8; 3],
    count: u32,
}

#[derive(Clone, Copy)]
struct Color {
    rgb: [f32; 3],
    light: f32,
    sat: f32,
    count: u32,
}

impl Color {
    fn from_bin(bin: Bin) -> Option<Self> {
        let rgb = bin.rgb.map(|n| f32::from(n << 3) / 255.);
        let hi = rgb.into_iter().fold(0., f32::max);
        let lo = rgb.into_iter().fold(1., f32::min);
        let light = (hi + lo) * 0.5;
        if light <= 0.05 || light >= 0.95 {
            return None;
        }
        // Clamp as in ColorUtils::colorToHSL. A saturated shade may be
        // slightly above 1.0 after f32 subtraction, missing every target.
        let sat = ((hi - lo) / (1. - (light * 2. - 1.).abs())).clamp(0., 1.);
        let [r, g, b] = rgb;
        // RGBToHSL first computes the hue fraction, then scales to degrees.
        // Combining 60 * delta before the division shifts a few bright reds
        // across Palette's 10° exclusion threshold and changes later splits.
        if r == hi && g > b && sat <= 0.82 && (10.0..=37.0).contains(&(60. * ((g - b) / (hi - lo))))
        {
            return None;
        }
        Some(Self {
            rgb,
            light,
            sat,
            count: bin.count,
        })
    }
}

struct Bucket {
    bins: Vec<Bin>,
    volume: usize,
    axis: usize,
    count: u32,
}

// ColorCutQuantizer prioritizes the largest RGB volume. Push the upper
// split first so equal-volume buckets follow the same heap ordering.
impl Ord for Bucket {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.volume.cmp(&other.volume)
    }
}
impl PartialOrd for Bucket {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Bucket {
    fn eq(&self, other: &Self) -> bool {
        self.volume == other.volume
    }
}
impl Eq for Bucket {}

impl Bucket {
    fn new(bins: Vec<Bin>) -> Self {
        let mut min = [31; 3];
        let mut max = [0; 3];
        let mut count = 0;
        for bin in &bins {
            count += bin.count;
            for i in 0..3 {
                min[i] = min[i].min(bin.rgb[i]);
                max[i] = max[i].max(bin.rgb[i]);
            }
        }
        let widths = [0, 1, 2].map(|i| 1 + usize::from(max[i] - min[i]));
        let axis = (0..3).rev().max_by_key(|&i| widths[i]).unwrap();
        Self {
            bins,
            volume: widths.into_iter().product(),
            axis,
            count,
        }
    }
    fn split(mut self) -> (Self, Self) {
        self.bins.sort_unstable_by_key(|bin| {
            let mut order = bin.rgb;
            order.swap(0, self.axis);
            order
        });
        let mut sum = 0;
        let cut = self
            .bins
            .iter()
            .position(|b| {
                sum += b.count;
                sum >= self.count / 2
            })
            .unwrap_or(0);
        let right = self.bins.split_off((cut + 1).min(self.bins.len() - 1));
        (Self::new(self.bins), Self::new(right))
    }
    fn average(self) -> Option<Color> {
        let mut sums = [0; 3];
        for bin in self.bins {
            for (v, c) in sums.iter_mut().zip(bin.rgb) {
                *v += u32::from(c) * bin.count;
            }
        }
        let rgb = sums.map(|s| ((s + self.count / 2) / self.count) as u8);
        Color::from_bin(Bin {
            rgb,
            count: self.count,
        })
    }
}

fn swatches(pixels: &[Color32]) -> Vec<Color> {
    let mut hist = vec![0u32; 1 << 15];
    for p in pixels {
        let index = (usize::from(p.r() >> 3) << 10)
            | (usize::from(p.g() >> 3) << 5)
            | usize::from(p.b() >> 3);
        hist[index] += 1;
    }
    let bins: Vec<_> = hist
        .into_iter()
        .enumerate()
        .filter(|(_, count)| *count != 0)
        .filter_map(|(k, count)| {
            let bin = Bin {
                rgb: [(k >> 10) as u8, ((k >> 5) & 31) as u8, (k & 31) as u8],
                count,
            };
            Color::from_bin(bin).map(|_| bin)
        })
        .collect();
    if bins.len() <= 16 {
        return bins.into_iter().filter_map(Color::from_bin).collect();
    }
    let mut boxes = std::collections::BinaryHeap::with_capacity(16);
    boxes.push(Bucket::new(bins));
    while boxes.len() < 16 {
        let Some(next) = boxes.pop() else { break };
        if next.bins.len() <= 1 {
            boxes.push(next);
            break;
        }
        let (lower, upper) = next.split();
        boxes.push(upper);
        boxes.push(lower);
    }
    std::iter::from_fn(|| boxes.pop())
        .filter_map(Bucket::average)
        .collect()
}

pub(super) fn choose(pixels: &[Color32]) -> Option<([f32; 3], f32)> {
    let palette = swatches(pixels);
    let dominant = *palette.iter().rev().max_by_key(|s| s.count)?;
    let mut used = Vec::with_capacity(6);
    let mut selected = [None; 6];
    for (k, slot) in selected.iter_mut().enumerate() {
        let (low, ideal, high) = match k % 3 {
            0 => (0.55, 0.74, 1.),
            1 => (0.3, 0.5, 0.7),
            _ => (0., 0.26, 0.45),
        };
        let (min, sat, max) = if k < 3 {
            (0.35, 1., 1.)
        } else {
            (0., 0.3, 0.4)
        };
        let mut best = 0.;
        for (i, c) in palette.iter().enumerate() {
            if used.contains(&c.rgb)
                || !(low..=high).contains(&c.light)
                || !(min..=max).contains(&c.sat)
            {
                continue;
            }
            let score = 0.24 * (1. - (c.sat - sat).abs())
                + 0.52 * (1. - (c.light - ideal).abs())
                + 0.24 * (c.count as f32 / dominant.count as f32);
            if score > best {
                best = score;
                *slot = Some(i)
            }
        }
        if let Some(i) = *slot {
            used.push(palette[i].rgb);
        }
    }
    let c = selected[2]
        .or(selected[4])
        .or(selected[5])
        .map_or(dominant, |i| palette[i]);
    Some((c.rgb, c.light))
}

#[test]
fn full_range_palette_is_bounded_and_scores_vibrance() {
    let mut image = (0..=255)
        .map(|n| Color32::from_rgb(n, n, 255 - n))
        .collect::<Vec<_>>();
    image.extend(std::iter::repeat_n(Color32::from_rgb(136, 8, 8), 150));
    let colors = swatches(&image);
    assert!(!colors.is_empty() && colors.len() <= 16);
    let ([r, g, b], _) = choose(&image).unwrap();
    assert!(r > g && r > b);
    assert!(choose(&[Color32::BLACK, Color32::WHITE]).is_none());
}

#[test]
fn saturated_dark_red_is_not_lost_to_float_rounding() {
    let mut pixels = vec![Color32::GRAY; 100];
    pixels.push(Color32::from_rgb(80, 0, 0));
    let ([red, green, blue], _) = choose(&pixels).unwrap();
    assert_eq!([red, green, blue], [80.0 / 255.0, 0., 0.]);
}

#[test]
fn red_edge_uses_the_hsl_hue_before_scaling_to_degrees() {
    for rgb in [[20, 5, 2], [21, 6, 3]] {
        assert!(Color::from_bin(Bin { rgb, count: 1 }).is_some());
    }
    assert!(
        Color::from_bin(Bin {
            rgb: [20, 6, 2],
            count: 1
        })
        .is_none()
    );
}
