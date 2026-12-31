use crate::telegram::{media_view::PlaybackSource, stories::VideoFile};
use eframe::egui::Rect;
use std::{cell::Cell, os::windows::ffi::OsStrExt, sync::Arc};
use windows::{
    Win32::{
        Foundation::{HWND, POINT, RPC_E_CHANGED_MODE},
        Media::MediaFoundation::{
            IMFPMediaPlayer, MF_E_ATTRIBUTENOTFOUND, MF_E_INVALIDREQUEST,
            MFP_MEDIAPLAYER_STATE_STOPPED, MFP_OPTION_NONE, MFP_POSITIONTYPE_100NS,
            MFPCreateMediaPlayer,
        },
        System::Com::{
            COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize,
            StructuredStorage::PropVariantToInt64,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GWLP_HWNDPARENT, SWP_NOACTIVATE, SWP_NOZORDER,
            SWP_SHOWWINDOW, SetParent, SetWindowLongPtrW, SetWindowPos, WINDOW_EX_STYLE, WS_CHILD,
            WS_DISABLED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
        },
    },
    core::{PCWSTR, Result, w},
};

struct Apartment(bool);
impl Apartment {
    fn enter() -> Result<Self> {
        let result = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if result == RPC_E_CHANGED_MODE {
            return Ok(Self(false));
        }
        result.ok()?;
        Ok(Self(true))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() }
        }
    }
}
struct Child(HWND);
impl Drop for Child {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

// Both the PiP panel and the owned MFPlay surface need the same shape.
// Extend the mask past a docked edge so only the exposed corners are round.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::ui) struct Corners {
    pub radius: i32,
    pub attached: [bool; 4],
}

impl Corners {
    fn clip(self, region: windows_sys::Win32::Graphics::Gdi::HRGN, w: i32, h: i32) {
        use windows_sys::Win32::Graphics::Gdi::{
            CombineRgn, CreateRoundRectRgn, DeleteObject, RGN_AND,
        };
        let r = self.radius;
        if r <= 0 || w <= 0 || h <= 0 || region.is_null() {
            return;
        }
        let [l, t, right, b] = self.attached.map(|edge| if edge { r } else { 0 });
        unsafe {
            let mask = CreateRoundRectRgn(-l, -t, w + right + 1, h + b + 1, 2 * r, 2 * r);
            if !mask.is_null() {
                CombineRgn(region, region, mask, RGN_AND);
                DeleteObject(mask);
            }
        }
    }

    pub(in crate::ui) fn apply(self, window: isize, width: i32, height: i32) {
        use windows_sys::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, SetWindowRgn};
        unsafe {
            let region = CreateRectRgn(0, 0, width, height);
            if !region.is_null() {
                self.clip(region, width, height);
                if SetWindowRgn(window as _, region, 1) == 0 {
                    DeleteObject(region);
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Placement {
    area: [i32; 8],
    corners: Corners,
    holes: [Option<[i32; 4]>; 7],
}

pub(in crate::ui) struct Player {
    media: IMFPMediaPlayer,
    child: Child,
    owner: Cell<isize>,
    floating_surface: bool,
    placed: Cell<Option<Placement>>,
    audio: Cell<Option<bool>>,
    muted: Cell<Option<bool>>,
    silent_seek: Cell<bool>,
    advanced: Cell<bool>,
    duration_hint: Option<f32>,
    last_position: Cell<f32>,
    last_play: Cell<Option<std::time::Instant>>,
    _file: PlaybackSource,
    _apartment: Apartment,
}
impl Player {
    pub fn new(file: Arc<VideoFile>, owner: isize) -> Result<Self> {
        Self::open(PlaybackSource::File(file), owner)
    }

    pub fn open(file: PlaybackSource, owner: isize) -> Result<Self> {
        Self::open_surface(file, owner, false)
    }

    pub(crate) fn open_viewer(file: PlaybackSource, owner: isize) -> Result<Self> {
        Self::open_surface(file, owner, true)
    }

    fn open_surface(file: PlaybackSource, owner: isize, floating_surface: bool) -> Result<Self> {
        let apartment = Apartment::enter()?;
        let path: Vec<u16> = match &file {
            PlaybackSource::File(file) => file.0.as_os_str().encode_wide().chain([0]).collect(),
            PlaybackSource::Stream(stream) => stream.url.encode_utf16().chain([0]).collect(),
        };
        unsafe {
            // DWM does not composite the decoded child of a transparent GL viewport.
            // In that viewer, render into an owned popup whose hit test passes through to egui.
            let extended = if floating_surface {
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW
            } else {
                WINDOW_EX_STYLE(0)
            };
            let style = if floating_surface {
                WS_POPUP
            } else {
                WS_CHILD | WS_DISABLED | WS_VISIBLE
            };
            let child = Child(CreateWindowExW(
                extended,
                w!("STATIC"),
                w!(""),
                style,
                0,
                0,
                1,
                1,
                Some(HWND(owner as _)),
                None,
                None,
                None,
            )?);
            if floating_surface {
                use windows_sys::Win32::UI::Shell::SetWindowSubclass;
                if !crate::ui::window::capture::protect_surface(child.0.0) {
                    return Err(windows::core::Error::from_thread());
                }
                if SetWindowSubclass(child.0.0, Some(video_hit_test), 1, 0) == 0 {
                    return Err(windows::core::Error::from_thread());
                }
            }
            let mut media = None;
            MFPCreateMediaPlayer(
                PCWSTR(path.as_ptr()),
                false,
                MFP_OPTION_NONE,
                None,
                Some(child.0),
                Some(&mut media),
            )?;
            Ok(Self {
                media: media.unwrap(),
                child,
                owner: Cell::new(owner),
                floating_surface,
                placed: Cell::new(None),
                audio: Cell::new(None),
                muted: Cell::new(None),
                silent_seek: Cell::new(false),
                advanced: Cell::new(false),
                duration_hint: None,
                last_position: Cell::new(0.),
                last_play: Cell::new(None),
                _file: file,
                _apartment: apartment,
            })
        }
    }

    pub(in crate::ui) fn source(&self) -> &PlaybackSource {
        &self._file
    }
    pub(crate) fn reparent(&self, owner: isize) -> Result<()> {
        if self.owner.get() != owner {
            self.place(Rect::ZERO, 1.)?;
            unsafe {
                if self.floating_surface {
                    SetWindowLongPtrW(self.child.0, GWLP_HWNDPARENT, owner);
                } else {
                    SetParent(self.child.0, Some(HWND(owner as _)))?;
                }
            }
            self.owner.set(owner);
            self.placed.set(None);
        }
        Ok(())
    }
    pub fn set_muted(&self, muted: bool) -> Result<()> {
        if self.muted.get() == Some(muted) || self.has_audio() == Some(false) {
            return Ok(());
        }
        if !self.silent_seek.get() {
            unsafe {
                self.media.SetMute(muted)?;
            }
        }
        self.muted.set(Some(muted));
        Ok(())
    }
    pub fn has_audio(&self) -> Option<bool> {
        if let Some(audio) = self.audio.get() {
            return Some(audio);
        }
        unsafe {
            let item = self.media.GetMediaItem().ok()?;
            let mut audio = windows::core::BOOL::default();
            item.HasAudio(Some(&mut audio), None).ok()?;
            let value = Some(audio.as_bool());
            self.audio.set(value);
            value
        }
    }
    // Fragmented Telegram MP4s can have no MF_PD_DURATION even after
    // loading the whole file. A missing attribute is different from a player
    // that's still opening. Use the document duration only in the former case.
    pub(in crate::ui) fn with_duration_hint(mut self, seconds: Option<f64>) -> Self {
        self.duration_hint = seconds
            .map(|s| s as f32)
            .filter(|s| s.is_finite() && *s > 0.);
        self
    }

    fn duration(&self) -> Result<f32> {
        unsafe {
            match self.media.GetDuration(&MFP_POSITIONTYPE_100NS) {
                Ok(value) => {
                    let seconds = PropVariantToInt64(&value)? as f32 / 1e7;
                    Ok(if seconds > 0. {
                        seconds
                    } else {
                        self.duration_hint.unwrap_or(0.)
                    })
                }
                Err(e)
                    if e.code() == MF_E_ATTRIBUTENOTFOUND && self.media.GetMediaItem().is_ok() =>
                {
                    self.duration_hint.ok_or(e)
                }
                Err(e) => Err(e),
            }
        }
    }
    pub fn ready(&self) -> bool {
        self.duration().is_ok_and(|seconds| seconds > 0.)
    }
    pub fn video_aspect(&self) -> Option<f32> {
        self.video_dimensions().map(|size| size.x / size.y)
    }
    pub(crate) fn video_dimensions(&self) -> Option<eframe::egui::Vec2> {
        use windows::Win32::Foundation::SIZE;
        let (mut native, mut aspect) = (SIZE::default(), SIZE::default());
        unsafe {
            self.media
                .GetNativeVideoSize(Some(&mut native), Some(&mut aspect))
        }
        .ok()?;
        if native.cx <= 0 || native.cy <= 0 {
            return None;
        }
        let width = if aspect.cx > 0 && aspect.cy > 0 {
            (f64::from(native.cy) * f64::from(aspect.cx) / f64::from(aspect.cy)).round() as f32
        } else {
            native.cx as f32
        };
        Some(eframe::egui::vec2(width, native.cy as f32))
    }

    pub fn position(&self) -> Result<(f32, f32)> {
        unsafe {
            let len = self.duration()?;
            if self.media.GetState()? == MFP_MEDIAPLAYER_STATE_STOPPED {
                let position = if self.advanced.get() {
                    len
                } else {
                    self.last_position.get()
                };
                return Ok((position, len));
            }
            let pos = match self.media.GetPosition(&MFP_POSITIONTYPE_100NS) {
                Ok(position) => PropVariantToInt64(&position)? as f32 / 1e7,
                Err(error) if error.code() == MF_E_INVALIDREQUEST => self.last_position.get(),
                Err(error) => return Err(error),
            };
            if pos > 0. {
                self.advanced.set(true);
            }
            self.last_position.set(pos);
            Ok((pos, len))
        }
    }
    pub fn pending_start(&self) -> bool {
        !self.advanced.get()
            && self
                .last_play
                .get()
                .is_none_or(|time| time.elapsed() >= std::time::Duration::from_millis(250))
            && unsafe { self.media.GetState() }.ok() == Some(MFP_MEDIAPLAYER_STATE_STOPPED)
    }
    pub fn rewind_if_ended(&self) -> Result<()> {
        use windows::Win32::System::{Com::StructuredStorage::PROPVARIANT, Variant::VT_I8};

        if self.advanced.get() && unsafe { self.media.GetState()? } == MFP_MEDIAPLAYER_STATE_STOPPED
        {
            let mut start = PROPVARIANT::default();
            unsafe {
                (*start.Anonymous.Anonymous).vt = VT_I8;
                self.media.SetPosition(&MFP_POSITIONTYPE_100NS, &start)?;
            }
            self.advanced.set(false);
            self.last_position.set(0.);
            self.playing(true)?;
        }
        Ok(())
    }
    // A video note renders the requested frame independently of MFPlay.
    // Only release the muted preroll after the audio clock has caught up.
    pub(in crate::ui) fn finish_seek(&self) -> Result<()> {
        if self.silent_seek.get() {
            unsafe { self.media.SetMute(self.muted.get().unwrap_or(false))? };
            self.silent_seek.set(false);
        }
        Ok(())
    }
    pub fn playing(&self, value: bool) -> Result<()> {
        self.last_play.set(value.then(std::time::Instant::now));
        unsafe {
            if value {
                self.finish_seek()?;
                self.media.Play()
            } else {
                self.media.Pause()
            }
        }
    }
    pub(crate) fn frame_rate(&self) -> Option<f32> {
        use windows::Win32::{
            Storage::EnhancedStorage::PKEY_Video_FrameRate,
            System::Com::StructuredStorage::{PropVariantClear, PropVariantToUInt32},
        };
        unsafe {
            let item = self.media.GetMediaItem().ok()?;
            let mut rate = item
                .GetMetadata()
                .ok()?
                .GetValue(&PKEY_Video_FrameRate)
                .ok()?;
            let milli = PropVariantToUInt32(&rate).ok();
            let _ = PropVariantClear(&mut rate);
            milli
                .filter(|v| (1..=1000000).contains(v))
                .map(|v| v as f32 / 1000.)
        }
    }

    pub(crate) fn seek(&self, seconds: f32) -> Result<()> {
        self.seek_to(seconds, false)
    }

    pub(in crate::ui) fn seek_to_play(&self, seconds: f32) -> Result<()> {
        self.seek_to(seconds, true)
    }

    fn seek_to(&self, seconds: f32, resume: bool) -> Result<()> {
        use windows::Win32::System::{Com::StructuredStorage::PROPVARIANT, Variant::VT_I8};
        let mut time = PROPVARIANT::default();
        let stopped = unsafe { self.media.GetState()? } == MFP_MEDIAPLAYER_STATE_STOPPED;
        unsafe {
            let value = &mut *time.Anonymous.Anonymous;
            value.vt = VT_I8;
            value.Anonymous.hVal = (seconds.max(0.) as f64 * 10_000_000.).round() as i64;
            // Start a paused presentation silently before SetPosition. Seeking
            // from PAUSED directly can stall the native clock. A frame step
            // keeps the pause. A released scrubber continues in the same run.
            let pause = self.last_play.get().is_none();
            if pause {
                if !self.silent_seek.get() && self.has_audio() == Some(true) {
                    self.media.SetMute(true)?;
                    self.silent_seek.set(true);
                }
                self.media.Play()?;
            }
            let seek = self.media.SetPosition(&MFP_POSITIONTYPE_100NS, &time);
            if pause && (!resume || seek.is_err()) {
                self.media.Pause()?;
            }
            seek?;
            if resume {
                self.last_play.set(Some(std::time::Instant::now()));
            }
        }
        if stopped {
            self.advanced.set(false);
        }
        // An asynchronous GetPosition can report MF_E_INVALIDREQUEST until
        // SetPosition completes. For a running seek retain the last sample,
        // not the requested timestamp: the audio gate needs a real clock.
        if !resume {
            self.last_position.set(seconds.max(0.));
        }
        Ok(())
    }
    pub(crate) fn set_volume(&self, volume: f32) -> Result<()> {
        unsafe { self.media.SetVolume(volume.clamp(0., 1.)) }
    }
    pub(crate) fn set_rate(&self, rate: f32) -> Result<()> {
        unsafe { self.media.SetRate(rate) }
    }
    pub fn place(&self, rect: Rect, scale: f32) -> Result<()> {
        self.place_with_overlay(rect, 0., 0., scale)
    }
    pub fn place_with_overlay(
        &self,
        rect: Rect,
        top_exclude: f32,
        bottom_exclude: f32,
        scale: f32,
    ) -> Result<()> {
        self.place_clipped(
            rect,
            top_exclude,
            bottom_exclude,
            0.,
            0.,
            scale,
            [None; 7],
            Corners::default(),
        )
    }
    pub(crate) fn place_floating(
        &self,
        rect: Rect,
        top: f32,
        bottom: f32,
        center: f32,
        scale: f32,
        corners: Corners,
    ) -> Result<()> {
        self.place_clipped(rect, top, bottom, 0., center, scale, [None; 7], corners)
    }
    pub fn place_preview(&self, rect: Rect, round_top: bool, scale: f32) -> Result<()> {
        self.place_clipped(
            rect,
            0.,
            0.,
            if round_top { 17. } else { -17. },
            0.,
            scale,
            [None; 7],
            Corners::default(),
        )
    }
    pub(crate) fn place_in_viewer(
        &self,
        rect: Rect,
        scale: f32,
        covers: [Option<Rect>; 7],
    ) -> Result<()> {
        self.place_clipped(rect, 0., 0., 0., 0., scale, covers, Corners::default())
    }
    fn place_clipped(
        &self,
        rect: Rect,
        top_exclude: f32,
        bottom_exclude: f32,
        signed_radius: f32,
        center_radius: f32,
        scale: f32,
        covers: [Option<Rect>; 7],
        corners: Corners,
    ) -> Result<()> {
        use windows_sys::Win32::Graphics::Gdi::{
            CombineRgn, CreateEllipticRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject,
            RGN_DIFF, SetWindowRgn,
        };
        let mut area = [
            rect.left(),
            rect.top(),
            rect.width(),
            rect.height(),
            top_exclude,
            bottom_exclude,
            signed_radius,
            center_radius,
        ]
        .map(|v| (v * scale).round() as i32);
        let holes = covers.map(|cover| {
            let hole = cover?.intersect(rect);
            hole.is_positive().then(|| {
                [
                    hole.left() - rect.left(),
                    hole.top() - rect.top(),
                    hole.right() - rect.left(),
                    hole.bottom() - rect.top(),
                ]
                .map(|v| (v * scale).round() as i32)
            })
        });
        if self.floating_surface {
            let mut origin = POINT {
                x: area[0],
                y: area[1],
            };
            let result = unsafe {
                windows_sys::Win32::Graphics::Gdi::ClientToScreen(
                    self.owner.get() as _,
                    (&mut origin as *mut POINT).cast(),
                )
            };
            if result == 0 {
                return Err(windows::core::Error::from_thread());
            }
            (area[0], area[1]) = (origin.x, origin.y);
        }
        let placement = Placement {
            area,
            holes,
            corners,
        };
        if self.placed.get() != Some(placement) {
            unsafe {
                SetWindowPos(
                    self.child.0,
                    None,
                    area[0],
                    area[1],
                    area[2],
                    area[3],
                    SWP_NOACTIVATE
                        | SWP_NOZORDER
                        | if self.floating_surface && area[2] > 0 && area[3] > 0 {
                            SWP_SHOWWINDOW
                        } else {
                            Default::default()
                        },
                )?;
                // Clip the child window rather than changing the decoded video's aspect fit.
                let top = area[4].clamp(0, area[3]);
                let bottom = (area[3] - area[5]).clamp(top, area[3]);
                let radius = area[6].abs();
                let region = if radius == 0 {
                    CreateRectRgn(0, top, area[2], bottom)
                } else {
                    let top = if area[6] < 0 { -radius } else { top };
                    let bottom = if area[6] > 0 { bottom + radius } else { bottom };
                    CreateRoundRectRgn(0, top, area[2] + 1, bottom + 1, radius * 2, radius * 2)
                };
                if region.is_null() {
                    return Err(windows::core::Error::from_thread());
                }
                corners.clip(region, area[2], area[3]);
                if area[7] > 0 {
                    let (x, y, r) = (area[2] / 2, area[3] / 2, area[7]);
                    let center = CreateEllipticRgn(x - r, y - r, x + r, y + r);
                    if !center.is_null() {
                        CombineRgn(region, region, center, RGN_DIFF);
                        DeleteObject(center);
                    }
                }
                for [left, top, right, bottom] in holes.into_iter().flatten() {
                    let hole = CreateRectRgn(left, top, right, bottom);
                    if !hole.is_null() {
                        CombineRgn(region, region, hole, RGN_DIFF);
                        DeleteObject(hole);
                    }
                }
                if SetWindowRgn(self.child.0.0, region, 1) == 0 {
                    let error = windows::core::Error::from_thread();
                    DeleteObject(region);
                    return Err(error);
                }
                // Windows owns the region after SetWindowRgn succeeds.
                // Frames repaint automatically during playback; resize also updates a paused frame.
                let _ = self.media.UpdateVideo();
            }
            self.placed.set(Some(placement));
        }
        Ok(())
    }
}
unsafe extern "system" fn video_hit_test(
    window: windows_sys::Win32::Foundation::HWND,
    message: u32,
    wparam: usize,
    lparam: isize,
    _: usize,
    _: usize,
) -> isize {
    use windows_sys::Win32::UI::{
        Shell::DefSubclassProc,
        WindowsAndMessaging::{HTTRANSPARENT, WM_NCHITTEST},
    };
    if message == WM_NCHITTEST {
        HTTRANSPARENT as isize
    } else {
        unsafe { DefSubclassProc(window, message, wparam, lparam) }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        unsafe {
            let _ = self.media.Shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::{
        Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_POPUP,
        },
        core::w,
    };

    #[test]
    fn plays_h264_in_child_window_and_releases_temporary_file() {
        play_fixture(include_bytes!("test-h264.mp4"), false);
    }
    #[test]
    fn detects_aac_track_and_controls_real_player_volume() {
        play_fixture(include_bytes!("test-h264-aac.mp4"), true);
    }

    #[test]
    fn plays_fragmented_mp4_without_a_media_foundation_duration() {
        // The existing synthetic H.264 + AAC clip remuxed using empty_moov,
        // frag_keyframe and skip_trailer. Telegram supplies duration separately.
        play_fixture(include_bytes!("test-fragmented.mp4"), true);
    }

    #[test]
    fn plays_a_seekable_http_source() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let data = include_bytes!("test-h264-aac.mp4");
        let stream = runtime
            .block_on(crate::telegram::media_view::stream::Stream::listen(
                data.len() as u64,
                "video/mp4",
                "mp4",
                |offset| {
                    let start = offset as usize;
                    std::future::ready(Ok(Arc::new(data[start..].to_vec())))
                },
            ))
            .unwrap();
        play_source(PlaybackSource::Stream(Arc::new(stream)), true);
    }
    fn play_fixture(data: &[u8], audio: bool) {
        let path = std::env::temp_dir().join(format!(
            "rayugram-test-h264-{}-{audio}.mp4",
            std::process::id()
        ));
        std::fs::write(&path, data).unwrap();
        play_source(
            PlaybackSource::File(Arc::new(VideoFile(path.clone()))),
            audio,
        );
        assert!(!path.exists());
    }

    fn play_source(source: PlaybackSource, audio: bool) {
        let owner = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                320,
                240,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        let player = Player::open(source, owner.0 as isize)
            .unwrap()
            .with_duration_hint(Some(1.55));
        player
            .place(
                Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(120., 90.)),
                1.,
            )
            .unwrap();
        let mut started = false;
        let start = std::time::Instant::now();
        let (pos, len) = loop {
            use windows::Win32::UI::WindowsAndMessaging::{
                DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
            };
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if player.ready() && (!started || player.pending_start()) {
                if audio {
                    player.set_muted(true).unwrap();
                }
                player.playing(true).unwrap();
                started = true;
            }
            let state = unsafe { player.media.GetState() }.unwrap();
            let position = player.position();
            if let Ok((pos, len)) = position
                && pos > 0.05
            {
                break (pos, len);
            }
            assert!(
                start.elapsed().as_secs() < 5,
                "state {state:?} position {position:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        assert!(pos > 0.05 && len > 1.5 && len < 2.5, "{pos}/{len}");
        assert_eq!(player.has_audio(), Some(audio));
        player
            .place_with_overlay(
                Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(120., 90.)),
                10.,
                15.,
                1.,
            )
            .unwrap();
        unsafe {
            let mut rect = windows_sys::Win32::Foundation::RECT::default();
            assert_ne!(
                windows_sys::Win32::Graphics::Gdi::GetWindowRgnBox(player.child.0.0, &mut rect),
                0
            );
            assert_eq!(
                (rect.left, rect.top, rect.right, rect.bottom),
                (0, 10, 120, 75)
            );
        }
        player.playing(false).unwrap();
        if audio {
            assert!(unsafe { player.media.GetMute() }.unwrap().as_bool());
            player.set_muted(false).unwrap();
            assert!(!unsafe { player.media.GetMute() }.unwrap().as_bool());
        }
        drop(player);
        unsafe {
            DestroyWindow(owner).unwrap();
        }
    }
    use eframe::egui;
}
