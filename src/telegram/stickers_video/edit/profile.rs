//! ProfileVideoEditorData in editor/video/video_editor_layer.cpp.
//! Cover and movie come from the same edit in original presentation time.
use super::*;

const SIDE: u32 = 800;
pub(crate) const MAX_CLIP: u64 = 9_600;
pub(crate) const MIN_CLIP: u64 = 1_000;

pub(super) fn profile_bitrate(fps: f64) -> u64 {
    (f64::from(SIDE * SIDE) * fps * 0.07).clamp(600_000., 6_800_000.) as u64
}
pub(crate) fn estimate(ms: u64, fps: f64, original: u64) -> u64 {
    // media_video_encode.cpp::EstimateTranscodedSize, no audio track.
    let fps = if (1.0..=30.).contains(&fps) { fps } else { 30. };
    let wanted = profile_bitrate(fps);
    let rate = if original > 0 {
        wanted.min(original)
    } else {
        wanted
    };
    (2_000. + (12. * fps + rate as f64 / 8.) * ms as f64 / 1_000.).round() as u64
}

fn output_time(at: u64, end: u64) -> u64 {
    // Bresenham-like 33/34 ms grid. The last frame owns any fractional
    // tail; never encode extra frames just because the input is > 30 Hz.
    if at >= end {
        return end;
    }
    // First 30 Hz tick whose rounded millisecond timestamp is >= at.
    // Applying ceil directly to an already rounded 67 ms would skip a frame.
    let tick = (at * 30).saturating_sub(15).div_ceil(1000);
    ((tick * 1000 + 15) / 30).min(end)
}

pub(crate) fn encode_profile(bytes: &[u8], edit: Edit) -> Result<(Vec<u8>, RgbaImage, f64)> {
    let length = edit.end.saturating_sub(edit.start);
    ensure!(
        (1..=MAX_CLIP).contains(&length),
        "Недопустимая длительность видео."
    );
    let cover = edit.cover.clamp(edit.start, edit.end - 1);
    let mut output = Export::new(edit, (SIDE, SIDE), Usage::Profile)?;
    let mut preview = None;
    visit(bytes, Usage::Profile, |_, count, duration, a, b, source| {
        ensure!(
            edit.end <= duration.as_millis() as u64
                && length >= MIN_CLIP.min(duration.as_millis() as u64),
            "Проверьте границы видео."
        );
        let from = (a.as_millis() as u64).max(edit.start);
        let to = (b.as_millis() as u64).min(edit.end);
        if to <= from {
            return Ok(());
        }
        let (start, end) = if count as u128 * 1_000_000_000 > duration.as_nanos() * 30 {
            (
                edit.start + output_time(from - edit.start, length),
                edit.start + output_time(to - edit.start, length),
            )
        } else {
            (from, to)
        };
        let take_cover = (from..to).contains(&cover);
        if start < end || take_cover {
            let frame = scaled(source, 4096)?;
            if take_cover {
                let cropped = edit.render(&frame);
                preview = Some(imageops::resize(
                    &cropped,
                    SIDE,
                    SIDE,
                    imageops::FilterType::Triangle,
                ));
            }
            output.push(start, end, || Ok(frame))?;
        }
        Ok(())
    })?;
    ensure!(
        output.total == length,
        "Не удалось собрать все кадры видео."
    );
    output.writer.write_end()?;
    Ok((
        output.writer.into_writer().into_inner(),
        preview.context("Не получилось выбрать обложку видео.")?,
        (cover - edit.start) as f64 / 1000.,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn avatar_mp4_has_square_output_silent_track_and_relative_cover() {
        let input = include_bytes!("../../../ui/stories/test-h264.mp4");
        let (proxy, fps, rate) = super::super::profile_preview(input).unwrap();
        assert_eq!(proxy.width, 64);
        assert!(estimate(1000, fps, rate) > 2000);
        let mut edit = Edit::new(1_300);
        edit.start = 200;
        edit.cover = 800;
        edit.flip();
        edit.rotate();
        let (bytes, cover, offset) = encode_profile(input, edit).unwrap();
        assert_eq!((cover.dimensions(), offset), ((800, 800), 0.6));
        let mp4 = mp4::Mp4Reader::read_header(Cursor::new(&bytes), bytes.len() as u64).unwrap();
        assert_eq!(mp4.tracks().len(), 1);
        let track = mp4.tracks().values().next().unwrap();
        assert_eq!((track.width(), track.height()), (800, 800));
        assert_eq!(track.duration(), Duration::from_millis(1100));
        assert!(track.sample_count() <= 33);
    }
    #[test]
    fn profile_video_caps_high_frame_rate_and_preserves_real_duration() {
        for n in 0..=288 {
            let boundary = (n * 1000 + 15) / 30;
            assert_eq!(output_time(boundary, 9600), boundary);
            if n > 0 {
                assert_eq!(output_time(boundary - 1, 9600), boundary);
            }
        }
        for end in [1, 999, 1000, 1205, 9600] {
            let mut prev = 0;
            let mut n = 0;
            for i in (0..end).step_by(8).chain([end]) {
                let at = output_time(i, end);
                assert!(at >= prev && at <= end);
                n += u64::from(at > prev);
                prev = at;
            }
            assert_eq!(prev, end);
            assert!(n <= (end * 30).div_ceil(1000));
        }
    }
}
