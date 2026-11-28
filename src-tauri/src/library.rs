use crate::media::MediaRegistry;
use crate::state::AppState;
use crate::trash::{recycle, Trashed};
use anyhow::{anyhow, bail, Result};
use hindsight_engine::encode::VideoCodec;
use hindsight_engine::mux::WrittenFile;
use hindsight_engine::session::SessionInfo;
use hindsight_media::{probe, MediaInfo, Tools};
use hindsight_store::{now_ms, Clip, ClipKind, NewClip, Store};
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};

pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "mov", "mkv", "webm", "avi", "m4v", "ts", "flv", "wmv",
];

pub struct Library {
    app: AppHandle,
    pub store: Arc<Store>,
    tools: Option<Tools>,
    media: Arc<MediaRegistry>,
    deleted: Mutex<Vec<(u64, Vec<(Clip, Option<Trashed>)>)>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipView {
    #[serde(flatten)]
    pub clip: Clip,
    pub token: String,
    pub missing: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub added: Vec<i64>,
    pub failed: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Deleted {
    pub count: usize,
    pub undo: Option<u64>,
    pub errors: Vec<String>,
}

fn codec_name(c: VideoCodec) -> &'static str {
    match c {
        VideoCodec::H264 => "h264",
        VideoCodec::Hevc => "hevc",
    }
}

fn file_stem(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Untitled".into())
}

impl Library {
    pub fn new(
        app: AppHandle,
        store: Arc<Store>,
        tools: Option<Tools>,
        media: Arc<MediaRegistry>,
    ) -> Self {
        Self {
            app,
            store,
            tools,
            media,
            deleted: Mutex::new(Vec::new()),
        }
    }

    pub fn changed(&self) {
        let _ = self.app.emit("library-changed", ());
    }

    pub fn view(&self, clip: Clip) -> ClipView {
        let path = Path::new(&clip.path);
        ClipView {
            token: self.media.register(path),
            missing: !path.exists(),
            clip,
        }
    }

    pub fn tools(&self) -> Result<&Tools> {
        self.tools
            .as_ref()
            .ok_or_else(|| anyhow!("FFmpeg is missing. Reinstall Hindsight to restore it."))
    }

    pub fn add_capture(
        &self,
        path: &Path,
        kind: ClipKind,
        game: Option<String>,
        written: &WrittenFile,
        info: Option<&SessionInfo>,
    ) -> Result<Clip> {
        let clip = self.store.add_clip(&NewClip {
            path: path.to_string_lossy().into_owned(),
            name: file_stem(path),
            kind,
            game,
            created_at: now_ms(),
            duration_ms: written.duration_ms as i64,
            width: info.map_or(0, |i| i.width as i64),
            height: info.map_or(0, |i| i.height as i64),
            fps: info.map_or(0.0, |i| i.fps as f64),
            size: written.bytes as i64,
            video_codec: info.map(|i| codec_name(i.codec).to_string()),
            audio_codec: info
                .filter(|i| !i.audio_tracks.is_empty())
                .map(|_| "aac".to_string()),
            audio_tracks: info.map_or(0, |i| i.audio_tracks.len() as i64),
            project_id: None,
            probed: info.is_some(),
        })?;
        self.changed();
        Ok(clip)
    }

    pub fn begin_recording(
        &self,
        path: &Path,
        game: Option<String>,
        info: &SessionInfo,
    ) -> Result<i64> {
        let clip = self.store.add_clip(&NewClip {
            path: path.to_string_lossy().into_owned(),
            name: file_stem(path),
            kind: ClipKind::Recording,
            game,
            created_at: now_ms(),
            duration_ms: 0,
            width: info.width as i64,
            height: info.height as i64,
            fps: info.fps as f64,
            size: 0,
            video_codec: Some(codec_name(info.codec).into()),
            audio_codec: None,
            audio_tracks: info.audio_tracks.len() as i64,
            project_id: None,
            probed: false,
        })?;
        Ok(clip.id)
    }

    pub fn finish_recording(
        &self,
        row: Option<i64>,
        path: &Path,
        written: &WrittenFile,
        info: &SessionInfo,
    ) -> Result<()> {
        match row {
            Some(id) => self.store.set_probe(
                id,
                written.duration_ms as i64,
                info.width as i64,
                info.height as i64,
                info.fps as f64,
                written.bytes as i64,
                Some(codec_name(info.codec)),
                (!info.audio_tracks.is_empty()).then_some("aac"),
                info.audio_tracks.len() as i64,
            )?,
            None => {
                self.add_capture(path, ClipKind::Recording, None, written, Some(info))?;
            }
        }
        self.changed();
        Ok(())
    }

    pub fn discard_recording(&self, id: i64) {
        let _ = self.store.remove_clips(&[id]);
        self.changed();
    }

    pub fn add_file(
        &self,
        path: &Path,
        kind: ClipKind,
        game: Option<String>,
        project: Option<i64>,
    ) -> Result<Clip> {
        let info = probe(self.tools()?, path)?;
        if info.video_codec.is_none() {
            bail!("The file contains no video.");
        }
        let created = std::fs::metadata(path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or_else(now_ms);
        self.store.add_clip(&NewClip {
            path: path.to_string_lossy().into_owned(),
            name: file_stem(path),
            kind,
            game,
            created_at: if kind == ClipKind::Import { created } else { now_ms() },
            duration_ms: info.duration_ms,
            width: info.width,
            height: info.height,
            fps: info.fps,
            size: info.size,
            video_codec: info.video_codec,
            audio_codec: info.audio_codec,
            audio_tracks: info.audio_tracks,
            project_id: project,
            probed: true,
        })
    }

    pub fn import(&self, files: &[PathBuf]) -> ImportResult {
        let mut result = ImportResult {
            added: Vec::new(),
            failed: Vec::new(),
        };
        for f in files {
            match self.add_file(f, ClipKind::Import, None, None) {
                Ok(c) => result.added.push(c.id),
                Err(e) => result.failed.push(format!(
                    "{}: {e}",
                    f.file_name().unwrap_or_default().to_string_lossy()
                )),
            }
        }
        if !result.added.is_empty() {
            self.changed();
        }
        result
    }

    pub fn delete(&self, ids: &[i64], delete_files: bool) -> Result<Deleted> {
        let mut gone = Vec::new();
        let mut trashed = HashMap::new();
        let mut errors = Vec::new();
        for id in ids {
            let Some(c) = self.store.clip(*id)? else {
                continue;
            };
            let path = Path::new(&c.path);
            if delete_files && c.kind != ClipKind::Import && path.exists() {
                match recycle(path) {
                    Ok(t) => {
                        trashed.insert(*id, t);
                    }
                    Err(e) => {
                        errors.push(format!("{}: {e}", c.name));
                        continue;
                    }
                }
            }
            gone.push(*id);
        }
        let mut batch = Vec::new();
        for c in self.store.remove_clips(&gone)? {
            self.media.forget(Path::new(&c.path));
            let file = trashed.remove(&c.id);
            batch.push((c, file));
        }
        self.changed();
        let undo = (!batch.is_empty()).then(|| {
            let mut deleted = self.deleted.lock();
            let id = deleted.last().map_or(1, |(n, _)| n + 1);
            deleted.push((id, batch));
            if deleted.len() > 10 {
                deleted.remove(0);
            }
            id
        });
        Ok(Deleted {
            count: gone.len(),
            undo,
            errors,
        })
    }

    pub fn undo_delete(&self, id: u64) -> Result<usize> {
        let batch = {
            let mut deleted = self.deleted.lock();
            let at = deleted.iter().position(|(n, _)| *n == id);
            at.map(|i| deleted.remove(i).1)
        };
        let Some(batch) = batch else {
            bail!("It is too late to undo this here. Look in the Recycle Bin.");
        };
        let mut restored = 0;
        let mut errors = Vec::new();
        for (clip, file) in batch {
            let result = file
                .map_or(Ok(()), |f| f.restore())
                .and_then(|()| self.store.restore_clip(&clip));
            match result {
                Ok(()) => restored += 1,
                Err(e) => errors.push(format!("{}: {e}", clip.name)),
            }
        }
        self.changed();
        if !errors.is_empty() {
            bail!("{}", errors.join("\n"));
        }
        Ok(restored)
    }

    pub fn probe_clip(&self, id: i64) -> Result<MediaInfo> {
        let c = self
            .store
            .clip(id)?
            .ok_or_else(|| anyhow!("The clip no longer exists."))?;
        let info = probe(self.tools()?, Path::new(&c.path))?;
        self.store.set_probe(
            id,
            info.duration_ms,
            info.width,
            info.height,
            info.fps,
            info.size,
            info.video_codec.as_deref(),
            info.audio_codec.as_deref(),
            info.audio_tracks,
        )?;
        Ok(info)
    }

    pub fn rescan(&self, root: &Path) -> Result<usize> {
        let mut added = 0;
        let kinds = [
            ("Clips", ClipKind::Clip),
            ("Recordings", ClipKind::Recording),
            ("Exports", ClipKind::Export),
        ];
        for (folder, kind) in kinds {
            let base = root.join(folder);
            for file in video_files(&base) {
                if self.store.clip_by_path(&file.to_string_lossy())?.is_some() {
                    continue;
                }
                let game = file
                    .parent()
                    .filter(|p| *p != base)
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .filter(|_| kind != ClipKind::Export);
                match self.add_file(&file, kind, game, None) {
                    Ok(_) => added += 1,
                    Err(e) => log::warn!("rescan skipped {}: {e}", file.display()),
                }
            }
        }
        if added > 0 {
            self.changed();
        }
        Ok(added)
    }

    fn recover(&self, started: i64) {
        let Ok(all) = self.store.clips(&Default::default()) else {
            return;
        };
        for c in all
            .into_iter()
            .filter(|c| !c.probed && c.created_at < started)
        {
            let path = PathBuf::from(&c.path);
            if !path.exists() {
                let _ = self.store.remove_clips(&[c.id]);
            } else if let Err(e) = self.probe_clip(c.id) {
                log::warn!("could not recover {}: {e}", c.path);
            } else {
                log::info!("recovered {}", c.path);
            }
        }
    }
}

fn video_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p
                .extension()
                .map(|x| x.to_string_lossy().to_lowercase())
                .is_some_and(|x| VIDEO_EXTENSIONS.contains(&x.as_str()))
            {
                out.push(p);
            }
        }
    }
    out
}

fn remove_partial_files(root: &Path) {
    let hour = std::time::Duration::from_secs(3600);
    for folder in ["Clips", "Recordings", "Exports"] {
        let mut stack = vec![root.join(folder)];
        while let Some(d) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&d) else {
                continue;
            };
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                let ours = name.ends_with(".mp4.part")
                    || name.ends_with(".webm.part")
                    || name.ends_with(".part.mp4");
                let old = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age > hour);
                if ours && old {
                    log::info!("removing abandoned {}", p.display());
                    let _ = std::fs::remove_file(p);
                }
            }
        }
    }
}

pub fn start_maintenance(app: &AppHandle) {
    let app = app.clone();
    let started = now_ms();
    let _ = std::thread::Builder::new()
        .name("maintenance".into())
        .spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(4));
            let state = app.state::<AppState>();
            hindsight_engine::ring::remove_stale_segments(&state.paths.buffer());
            remove_partial_files(&state.paths.library(&state.settings()));
            state.library.recover(started);
            state.media.prune_cache();
            crate::storage::run_cleanup(&app, false);
            crate::shrink::run_auto(&app);
            state.library.changed();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(30 * 60));
                if !state.controller.game_in_focus() {
                    crate::storage::run_cleanup(&app, false);
                    crate::shrink::run_auto(&app);
                }
            }
        });
}
