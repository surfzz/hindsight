use crate::state::AppState;
use anyhow::{anyhow, bail, Context, Result};
use hindsight_media::{assets, probe, CancelToken, MediaInfo, Tools};
use parking_lot::{Condvar, Mutex};
use serde::Serialize;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::http::{header, Request, Response, StatusCode};
use tauri::{AppHandle, Emitter, Manager, UriSchemeResponder};

const CHUNK: u64 = 2 * 1024 * 1024;

pub struct MediaRegistry {
    cache: PathBuf,
    tools: Option<Tools>,
    files: Mutex<HashMap<String, PathBuf>>,
    /// How many times a file was replaced in place this session. It goes into the
    /// token, so the window asks again instead of showing what it kept of the old file.
    generations: Mutex<HashMap<String, u32>>,
    probes: Mutex<HashMap<String, MediaInfo>>,
    busy: Mutex<HashSet<PathBuf>>,
    done: Condvar,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedMedia {
    pub token: String,
    pub path: String,
    pub name: String,
    pub info: MediaInfo,
    pub proxied: bool,
}

fn stamp(path: &Path) -> u64 {
    let mut h = DefaultHasher::new();
    if let Ok(m) = std::fs::metadata(path) {
        m.len().hash(&mut h);
        if let Ok(t) = m.modified() {
            t.hash(&mut h);
        }
    }
    h.finish()
}

fn token_for(path: &Path) -> String {
    let mut h = DefaultHasher::new();
    path.to_string_lossy().to_lowercase().hash(&mut h);
    format!("{:016x}", h.finish())
}

impl MediaRegistry {
    pub fn new(cache: PathBuf, tools: Option<Tools>) -> Self {
        Self {
            cache,
            tools,
            files: Mutex::default(),
            generations: Mutex::default(),
            probes: Mutex::default(),
            busy: Mutex::default(),
            done: Condvar::new(),
        }
    }

    pub fn register(&self, path: &Path) -> String {
        let base = token_for(path);
        let token = match self.generations.lock().get(&base) {
            Some(n) => format!("{base}r{n}"),
            None => base,
        };
        self.files
            .lock()
            .entry(token.clone())
            .or_insert_with(|| path.to_path_buf());
        token
    }

    fn resolve(&self, token: &str) -> Result<PathBuf> {
        self.files
            .lock()
            .get(token)
            .cloned()
            .ok_or_else(|| anyhow!("unknown media"))
    }

    fn tools(&self) -> Result<&Tools> {
        self.tools.as_ref().ok_or_else(|| anyhow!("FFmpeg is missing"))
    }

    fn cache_file(&self, folder: &str, path: &Path, suffix: &str) -> PathBuf {
        self.cache.join(folder).join(format!(
            "{}-{:016x}{suffix}",
            token_for(path),
            stamp(path)
        ))
    }

    fn build(&self, out: PathBuf, make: impl FnOnce(&Path) -> Result<()>) -> Result<PathBuf> {
        {
            let mut busy = self.busy.lock();
            loop {
                if out.exists() {
                    return Ok(out);
                }
                if !busy.contains(&out) {
                    busy.insert(out.clone());
                    break;
                }
                self.done.wait(&mut busy);
            }
        }
        let result = make(&out);
        self.busy.lock().remove(&out);
        self.done.notify_all();
        result.map(|_| out)
    }

    pub fn info(&self, path: &Path) -> Result<MediaInfo> {
        let key = format!("{}-{:016x}", token_for(path), stamp(path));
        if let Some(i) = self.probes.lock().get(&key) {
            return Ok(i.clone());
        }
        let info = probe(self.tools()?, path)?;
        self.probes.lock().insert(key, info.clone());
        Ok(info)
    }

    pub fn thumbnail(&self, token: &str) -> Result<PathBuf> {
        let path = self.resolve(token)?;
        let out = self.cache_file("thumbs", &path, ".jpg");
        self.build(out, |out| {
            let at = self.info(&path).map(|i| i.duration_ms / 2).unwrap_or(0);
            assets::thumbnail(
                self.tools()?,
                &path,
                at.min(60_000),
                out,
                hindsight_media::process::Priority::Background,
            )
        })
    }

    pub fn filmstrip(&self, token: &str, frames: u32) -> Result<PathBuf> {
        let path = self.resolve(token)?;
        let frames = frames.clamp(4, 120);
        let out = self.cache_file("strips", &path, &format!("-{frames}.jpg"));
        self.build(out, |out| {
            let info = self.info(&path)?;
            assets::filmstrip(self.tools()?, &path, &info, frames, out).map(|_| ())
        })
    }

    pub fn waveform(&self, token: &str, track: Option<u32>) -> Result<PathBuf> {
        let path = self.resolve(token)?;
        let name = track.map_or("both".to_string(), |t| t.to_string());
        let out = self.cache_file("waves", &path, &format!("-{name}.bin"));
        self.build(out, |out| assets::waveform(self.tools()?, &path, track, out))
    }

    pub fn audio(&self, token: &str, track: u32) -> Result<PathBuf> {
        let path = self.resolve(token)?;
        let out = self.cache_file("audio", &path, &format!("-{track}.m4a"));
        self.build(out, |out| {
            assets::extract_audio(self.tools()?, &path, track, out)
        })
    }

    pub fn prepare(&self, app: &AppHandle, path: &Path, hevc: bool) -> Result<PreparedMedia> {
        if !path.is_file() {
            bail!("The file no longer exists: {}", path.display());
        }
        let token = self.register(path);
        let info = self.info(path)?;
        let direct = info.playable() || (hevc && info.maybe_playable());
        let mut proxied = false;
        if !direct && info.video_codec.is_some() {
            let out = self.cache_file("proxies", path, ".mp4");
            let (app, t) = (app.clone(), token.clone());
            self.build(out, |out| {
                let mut last = -1i32;
                assets::proxy(
                    self.tools()?,
                    path,
                    &info,
                    out,
                    &CancelToken::default(),
                    |p| {
                        let percent = (p * 100.0) as i32;
                        if percent != last {
                            last = percent;
                            let _ = app.emit("proxy-progress", (t.clone(), percent));
                        }
                    },
                )
            })?;
            proxied = true;
        }
        Ok(PreparedMedia {
            token,
            path: path.to_string_lossy().into_owned(),
            name: path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            info,
            proxied,
        })
    }

    fn playable(&self, token: &str) -> Result<PathBuf> {
        let path = self.resolve(token)?;
        let proxy = self.cache_file("proxies", &path, ".mp4");
        Ok(if proxy.exists() { proxy } else { path })
    }

    pub fn forget(&self, path: &Path) {
        let token = token_for(path);
        self.files.lock().retain(|t, _| !t.starts_with(&token));
        for folder in ["thumbs", "strips", "waves", "audio", "proxies"] {
            let Ok(entries) = std::fs::read_dir(self.cache.join(folder)) else {
                continue;
            };
            for e in entries.flatten() {
                if e.file_name().to_string_lossy().starts_with(&token) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }

    /// The file at `path` now has other contents: drop what was kept of the old one.
    pub fn replaced(&self, path: &Path) {
        self.forget(path);
        *self.generations.lock().entry(token_for(path)).or_insert(0) += 1;
    }

    pub fn prune_cache(&self) {
        const LIMIT: u64 = 3 * 1024 * 1024 * 1024;
        let mut all = Vec::new();
        let mut total = 0u64;
        for folder in ["strips", "waves", "audio", "proxies", "thumbs"] {
            let Ok(entries) = std::fs::read_dir(self.cache.join(folder)) else {
                continue;
            };
            for e in entries.flatten() {
                if let Ok(m) = e.metadata() {
                    if e.file_name().to_string_lossy().contains(".tmp.") {
                        let _ = std::fs::remove_file(e.path());
                        continue;
                    }
                    total += m.len();
                    all.push((m.modified().ok(), m.len(), e.path()));
                }
            }
        }
        if total <= LIMIT {
            return;
        }
        all.sort();
        for (_, size, path) in all {
            if total <= LIMIT * 3 / 4 {
                break;
            }
            if std::fs::remove_file(path).is_ok() {
                total -= size;
            }
        }
    }

    pub fn cache_bytes(&self) -> u64 {
        let mut total = 0;
        for folder in ["strips", "waves", "audio", "proxies", "thumbs"] {
            if let Ok(entries) = std::fs::read_dir(self.cache.join(folder)) {
                total += entries
                    .flatten()
                    .filter_map(|e| e.metadata().ok())
                    .map(|m| m.len())
                    .sum::<u64>();
            }
        }
        total
    }

    pub fn clear_cache(&self) {
        for folder in ["strips", "waves", "audio", "proxies", "thumbs"] {
            let _ = std::fs::remove_dir_all(self.cache.join(folder));
        }
        self.probes.lock().clear();
    }
}

fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .as_deref()
    {
        Some("mp4" | "m4v" | "mov") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mkv") => "video/x-matroska",
        Some("mp3") => "audio/mpeg",
        Some("m4a" | "aac") => "audio/mp4",
        Some("wav") => "audio/wav",
        Some("ogg" | "opus") => "audio/ogg",
        Some("flac") => "audio/flac",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png" | "apng") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        _ => "application/octet-stream",
    }
}

type Body = Response<Cow<'static, [u8]>>;

fn plain(status: StatusCode, text: &str) -> Body {
    Response::builder()
        .status(status)
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Cow::Owned(text.as_bytes().to_vec()))
        .unwrap_or_default()
}

pub fn handle(app: &AppHandle, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let response = match respond(&app, &request) {
            Ok(r) => r,
            Err(e) => {
                log::debug!("media {}: {e}", request.uri());
                plain(StatusCode::NOT_FOUND, &e.to_string())
            }
        };
        responder.respond(response);
    });
}

fn respond(app: &AppHandle, request: &Request<Vec<u8>>) -> Result<Body> {
    let state = app
        .try_state::<AppState>()
        .ok_or_else(|| anyhow!("not ready"))?;
    let media: Arc<MediaRegistry> = state.media.clone();
    let path = request.uri().path().trim_start_matches('/').to_string();
    let parts: Vec<&str> = path.split('/').collect();
    let number = |i: usize, d: u32| parts.get(i).and_then(|s| s.parse().ok()).unwrap_or(d);
    match parts.as_slice() {
        ["play", token, ..] => serve(&media.playable(token)?, request, false),
        ["file", token, ..] => serve(&media.resolve(token)?, request, false),
        ["thumb", token, ..] => serve(&media.thumbnail(token)?, request, true),
        ["strip", token, ..] => serve(&media.filmstrip(token, number(2, 20))?, request, true),
        ["wave", token, "both"] => serve(&media.waveform(token, None)?, request, true),
        ["wave", token, ..] => serve(&media.waveform(token, Some(number(2, 0)))?, request, true),
        ["audio", token, ..] => serve(&media.audio(token, number(2, 0))?, request, false),
        ["image", token, ..] => whole(&media.resolve(token)?),
        _ => bail!("unknown path"),
    }
}

/// Pictures are read in one go by the editor, so they come whole rather
/// than in the chunks a video player asks for.
const IMAGE_LIMIT: u64 = 200 * 1024 * 1024;

fn whole(path: &Path) -> Result<Body> {
    let len = std::fs::metadata(path).context("The file cannot be opened")?.len();
    if len > IMAGE_LIMIT {
        bail!("The picture is too big");
    }
    let data = std::fs::read(path).context("The file cannot be opened")?;
    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type(path))
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(header::CACHE_CONTROL, "no-cache")
        .body(Cow::Owned(data))?)
}

fn parse_range(value: &str, len: u64) -> Option<(u64, u64)> {
    let (a, b) = value.strip_prefix("bytes=")?.split_once('-')?;
    let (start, end) = match (a.trim(), b.trim()) {
        ("", n) => (len.saturating_sub(n.parse().ok()?), len.checked_sub(1)?),
        (s, "") => (s.parse().ok()?, len.checked_sub(1)?),
        (s, e) => (s.parse().ok()?, e.parse::<u64>().ok()?.min(len.checked_sub(1)?)),
    };
    (start <= end && start < len).then_some((start, end))
}

fn serve(path: &Path, request: &Request<Vec<u8>>, cacheable: bool) -> Result<Body> {
    let mut file = File::open(path).context("The file cannot be opened")?;
    let len = file.metadata()?.len();
    let mut builder = Response::builder()
        .header(header::CONTENT_TYPE, content_type(path))
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(
            header::CACHE_CONTROL,
            if cacheable { "max-age=600" } else { "no-cache" },
        );
    let range = request
        .headers()
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok());
    let (start, end) = match range {
        Some(r) => match parse_range(r, len) {
            Some((s, e)) => (s, e.min(s + CHUNK - 1)),
            None => {
                return Ok(builder
                    .status(StatusCode::RANGE_NOT_SATISFIABLE)
                    .header(header::CONTENT_RANGE, format!("bytes */{len}"))
                    .body(Cow::Borrowed(&[][..]))?)
            }
        },
        None if len > CHUNK * 4 => {
            (0, CHUNK - 1)
        }
        None => {
            let mut data = Vec::with_capacity(len as usize);
            file.read_to_end(&mut data)?;
            return Ok(builder
                .status(StatusCode::OK)
                .body(Cow::Owned(data))?);
        }
    };
    let mut data = vec![0u8; (end - start + 1) as usize];
    file.seek(SeekFrom::Start(start))?;
    file.read_exact(&mut data)?;
    builder = builder
        .status(StatusCode::PARTIAL_CONTENT)
        .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{len}"))
        .header(header::CONTENT_LENGTH, data.len());
    Ok(builder.body(Cow::Owned(data))?)
}

#[cfg(test)]
mod tests {
    use super::parse_range;

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-", 100), Some((0, 99)));
        assert_eq!(parse_range("bytes=10-19", 100), Some((10, 19)));
        assert_eq!(parse_range("bytes=-10", 100), Some((90, 99)));
        assert_eq!(parse_range("bytes=90-500", 100), Some((90, 99)));
        assert_eq!(parse_range("bytes=100-", 100), None);
        assert_eq!(parse_range("bytes=0-", 0), None);
        assert_eq!(parse_range("items=0-1", 100), None);
    }
}
