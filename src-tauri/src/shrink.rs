use crate::state::AppState;
use anyhow::{anyhow, bail, Result};
use hindsight_media::encoders::{self, Codec, Encoder};
use hindsight_media::probe::{probe, MediaInfo};
use hindsight_media::process::{self, Priority};
use hindsight_store::{Clip, ClipFilter, ClipKind};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager};

const WORTH_IT_MBPS: f64 = 8.0;
const KEEP_IF_BELOW: f64 = 0.85;
const SKIPPED: &str = "shrink-skipped";

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShrinkSummary {
    pub shrunk: usize,
    pub skipped: usize,
    pub saved_bytes: i64,
    pub failed: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShrinkProgress {
    pub done: usize,
    pub total: usize,
    pub saved_bytes: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShrinkInfo {
    pub encoder: Option<String>,
    pub candidates: usize,
    pub candidate_bytes: i64,
}

enum Outcome {
    Shrunk(i64),
    Skipped(&'static str),
}

fn encoder(state: &AppState) -> Option<Encoder> {
    let tools = state.tools.as_ref()?;
    [Codec::Av1, Codec::Hevc]
        .into_iter()
        .find_map(|c| encoders::hardware(tools, c))
}

fn label(e: &Encoder) -> String {
    let codec = match e.codec {
        Codec::Av1 => "AV1",
        Codec::Hevc => "HEVC",
        _ => "H.264",
    };
    format!("{codec} ({})", e.label)
}

fn quality_args(e: &Encoder, source_kbps: u32) -> Vec<String> {
    let nvenc = |cq: &str| {
        process::args([
            "-c:v", e.name, "-preset", "p5", "-tune", "hq", "-rc", "vbr", "-cq", cq, "-b:v", "0",
            "-spatial-aq", "1",
        ])
    };
    let mut a = match e.name {
        "av1_nvenc" => nvenc("33"),
        "hevc_nvenc" => nvenc("26"),
        _ => e.arguments((source_kbps / 2).max(4_000)),
    };
    if e.codec == Codec::Hevc {
        a.extend(process::args(["-tag:v", "hvc1"]));
    }
    a
}

fn shrinkable(c: &Clip) -> bool {
    matches!(c.kind, ClipKind::Clip | ClipKind::Recording)
        && !matches!(c.video_codec.as_deref(), Some("hevc" | "av1"))
        && c.path.to_lowercase().ends_with(".mp4")
        && Path::new(&c.path).is_file()
}

fn mbps(size: i64, duration_ms: i64) -> f64 {
    size as f64 * 8.0 / (duration_ms.max(1) as f64 / 1000.0) / 1e6
}

fn shrink_one(state: &AppState, e: &Encoder, c: &Clip) -> Result<Outcome> {
    if !shrinkable(c) {
        return Ok(Outcome::Skipped("not a clip that can be made smaller"));
    }
    let tools = state.tools.as_ref().ok_or_else(|| anyhow!("FFmpeg was not found."))?;
    let path = PathBuf::from(&c.path);
    let before = probe(tools, &path)?;
    let rate = mbps(before.size, before.duration_ms);
    if rate < WORTH_IT_MBPS {
        return Ok(Outcome::Skipped("already small"));
    }
    let tmp = path.with_extension("part.mp4");
    let mut a = process::args(["-hide_banner", "-nostdin", "-y", "-v", "error", "-i"]);
    a.push(c.path.clone());
    a.extend(process::args(["-map", "0", "-c", "copy"]));
    a.extend(quality_args(e, (rate * 1000.0) as u32));
    a.extend(process::args(["-movflags", "+faststart"]));
    a.push(tmp.to_string_lossy().into_owned());
    if let Err(err) = process::run(&tools.ffmpeg, &a, Priority::Background) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    let after = match probe(tools, &tmp) {
        Ok(i) => i,
        Err(err) => {
            let _ = std::fs::remove_file(&tmp);
            return Err(err);
        }
    };
    if let Some(why) = refuse(&before, &after) {
        let _ = std::fs::remove_file(&tmp);
        return Ok(Outcome::Skipped(why));
    }
    let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    state.media.forget(&path);
    if let Err(err) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        bail!("{} is in use. Close it and try again. ({err})", c.name);
    }
    if let (Some(t), Ok(f)) = (modified, std::fs::File::options().write(true).open(&path)) {
        let _ = f.set_modified(t);
    }
    state.store.set_probe(
        c.id,
        after.duration_ms,
        after.width,
        after.height,
        after.fps,
        after.size,
        after.video_codec.as_deref(),
        after.audio_codec.as_deref(),
        after.audio_tracks,
    )?;
    let saved = before.size - after.size;
    log::info!(
        "shrink: {} from {:.0} to {:.0} MB with {}",
        c.name,
        before.size as f64 / 1e6,
        after.size as f64 / 1e6,
        e.name
    );
    Ok(Outcome::Shrunk(saved))
}

fn refuse(before: &MediaInfo, after: &MediaInfo) -> Option<&'static str> {
    if (after.duration_ms - before.duration_ms).abs() > 250
        || after.audio_tracks != before.audio_tracks
        || (after.width, after.height) != (before.width, before.height)
    {
        return Some("the new file did not match the old one");
    }
    if after.size as f64 > before.size as f64 * KEEP_IF_BELOW {
        return Some("it would not get much smaller");
    }
    None
}

fn skipped(state: &AppState) -> Vec<i64> {
    state
        .store
        .get_value(SKIPPED)
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

fn remember_skip(state: &AppState, id: i64) {
    let mut ids = skipped(state);
    if !ids.contains(&id) {
        ids.push(id);
        let _ = state.store.set_value(SKIPPED, &serde_json::to_string(&ids).unwrap_or_default());
    }
}

pub fn shrink(app: &AppHandle, ids: &[i64]) -> Result<ShrinkSummary> {
    let state = app.state::<AppState>();
    let e = encoder(&state).ok_or_else(|| {
        anyhow!("Making clips smaller needs a graphics card that encodes AV1 or HEVC (NVIDIA GTX 10 series, AMD RX 5000, Intel Arc, or newer).")
    })?;
    let clips: Vec<Clip> = ids.iter().filter_map(|id| state.store.clip(*id).ok().flatten()).collect();
    let mut sum = ShrinkSummary::default();
    for (i, c) in clips.iter().enumerate() {
        let _ = app.emit(
            "shrink-progress",
            ShrinkProgress { done: i, total: clips.len(), saved_bytes: sum.saved_bytes, name: c.name.clone() },
        );
        match shrink_one(&state, &e, c) {
            Ok(Outcome::Shrunk(saved)) => {
                sum.shrunk += 1;
                sum.saved_bytes += saved;
            }
            Ok(Outcome::Skipped(why)) => {
                log::info!("shrink: kept {} as it is: {why}", c.name);
                remember_skip(&state, c.id);
                sum.skipped += 1;
            }
            Err(err) => {
                log::warn!("shrink: {} failed: {err}", c.name);
                sum.failed.push(format!("{}: {err}", c.name));
            }
        }
    }
    let _ = app.emit(
        "shrink-progress",
        ShrinkProgress { done: clips.len(), total: clips.len(), saved_bytes: sum.saved_bytes, name: String::new() },
    );
    state.library.changed();
    Ok(sum)
}

fn candidates(state: &AppState, days: u32) -> Vec<Clip> {
    let skip = skipped(state);
    let cutoff = hindsight_store::now_ms() - days as i64 * 86_400_000;
    let filter = ClipFilter { kinds: vec![ClipKind::Clip, ClipKind::Recording], ..Default::default() };
    state
        .store
        .clips(&filter)
        .unwrap_or_default()
        .into_iter()
        .filter(|c| {
            shrinkable(c)
                && !skip.contains(&c.id)
                && c.created_at <= cutoff
                && mbps(c.size, c.duration_ms) >= WORTH_IT_MBPS
        })
        .collect()
}

pub fn info(state: &AppState) -> ShrinkInfo {
    let all = candidates(state, 0);
    ShrinkInfo {
        encoder: encoder(state).map(|e| label(&e)),
        candidate_bytes: all.iter().map(|c| c.size).sum(),
        candidates: all.len(),
    }
}

pub fn all_candidates(state: &AppState) -> Vec<i64> {
    candidates(state, 0).into_iter().map(|c| c.id).collect()
}

pub fn run_auto(app: &AppHandle) {
    let state = app.state::<AppState>();
    let days = state.settings().storage.shrink_after_days;
    if days == 0 || encoder(&state).is_none() {
        return;
    }
    let idle = || {
        matches!(
            state.controller.status().state,
            crate::controller::CaptureState::Off | crate::controller::CaptureState::Waiting
        )
    };
    let list = candidates(&state, days);
    let mut done = 0;
    for c in list.iter().take(20) {
        if !idle() {
            log::info!("shrink: stopped, capture started");
            break;
        }
        if shrink(app, &[c.id]).is_ok_and(|s| s.shrunk > 0) {
            done += 1;
        }
    }
    if done > 0 {
        log::info!("shrink: made {done} older clips smaller");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(ms: i64, size: i64, tracks: i64) -> MediaInfo {
        MediaInfo { duration_ms: ms, size, audio_tracks: tracks, width: 2560, height: 1440, ..Default::default() }
    }

    #[test]
    fn a_new_file_must_match_and_be_much_smaller() {
        let old = info(15_000, 90_000_000, 3);
        assert_eq!(refuse(&old, &info(15_020, 45_000_000, 3)), None);
        assert!(refuse(&old, &info(15_000, 80_000_000, 3)).is_some());
        assert!(refuse(&old, &info(14_000, 40_000_000, 3)).is_some());
        assert!(refuse(&old, &info(15_000, 40_000_000, 1)).is_some());
        assert!(mbps(90_000_000, 15_000) > 40.0);
    }
}
