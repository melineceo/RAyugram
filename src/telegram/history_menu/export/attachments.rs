use super::network::{Origin, Takeout};
use super::{Job, Kind, Options, output::Stage, record::Record};
use crate::telegram::media::FileDownload;
use anyhow::{Result, ensure};
use grammers_client::media::{Document, Photo, PhotoSize};
use grammers_tl_types::enums as e;
use serde_json::{Value, json};
use std::{io::ErrorKind, path::Path};
use tokio::io::AsyncWriteExt;

const UNAVAILABLE: &str = "(File unavailable, please try again later)";
const OMITTED: &str = "(File not included. Change data exporting settings to download.)";
const TOO_BIG: &str = "(File exceeds maximum size. Change data exporting settings to download.)";

pub(super) fn policy(opt: &Options, kind: Kind, size: u64) -> Option<&'static str> {
    if size == 0 {
        Some(UNAVAILABLE)
    } else if !opt.media[kind as usize] {
        Some(OMITTED)
    } else if size > opt.max_bytes() {
        Some(TOO_BIG)
    } else {
        None
    }
}

fn document_kind(attributes: &[e::DocumentAttribute]) -> Kind {
    use e::DocumentAttribute as A;
    if attributes
        .iter()
        .any(|a| matches!(a, A::Sticker(_) | A::CustomEmoji(_)))
    {
        return Kind::Sticker;
    }
    if attributes.iter().any(|a| matches!(a, A::Animated)) {
        return Kind::Gif;
    }
    for attr in attributes {
        match attr {
            A::Audio(a) if a.voice => return Kind::Voice,
            A::Video(v) => {
                return if v.round_message {
                    Kind::Round
                } else {
                    Kind::Video
                };
            }
            _ => {}
        }
    }
    Kind::File
}

fn dimensions(photo: &PhotoSize) -> Option<(i32, i32)> {
    match photo {
        PhotoSize::Size(p) => Some((p.width, p.height)),
        PhotoSize::Cached(p) => Some((p.width, p.height)),
        PhotoSize::Progressive(p) => Some((p.width, p.height)),
        _ => None,
    }
}

fn file_name(raw: &str, id: i64) -> String {
    // Never accept separators, URI fragments, device names, NTFS streams
    // or bidi overrides as part of a media path. Keep the original in JSON.
    let safe = crate::telegram::safe_file_name(raw, id).replace(
        [
            '\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}', '\u{202e}', '\u{2066}', '\u{2067}',
            '\u{2068}', '\u{2069}',
        ],
        "_",
    );
    let dos = safe
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let port = dos.strip_prefix("LPT").or_else(|| dos.strip_prefix("COM"));
    if matches!(
        dos.as_str(),
        "CON" | "AUX" | "NUL" | "PRN" | "CONIN$" | "CONOUT$"
    ) || port.is_some_and(|p| p.chars().count() == 1 && "0123456789¹²³".contains(p))
    {
        format!("_{safe}")
    } else {
        safe
    }
}

#[derive(Default)]
pub(super) struct Files {
    counters: [usize; 7],
}

struct Item {
    kind: Kind,
    size: u64,
    name: String,
    source: Option<FileDownload>,
    thumb: Option<PhotoSize>,
}

impl Files {
    fn name(&mut self, kind: Kind, date: i32, mime: &str) -> String {
        let (counter, prefix) = match kind {
            Kind::Photo => (Kind::Photo, "photo"),
            Kind::Video => (Kind::Video, "video"),
            Kind::Voice => (Kind::Voice, "audio"),
            _ => (Kind::File, "file"),
        };
        let count = &mut self.counters[counter as usize];
        *count += 1;
        let ext = match kind {
            Kind::Photo => "jpg",
            Kind::Voice if mime == "audio/mp3" => "mp3",
            Kind::Voice => "ogg",
            _ if mime == "application/x-tgsticker" => "tgs",
            _ => mime_guess::get_mime_extensions_str(mime)
                .and_then(|items| items.first().copied())
                .unwrap_or(if kind == Kind::Video {
                    "mov"
                } else {
                    "unknown"
                }),
        };
        let stamp = chrono::DateTime::from_timestamp(date.into(), 0)
            .unwrap()
            .with_timezone(&chrono::Local)
            .format("%d-%m-%Y_%H-%M-%S");
        format!("{prefix}_{count}@{stamp}.{ext}")
    }

    fn describe(
        &mut self,
        record: &mut Record,
        data: &e::MessageMedia,
        limit: u64,
    ) -> Option<Item> {
        let v = &mut record.value;
        match data {
            e::MessageMedia::Photo(raw) if raw.ttl_seconds.is_none() => {
                let photo = Photo::from_raw_media(raw.clone());
                let size = photo.size().unwrap_or_default() as u64;
                let name = self.name(Kind::Photo, record.date, "image/jpeg");
                v["photo_file_size"] = json!(size);
                if raw.spoiler {
                    v["media_spoiler"] = json!(true);
                }
                if let Some((w, h)) = photo
                    .thumbs()
                    .iter()
                    .max_by_key(|p| p.size())
                    .and_then(dimensions)
                {
                    v["width"] = json!(w);
                    v["height"] = json!(h);
                }
                Some(Item {
                    kind: Kind::Photo,
                    size,
                    name,
                    source: FileDownload::new(&photo, limit).ok(),
                    thumb: None,
                })
            }
            e::MessageMedia::Document(raw) if raw.ttl_seconds.is_none() => {
                let Some(e::Document::Document(doc)) = &raw.document else {
                    v["file"] = json!(UNAVAILABLE);
                    return None;
                };
                let media = Document::from_raw_media(raw.clone());
                let kind = document_kind(&doc.attributes);
                let size = doc.size.max(0) as u64;
                let name = if let Some(original) = media.name().filter(|n| !n.is_empty()) {
                    v["file_name"] = json!(original);
                    file_name(original, doc.id)
                } else {
                    self.name(kind, record.date, &doc.mime_type)
                };
                v["file_size"] = json!(size);
                v["mime_type"] = json!(doc.mime_type);
                if raw.spoiler {
                    v["media_spoiler"] = json!(true);
                }
                match kind {
                    Kind::Sticker => v["media_type"] = json!("sticker"),
                    Kind::Voice => v["media_type"] = json!("voice_message"),
                    Kind::Video => v["media_type"] = json!("video_file"),
                    Kind::Round => v["media_type"] = json!("video_message"),
                    Kind::Gif => v["media_type"] = json!("animation"),
                    _ => {}
                }
                for attr in &doc.attributes {
                    use e::DocumentAttribute as A;
                    match attr {
                        A::Sticker(s) => v["sticker_emoji"] = json!(s.alt),
                        A::Audio(a) => {
                            if !a.voice {
                                v["media_type"] = json!("audio_file");
                                if let Some(title) = &a.title {
                                    v["title"] = json!(title);
                                }
                                if let Some(name) = &a.performer {
                                    v["performer"] = json!(name);
                                }
                            }
                            v["duration_seconds"] = json!(a.duration);
                        }
                        A::Video(x) => {
                            v["width"] = json!(x.w);
                            v["height"] = json!(x.h);
                            v["duration_seconds"] = json!(x.duration as i32);
                        }
                        A::ImageSize(x) => {
                            v["width"] = json!(x.w);
                            v["height"] = json!(x.h);
                        }
                        _ => {}
                    }
                }
                let thumb = media
                    .thumbs()
                    .into_iter()
                    .filter(|p| dimensions(p).is_some())
                    .max_by_key(PhotoSize::size);
                Some(Item {
                    kind,
                    size,
                    name,
                    source: FileDownload::new(&media, limit).ok(),
                    thumb,
                })
            }
            _ => None,
        }
    }

    pub async fn write(
        &mut self,
        client: &impl Takeout,
        origin: Origin<'_>,
        job: &Job,
        stage: &Stage,
        record: &mut Record,
        media: &e::MessageMedia,
    ) -> Result<()> {
        let Some(mut item) = self.describe(record, media, job.options.max_bytes()) else {
            return Ok(());
        };
        let field = if item.kind == Kind::Photo {
            "photo"
        } else {
            "file"
        };
        let status = policy(&job.options, item.kind, item.size);
        let path = if let Some(reason) = status {
            reason.to_owned()
        } else {
            download(client, origin, job, stage, &mut item).await?
        };
        record.value[field] = json!(path);
        if let Some(thumb) = item.thumb.take() {
            let size = thumb.size() as u64;
            record.value["thumbnail_file_size"] = json!(size);
            let mut photo = Item {
                kind: item.kind,
                size,
                name: format!("{}_thumb.jpg", item.name),
                source: FileDownload::new(&thumb, job.options.max_bytes()).ok(),
                thumb: None,
            };
            let thumbnail = if path.starts_with('(') {
                path
            } else {
                download(client, origin, job, stage, &mut photo).await?
            };
            record.value["thumbnail"] = Value::String(thumbnail);
        }
        Ok(())
    }
}

pub(super) fn create_file(
    stage: &Stage,
    kind: Kind,
    name: &str,
) -> Result<(String, std::fs::File)> {
    let p = Path::new(name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    let suffix = p
        .extension()
        .map_or_else(String::new, |v| format!(".{}", v.to_string_lossy()));
    for index in 0..100000 {
        let name = if index == 0 {
            name.to_owned()
        } else {
            format!("{stem} ({index}){suffix}")
        };
        let relative = format!("{}/{name}", kind.folder());
        match stage.create(&relative) {
            Ok(file) => return Ok((relative, file)),
            Err(e)
                if e.downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == ErrorKind::AlreadyExists) =>
            {
                continue;
            }
            Err(e) => return Err(e),
        }
    }
    anyhow::bail!("Не удалось сохранить вложение.")
}

async fn read_chunk(
    client: &impl Takeout,
    origin: Origin<'_>,
    source: &mut FileDownload,
) -> Result<Part> {
    use grammers_mtsender::InvocationError;
    // A single retry at this offset. Telegram may return the very same
    // expired reference, which must not cause an infinite download loop.
    for attempt in 0..2 {
        match client.file_part(source, origin.session).await {
            Ok(Some(bytes)) => return Ok(Part::Data(bytes)),
            Ok(None) => return Ok(Part::End),
            Err(InvocationError::Rpc(e))
                if matches!(
                    e.name.as_str(),
                    "LOCATION_INVALID" | "VERSION_INVALID" | "LOCATION_NOT_AVAILABLE"
                ) =>
            {
                break;
            }
            Err(InvocationError::Rpc(e))
                if e.code == 400 && e.name.starts_with("FILE_REFERENCE_") =>
            {
                if attempt != 0 {
                    break;
                }
                let Some(media) = origin.refresh(client).await? else {
                    break;
                };
                let matched = match media {
                    e::MessageMedia::Photo(p) if matches!(&p.photo, Some(e::Photo::Photo(_))) => {
                        source.refresh_export(&Photo::from_raw_media(p))
                    }
                    e::MessageMedia::Document(d)
                        if matches!(&d.document, Some(e::Document::Document(_))) =>
                    {
                        let doc = Document::from_raw_media(d);
                        source.refresh_export(&doc)
                            || doc
                                .thumbs()
                                .iter()
                                .any(|thumb| source.refresh_export(thumb))
                    }
                    _ => false,
                };
                if !matched {
                    break;
                }
            }
            Err(e) => return Err(super::network::server_error(e)),
        }
    }
    Ok(Part::Unavailable)
}

enum Part {
    Data(Vec<u8>),
    End,
    Unavailable,
}

async fn download(
    client: &impl Takeout,
    origin: Origin<'_>,
    job: &Job,
    stage: &Stage,
    item: &mut Item,
) -> Result<String> {
    let Some(source) = item.source.as_mut() else {
        return Ok(UNAVAILABLE.into());
    };
    let (relative, file) = create_file(stage, item.kind, &item.name)?;
    let destination = stage.root().join(&relative);
    let mut file = tokio::fs::File::from_std(file);
    let mut done = 0u64;
    let skip = job.control.begin_file(item.name.clone(), item.size);
    struct Clear<'a>(&'a super::Control);
    impl Drop for Clear<'_> {
        fn drop(&mut self) {
            self.0.update(|p| p.file = None);
        }
    }
    let _clear = Clear(&job.control);
    let skipped = loop {
        job.control.check()?;
        let part = tokio::select! {
            biased;
            _ = skip.notified() => break true,
            result = read_chunk(client, origin, source) => result?,
        };
        match part {
            Part::Data(chunk) => {
                done += chunk.len() as u64;
                ensure!(
                    done <= item.size && done <= job.options.max_bytes(),
                    "Изменился размер файла."
                );
                file.write_all(&chunk).await?;
                job.control.update(|p| {
                    if let Some(f) = p.file.as_mut() {
                        f.bytes = done;
                    }
                });
            }
            Part::End => break false,
            Part::Unavailable => break true,
        }
    };
    file.flush().await?;
    drop(file);
    if skipped || done != item.size {
        std::fs::remove_file(destination)?;
        return Ok(UNAVAILABLE.into());
    }
    crate::storage::downloads::mark_downloaded(&destination);
    job.control.update(|p| {
        p.files += 1;
        p.bytes += done;
    });
    Ok(relative)
}
