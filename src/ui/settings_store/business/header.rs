use std::{
    sync::{mpsc,Arc},
    time::{Duration, Instant},
};

use eframe::egui::{self, Color32, FontId, Rect, Sense, Vec2, vec2};
use serde_json::{Value, json};

use crate::{media::DecodedMedia, ui::theme::color};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Art {
    Hours,
    Replies,
    Location,
    Links,
    Greeting,
    Away,
    Bots,
    NoPlaces,
    Topics,
    TopicTabs,
    TopicList,
    StarReaction,
    StarReferral,
    Stats,
    StatsEarn,
    StatsBoosts,
    DirectMessages,
    Discussion,
    ChangeNumber,
    ReportDetails,
    Passkeys,
    LoginEmail,
    CloudIntro,
    CloudPassword,
    #[cfg(test)] CloudCheck,
    CloudHint,
    LocalPasscode,
    HistoryTtl,
}

impl Art {
    fn bytes(self) -> &'static [u8] {
        macro_rules! animation {
            ($name:literal) => {
                include_bytes!(concat!(
                    "../../../../.upstream/AyuGramDesktop/Telegram/Resources/animations/",
                    $name,
                    ".tgs"
                ))
            };
        }
        match self {
            Self::Hours => animation!("hours"),
            Self::Replies => animation!("writing"),
            Self::Location => animation!("location"),
            Self::Links => animation!("chat_link"),
            Self::Greeting => animation!("greeting"),
            Self::Away => animation!("sleep"),
            Self::Bots => animation!("settings/chat_automation"),
            Self::NoPlaces => animation!("noresults"),
            Self::Topics => animation!("edit_peers/topics"),
            Self::TopicTabs => animation!("edit_peers/topics_tabs"),
            Self::TopicList => animation!("edit_peers/topics_list"),
            Self::StarReaction => animation!("star_reaction/select"),
            Self::StarReferral => animation!("starref_link"),
            Self::DirectMessages => animation!("edit_peers/direct_messages"),
            Self::Stats => animation!("stats"),
            Self::StatsEarn => animation!("stats_earn"),
            Self::StatsBoosts => animation!("stats_boosts"),
            Self::Discussion => animation!("discussion"),
            Self::ChangeNumber => animation!("change_number"),
            Self::ReportDetails => animation!("blocked_peers_empty"),
            Self::Passkeys => animation!("passkeys"),
            Self::LoginEmail => animation!("cloud_password/email"),
            Self::CloudIntro => animation!("cloud_password/intro"),
            Self::CloudPassword => animation!("cloud_password/password_input"),
            #[cfg(test)] Self::CloudCheck => animation!("cloud_password/validate"),
            Self::CloudHint => animation!("cloud_password/hint"),
            Self::LocalPasscode => animation!("local_passcode_enter"),
            Self::HistoryTtl => animation!("ttl"),
        }
    }
}

enum Load {
    First(image::RgbaImage),
    Complete(anyhow::Result<DecodedMedia>),
}

#[derive(Default)]
pub struct State {
    art: Option<Art>,
    side: u32,
    loading: Option<mpsc::Receiver<Load>>,
    playback: Option<(Instant, Arc<DecodedMedia>)>,
    texture: Option<egui::TextureHandle>,
    frame: Option<usize>,
    password: PasswordMotion,
    play_layout: bool,
}

// InteractiveLottieIcon in settings_cloud_password_input.cpp uses only the
// first half of the timeline. Reversals start at the currently drawn frame.
#[derive(Default)]
struct PasswordMotion { covered:bool, start:usize, since:Option<Instant> }

impl PasswordMotion {
    fn index(&self,now:Instant,interval:Duration,count:usize,animate:bool)->(usize,bool){
        let end=if self.covered{(count/2).saturating_sub(1)}else{0};
        let Some(since)=self.since.filter(|_|animate) else{return (end,false);};
        let steps=(now.saturating_duration_since(since).as_nanos()/interval.as_nanos().max(1)) as usize;
        let at=if end>=self.start {self.start.saturating_add(steps).min(end)}else{self.start.saturating_sub(steps).max(end)};
        (at,at!=end)
    }
}

impl State{
    pub(in crate::ui) fn replay(&mut self) {
        if let Some((time, _)) = &mut self.playback {
            *time = Instant::now();
        }
        self.play_layout = true;
    }
    pub(crate) fn password_present(&mut self,ctx:&egui::Context,present:bool){
        if self.password.covered==present{return;}
        self.password=PasswordMotion{covered:present,start:self.frame.unwrap_or(0),since:self.frame.map(|_|Instant::now())};
        ctx.request_repaint();
    }
}

pub(crate) fn show(ui: &mut egui::Ui, state: &mut State, art: Art, about: &str) {
    let width = ui.available_width();
    let mut job = egui::text::LayoutJob::simple(
        about.into(),
        FontId::proportional(13.),
        color("windowSubTextFg"),
        (width - 44.).max(1.),
    );
    job.halign = egui::Align::Center;
    job.sections[0].format.line_height = Some(18.);
    let label = ui.fonts_mut(|font| font.layout_job(job));
    let (rect, _) =
        ui.allocate_exact_size(vec2(width, 120. + label.size().y + 17.), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    ui.painter().rect_filled(rect, 0, color("boxDividerBg"));
    ui.painter().galley(
        rect.center_top() + vec2(0., 120.),
        label,
        Color32::PLACEHOLDER,
    );
    paint(
        ui,
        state,
        art,
        Rect::from_center_size(rect.center_top() + vec2(0., 65.), Vec2::splat(100.)),
    );
}

pub(crate) fn paint(ui: &egui::Ui, state: &mut State, art: Art, rect: Rect) {
    paint_tinted(ui, state, art, rect, Color32::WHITE);
}

pub(crate) fn paint_tinted(ui: &egui::Ui, state: &mut State, art: Art, rect: Rect, tint: Color32) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let ctx = ui.ctx();
    let side = (rect.width() * ctx.pixels_per_point()).round().clamp(80., 150.) as u32;
    let cache = egui::Id::unique("settings-last-bundled-animation");
    if state.art != Some(art) || state.side != side {
        *state = State { art: Some(art), side, ..Default::default() };
        // Keep just the last bundled clip, including when the help box reuses it.
        let cached = ctx.data(|d| d.get_temp::<(Art,u32,Arc<DecodedMedia>)>(cache));
        if let Some((_, _, media)) = cached.filter(|(a,s,_)| (*a,*s)==(art,side)) {
            state.playback = Some((Instant::now(), media));
        } else {
            let (send, receive) = mpsc::sync_channel(2);
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let result = decode_assets(art, side, Some(&|preview| {
                    if let Some(frame) = preview.frames.into_iter().next() {
                        let _ = send.send(Load::First(frame));
                        ctx.request_repaint();
                    }
                }));
                let _ = send.send(Load::Complete(result));
                ctx.request_repaint();
            });
            state.loading = Some(receive);
        }
    }
    while let Some(loading) = &state.loading {
        match loading.try_recv() {
            Ok(Load::First(frame)) => upload(ctx,&mut state.texture,&frame),
            Ok(Load::Complete(result)) => {
                state.loading = None;
                match result {
                    Ok(media) => {
                        let media=Arc::new(media);
                        ctx.data_mut(|d|d.insert_temp(cache,(art,side,media.clone())));
                        state.playback = Some((Instant::now(), media));
                    },
                    Err(error) => tracing::warn!(%error, "Settings header animation could not be decoded"),
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => state.loading = None,
            Err(mpsc::TryRecvError::Empty) => break,
        }
    }
    if let Some((started, media)) = &state.playback {
        let animate = crate::ui::power::effective(ui.ctx()).interface;
        let looping = matches!(art, Art::HistoryTtl | Art::Stats | Art::StatsEarn | Art::StatsBoosts);
        let time = if looping {
            let ms = media.deadlines.last().unwrap().as_millis().max(1);
            Duration::from_millis((started.elapsed().as_millis()%ms) as u64)
        } else {
            started.elapsed()
        };
        let interactive=art==Art::CloudPassword;
        let layout_button = matches!(art, Art::TopicTabs | Art::TopicList);
        let index = if layout_button && !state.play_layout {
            0
        } else if interactive {
            let interval=media.deadlines[0].max(Duration::from_millis(1));
            let (at,playing)=state.password.index(Instant::now(),interval,media.frames.len(),animate);
            if playing {ui.ctx().request_repaint_after(interval);}
            at
        } else if animate {
            media
                .deadlines
                .partition_point(|end| *end <= time)
                .min(media.frames.len() - 1)
        } else if matches!(art, Art::TopicTabs | Art::TopicList) {
            media.frames.len() - 1
        } else {
            0
        };
        if state.frame != Some(index) {
            upload(ctx,&mut state.texture,&media.frames[index]);
            state.frame = Some(index);
        }
        if layout_button && (!animate || !state.play_layout || index + 1 == media.frames.len()) {
            // Replay on a new click without decoding the illustrations again.
            state.play_layout = false;
        } else if interactive {
            // Keep the reversible frames until the field leaves the screen.
        } else if animate && (looping || index + 1 < media.frames.len()) {
            ui.ctx().request_repaint_after(
                media.deadlines[index]
                    .saturating_sub(time)
                    .max(Duration::from_millis(1)),
            );
        } else {
            state.playback = None;
        }
    }
    if let Some(texture) = &state.texture {
        crate::ui::paint_icon(ui.painter(), texture, rect, tint);
    }
}

fn upload(ctx:&egui::Context, texture:&mut Option<egui::TextureHandle>, frame:&image::RgbaImage){
    let image = egui::ColorImage::from_rgba_unmultiplied(
                [frame.width() as usize, frame.height() as usize],
                frame.as_raw(),
            );
            if let Some(texture) = texture {
                texture.set(image, egui::TextureOptions::LINEAR);
            } else {
                *texture = Some(ctx.load_texture(
                    "business-header",
                    image,
                    egui::TextureOptions::LINEAR,
                ));
            }
}

#[cfg(test)]
fn decode(art: Art, side:u32)->anyhow::Result<DecodedMedia>{decode_assets(art,side,None)}

fn decode_assets(art: Art, side: u32,preview:Option<&dyn Fn(DecodedMedia)>) -> anyhow::Result<DecodedMedia> {
    if art == Art::DirectMessages {
        return crate::telegram::stickers::render_tgs(art.bytes(), side, |source| {
            let mut animation: Value = serde_json::from_str(source)?;
            // In this bundled animation Merge/Add combines the non-overlapping
            // dots or punctuation before one solid fill. The compound path has
            // the same coverage and keeps all original per-path keyframes.
            // Do not make this substitution for arbitrary Telegram stickers.
            for layer in animation["layers"].as_array_mut().into_iter().flatten() {
                for shape in layer.get_mut("shapes").and_then(Value::as_array_mut).into_iter().flatten() {
                    if let Some(items) = shape.get_mut("it").and_then(Value::as_array_mut)
                        && let Some(at) = items.iter().position(|item| item["ty"] == "mm")
                        && matches!(items[at]["mm"].as_i64(), Some(1 | 2))
                        && items[..at].iter().all(|shape| shape["ty"] == "sh")
                        && items.get(at + 1).is_some_and(|paint| paint["ty"] == "fl")
                    {
                        items.remove(at);
                    }
                }
            }
            Ok(Some(animation.to_string()))
        }, preview, true);
    }
    if art == Art::CloudPassword {
        // The rig exported controls for the two arms. Their actual path
        // keyframes are baked in the TGS. Layer Control changes no pixels.
        return crate::telegram::stickers::render_tgs(art.bytes(), side, |json| {
            let mut source: Value = serde_json::from_str(json)?;
            for asset in source["assets"].as_array_mut().into_iter().flatten() {
                for layer in asset["layers"].as_array_mut().into_iter().flatten() {
                    if let Some(obj) = layer.as_object_mut()
                        && obj.get("ef").and_then(Value::as_array)
                            .is_some_and(|fx| fx.iter().all(|item| item["mn"] == "ADBE Layer Control"))
                    {
                        obj.remove("ef");
                    }
                }
            }
            Ok(Some(source.to_string()))
        },preview,true);
    }
    if art != Art::Replies {
        if !matches!(art, Art::TopicTabs | Art::TopicList) {
            return crate::telegram::stickers::render_tgs(art.bytes(), side, |_|Ok(None), preview,true);
        }
        let mut media = crate::telegram::stickers::render_tgs(art.bytes(), side, |source| {
            let mut animation: Value = serde_json::from_str(source)?;
            normalize_topic_illustrations(&mut animation);
            Ok(Some(animation.to_string()))
        },None,true)?;
        // The original topic-layout illustrations use their alpha as a
        // mask so the inactive and selected colors come from the theme.
        for frame in &mut media.frames {
            for pixel in frame.pixels_mut() {
                pixel.0[..3].fill(255);
            }
        }
        return Ok(media);
    }
    crate::telegram::stickers::render_tgs(art.bytes(), side, |source| {
        let mut animation: serde_json::Value = serde_json::from_str(source)?;
        // Keep the upstream paper's settled gradient. The renderer otherwise
        // falls back to an incorrect fill for this animated gradient.
        if let Some(layers) = animation["layers"].as_array_mut() {
            for layer in layers.iter_mut().filter(|layer| {
                layer["nm"]
                    .as_str()
                    .is_some_and(|name| matches!(name.trim(), "bend" | "bend matte"))
            }) {
                if let Some(groups) = layer["shapes"].as_array_mut() {
                    for group in groups {
                        if let Some(items) = group["it"].as_array_mut() {
                            for item in items.iter_mut().filter(|item| item["ty"] == "gf") {
                                if let Some(stops) = item["g"]["k"]["k"]
                                    .as_array()
                                    .and_then(|keys| keys.last())
                                    .and_then(|key| key["s"].as_array())
                                {
                                    item["g"]["k"] = serde_json::json!({ "a": 0, "k": stops });
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(Some(serde_json::to_string(&animation)?))
    },preview,true)
}

// These two bundled assets use a one-path Merge operator and split X/Y
// positions. A regular position property preserves their coordinates and
// keyframes on the sticker renderer.
fn normalize_topic_illustrations(v: &mut Value) {
    match v {
        Value::Object(map) => {
            if let Some(position) = map.get_mut("p")
                && position["s"] == true
                && position["y"]["k"].is_number()
            {
                let y = position["y"]["k"].clone();
                if position["x"]["a"] == 1 {
                    let mut frames = position["x"]["k"].clone();
                    if let Some(frames) = frames.as_array_mut() {
                        for frame in frames {
                            for field in ["s", "e"] {
                                if let Some(point) =
                                    frame.get_mut(field).and_then(Value::as_array_mut)
                                {
                                    point.push(y.clone());
                                }
                            }
                        }
                    }
                    *position = json!({"a":1,"k":frames});
                } else if position["x"]["k"].is_number() {
                    *position = json!({"a":0,"k":[position["x"]["k"],y]});
                }
            }
            for child in map.values_mut() {
                normalize_topic_illustrations(child);
            }
        }
        Value::Array(list) => {
            list.retain(|item| !(item["ty"] == "mm" && item["mm"] == 1));
            for child in list {
                normalize_topic_illustrations(child);
            }
        }
        _ => {}
    }
}

#[test]
fn password_cover_is_reversible_in_the_middle_and_honours_power_saving(){
    let t=Instant::now();
    let dt=Duration::from_millis(16);
    let mut m=PasswordMotion{covered:true,start:0,since:Some(t)};
    assert_eq!(m.index(t+dt*100,dt,60,true),(29,false));
    assert_eq!(m.index(t+dt*8,dt,60,true),(8,true));
    m=PasswordMotion{covered:false,start:8,since:Some(t+dt*8)};
    assert_eq!(m.index(t+dt*11,dt,60,true),(5,true));
    assert_eq!(m.index(t+dt*12,dt,60,false),(0,false));
    assert_eq!(m.index(t+dt*16,dt,60,true),(0,false));
}

#[test]
fn security_headers_decode_visible_animated_frames() {
    let mut failures = Vec::new();
    for (name, art) in [
        ("keys", Art::Passkeys), ("login", Art::LoginEmail), ("intro", Art::CloudIntro),
        ("password", Art::CloudPassword), ("check", Art::CloudCheck), ("hint", Art::CloudHint),
        ("local", Art::LocalPasscode), ("timer", Art::HistoryTtl),
    ] {
        match decode(art,100) {
            Ok(media) => {
                let last = media.frames.last().unwrap();
                if art == Art::Passkeys {
                    assert_eq!(media.frames.len(),157);
                    assert!(last.enumerate_pixels().filter(|(x,y,_)|*x<15 && *y>28 && *y<70).all(|(_,_,p)|p[3]==0),
                        "the Keyhole Wave must vanish with its zero-width stroke");
                }
                if !last.pixels().any(|pixel| pixel.0[3] > 128)
                    || !media.frames.iter().any(|frame| frame != last) {
                    failures.push(format!("{name} is empty or static"));
                }
            }
            Err(err) => failures.push(format!("{name}: {err:#}"))
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn channel_management_covers_play_and_end_on_visible_frames() {
    for art in [Art::StatsBoosts, Art::StatsEarn, Art::Stats, Art::DirectMessages, Art::Discussion, Art::Topics, Art::StarReferral] {
        let clip = decode(art, 80).unwrap_or_else(|error| panic!("{art:?}: {error}"));
        let last = clip.frames.last().unwrap();
        assert!(last.pixels().filter(|p| p[3] > 128).count() > 250);
        assert!(clip.frames.iter().any(|frame| frame != last));
    }
}

#[test]
fn topic_layout_assets_render_visible_frames() {
    for art in [Art::TopicTabs, Art::TopicList] {
        let decoded = decode(art, 80).unwrap();
        assert!(
            decoded
                .frames
                .last()
                .unwrap()
                .pixels()
                .any(|pixel| pixel.0[3] != 0)
        );
    }
}

#[test]
fn writing_animation_finishes_with_the_sources_neutral_paper() {
    let animation = decode(Art::Replies, 100).unwrap();
    assert!(animation.frames.len() > 1);
    let last = animation.frames.last().unwrap();
    let neutral = last
        .enumerate_pixels()
        .filter(|(x, y, p)| {
            (22..36).contains(x)
                && (23..75).contains(y)
                && p[3] > 230
                && p[0] > 150
                && p[0].abs_diff(p[2]) < 25
        })
        .count();
    assert!(neutral > 300, "only {neutral} neutral paper pixels");
}
