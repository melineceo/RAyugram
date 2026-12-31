use std::{collections::VecDeque, future::Future, sync::Arc, time::Duration};

use anyhow::{Context, Result, ensure};
use grammers_client::{
    Client,
    media::{Downloadable, Media},
};
use grammers_session::types::PeerRef;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::Mutex,
    task::{JoinHandle, JoinSet},
    time::timeout,
};

use super::super::{current_message_media, media};

const PART: u64 = media::MAX_DOWNLOAD_PART_SIZE as u64;
const CACHE_PARTS: usize = 16;

type PartReader = Arc<dyn Fn(u64) -> std::io::Result<Arc<Vec<u8>>> + Send + Sync>;

impl std::fmt::Debug for Stream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stream")
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

pub(crate) struct Stream {
    pub(crate) url: String,
    size: u64,
    reader: PartReader,
    server: JoinHandle<()>,
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.server.abort();
    }
}

struct Source {
    disk: Option<crate::storage::cache::Source>,
    client: Client,
    peer: Option<PeerRef>,
    message: i32,
    id: i64,
    size: u64,
    state: Mutex<SourceState>,
}

struct SourceState {
    file: Media,
    parts: VecDeque<(u64, Arc<Vec<u8>>)>,
}

impl Source {
    async fn part(&self, offset: u64) -> Result<Arc<Vec<u8>>> {
        let mut state = self.state.lock().await;
        if let Some(index) = state.parts.iter().position(|(key, _)| *key == offset) {
            let entry = state.parts.remove(index).unwrap();
            let bytes = entry.1.clone();
            state.parts.push_back(entry);
            return Ok(bytes);
        }
        use crate::storage::cache::Part;
        let part = Part::Range(offset);
        if let Some(disk) = &self.disk
            && let Some(bytes) = disk.read(part).await
            && bytes.len() as u64 == self.size.saturating_sub(offset).min(PART)
        {
            return Ok(state.remember(offset, bytes));
        }
        let range =
            media::DownloadRange::new(offset, PART as u32).context("Неверная позиция видео")?;
        let fetch = |file: &Media| {
            let location = file.to_raw_input_location();
            let dc = file.dc_id();
            async move {
                let location = location.ok_or(grammers_mtsender::InvocationError::Dropped(
                    "no file location",
                ))?;
                media::fetch_file_range(&self.client, location, dc, range).await
            }
        };
        let bytes = match fetch(&state.file).await {
            Err(error) if self.message > 0 && media::expired_file_reference(&error) => {
                state.file = current_message_media(&self.client, self.peer, self.message, self.id)
                    .await
                    .map_err(anyhow::Error::msg)?;
                fetch(&state.file).await?
            }
            result => result?,
        };
        ensure!(
            bytes.len() as u64 == (self.size - offset).min(PART),
            "Неполная часть видео"
        );
        if let Some(disk) = &self.disk {
            disk.queue(part, &bytes);
        }
        Ok(state.remember(offset, bytes))
    }
}

impl SourceState {
    fn remember(&mut self, offset: u64, bytes: Vec<u8>) -> Arc<Vec<u8>> {
        let bytes = Arc::new(bytes);
        if self.parts.len() >= CACHE_PARTS {
            self.parts.pop_front();
        }
        self.parts.push_back((offset, bytes.clone()));
        bytes
    }
}

impl Stream {
    pub(super) async fn start(
        client: Client,
        peer: Option<PeerRef>,
        message: i32,
        id: i64,
        file: Media,
        size: u64,
        mime: &'static str,
        extension: &'static str,
        disk: Option<crate::storage::cache::Source>,
    ) -> Result<Self> {
        let source = Arc::new(Source {
            disk,
            client,
            peer,
            message,
            id,
            size,
            state: Mutex::new(SourceState {
                file,
                parts: VecDeque::new(),
            }),
        });
        Self::listen(size, mime, extension, move |offset| {
            let source = source.clone();
            async move { source.part(offset).await }
        })
        .await
    }

    pub(crate) async fn listen<F, Fut>(
        size: u64,
        mime: &'static str,
        extension: &'static str,
        part: F,
    ) -> Result<Self>
    where
        F: Fn(u64) -> Fut + Clone + Sync + Send + 'static,
        Fut: Future<Output = Result<Arc<Vec<u8>>>> + Send + 'static,
    {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let address = listener.local_addr()?;
        let path = format!("/{}.{}", uuid::Uuid::new_v4().simple(), extension);
        let url = format!("http://{address}{path}");
        // Native sample extraction can fail on valid short AVC movies. The
        // software fallback reads through the same authenticated part cache.
        // Only a dedicated decoding thread may wait for an individual part.
        let reader = {
            let part = part.clone();
            let handle = tokio::runtime::Handle::current();
            Arc::new(move |offset| {
                let fetch = part(offset);
                let (tx, rx) = std::sync::mpsc::sync_channel(1);
                let job = handle.spawn(async move {
                    let _ = tx.send(fetch.await);
                });
                match rx.recv_timeout(Duration::from_secs(12)) {
                    Ok(result) => result.map_err(std::io::Error::other),
                    Err(_) => {
                        job.abort();
                        Err(std::io::ErrorKind::TimedOut.into())
                    }
                }
            }) as PartReader
        };
        let server = tokio::spawn(async move {
            let mut connections = JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept(), if connections.len() < 8 => {
                        let Ok((socket, _)) = accepted else { break };
                        let (path, part) = (path.clone(), part.clone());
                        connections.spawn(async move { let _ = serve(socket, &path, size, mime, part).await; });
                    }
                    _ = connections.join_next(), if !connections.is_empty() => {}
                }
            }
        });
        Ok(Self {
            url,
            server,
            size,
            reader,
        })
    }

    pub(in crate::telegram) fn samples(&self) -> (impl std::io::Read + std::io::Seek, u64) {
        (
            SampleReader {
                pos: 0,
                size: self.size,
                read: self.reader.clone(),
                cached: None,
            },
            self.size,
        )
    }
}

async fn serve<F, Fut>(socket: TcpStream, path: &str, size: u64, mime: &str, part: F) -> Result<()>
where
    F: Fn(u64) -> Fut,
    Fut: Future<Output = Result<Arc<Vec<u8>>>>,
{
    use tokio::io::AsyncReadExt;
    let mut input = BufReader::new(socket);
    let header = timeout(Duration::from_secs(5), async {
        let mut header = Vec::new();
        let mut limited = (&mut input).take(8192);
        loop {
            let start = header.len();
            if limited.read_until(b'\n', &mut header).await? == 0 {
                break;
            }
            if &header[start..] == b"\r\n" {
                break;
            }
        }
        Ok::<_, std::io::Error>(header)
    })
    .await??;
    let socket = input.get_mut();
    let header = std::str::from_utf8(&header)?;
    let mut lines = header.lines();
    let mut request = lines.next().unwrap_or_default().split_ascii_whitespace();
    let is_head = request
        .next()
        .filter(|method| matches!(*method, "HEAD" | "GET"))
        .map(|method| method == "HEAD");
    if request.next() != Some(path) || is_head.is_none() || !header.ends_with("\r\n\r\n") {
        socket
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await?;
        return Ok(());
    }
    let raw = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("Range"));
    let whole = raw.is_none();
    let Some((mut start, end)) = (if let Some((_, raw)) = raw {
        parse_range(raw.trim(), size)
    } else {
        Some((0, size))
    }) else {
        socket.write_all(format!("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{size}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).await?;
        return Ok(());
    };
    let status = if whole {
        "200 OK"
    } else {
        "206 Partial Content"
    };
    let range = if whole {
        String::new()
    } else {
        format!("Content-Range: bytes {start}-{}/{size}\r\n", end - 1)
    };
    socket.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\n{range}Connection: close\r\nCache-Control: no-store\r\n\r\n", end - start).as_bytes()).await?;
    if is_head == Some(true) {
        return Ok(());
    }
    while start < end {
        let base = start / PART * PART;
        let bytes = timeout(Duration::from_secs(45), part(base)).await??;
        let take = (base + PART).min(end);
        let range = (start - base) as usize..(take - base) as usize;
        let bytes = bytes.get(range).context("Неполная часть видео")?;
        timeout(Duration::from_secs(10), socket.write_all(bytes)).await??;
        start = take;
    }
    Ok(())
}

fn parse_range(value: &str, size: u64) -> Option<(u64, u64)> {
    let (first, last) = value.strip_prefix("bytes=")?.split_once('-')?;
    if first.is_empty() {
        let count = last.parse::<u64>().ok()?;
        return (count > 0).then_some((size.saturating_sub(count), size));
    }
    let start = first.parse::<u64>().ok()?;
    let end = if last.is_empty() {
        size
    } else {
        last.parse::<u64>().ok()?.saturating_add(1).min(size)
    };
    (start < end).then_some((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn serves_only_the_requested_range_before_downloading_the_rest() {
        let size = PART * 4;
        let offsets = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = offsets.clone();
        let stream = Stream::listen(size, "video/mp4", "mp4", move |offset| {
            seen.lock().unwrap().push(offset);
            std::future::ready(Ok(Arc::new(vec![(offset / PART) as u8; PART as usize])))
        })
        .await
        .unwrap();
        let client = reqwest::Client::new();
        assert_eq!(client.head(&stream.url).send().await.unwrap().status(), 200);
        assert!(offsets.lock().unwrap().is_empty());
        let response = client
            .get(&stream.url)
            .header("Range", "bytes=-4")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 206);
        assert_eq!(response.bytes().await.unwrap().as_ref(), [3, 3, 3, 3]);
        assert_eq!(*offsets.lock().unwrap(), [PART * 3]);
    }
}

struct SampleReader {
    pos: u64,
    size: u64,
    read: PartReader,
    cached: Option<(u64, Arc<Vec<u8>>)>,
}
impl std::io::Read for SampleReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.size || buf.is_empty() {
            return Ok(0);
        }
        let base = self.pos / PART * PART;
        if self
            .cached
            .as_ref()
            .is_none_or(|(offset, _)| *offset != base)
        {
            self.cached = Some((base, (self.read)(base)?));
        }
        let (_, part) = self.cached.as_ref().unwrap();
        let start = (self.pos - base) as usize;
        let src = part
            .get(start..)
            .filter(|slice| !slice.is_empty())
            .ok_or(std::io::ErrorKind::UnexpectedEof)?;
        let len = src
            .len()
            .min(buf.len())
            .min((self.size - self.pos) as usize);
        buf[..len].copy_from_slice(&src[..len]);
        self.pos += len as u64;
        Ok(len)
    }
}
impl std::io::Seek for SampleReader {
    fn seek(&mut self, from: std::io::SeekFrom) -> std::io::Result<u64> {
        use std::io::SeekFrom;
        let next = match from {
            SeekFrom::Start(v) => Some(v),
            SeekFrom::End(v) => self.size.checked_add_signed(v),
            SeekFrom::Current(v) => self.pos.checked_add_signed(v),
        };
        self.pos = next.ok_or(std::io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}

#[test]
fn sample_reader_reuses_parts_and_can_seek_from_end() {
    use std::io::{Read, Seek, SeekFrom};
    let requests = Arc::new(std::sync::Mutex::new(Vec::new()));
    let records = requests.clone();
    let mut reader = SampleReader {
        pos: 0,
        size: PART + 3,
        read: Arc::new(move |n| {
            records.lock().unwrap().push(n);
            Ok(Arc::new(if n == 0 {
                vec![2; PART as usize]
            } else {
                vec![3, 4, 5]
            }))
        }),
        cached: None,
    };
    reader.seek(SeekFrom::End(-4)).unwrap();
    let mut buf = [0; 4];
    reader.read_exact(&mut buf).unwrap();
    assert_eq!(buf, [2, 3, 4, 5]);
    assert_eq!(reader.read(&mut buf).unwrap(), 0);
    reader.seek(SeekFrom::Current(-2)).unwrap();
    assert_eq!(reader.read(&mut buf).unwrap(), 2);
    assert_eq!(*requests.lock().unwrap(), vec![0, PART]);
    assert!(reader.seek(SeekFrom::End(-((PART + 4) as i64))).is_err());
}
