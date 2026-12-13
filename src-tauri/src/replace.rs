//! "Replace original": trims a clip in place. The trimmed file is written and checked
//! first; only then does the original go to the Recycle Bin. The clip keeps its row,
//! so its name, favorite, collections and game stay, and editor projects that use it
//! are moved to match the new file instead of silently pointing at other moments.

use crate::library::ClipView;
use crate::paths;
use crate::state::AppState;
use crate::trash::{recycle, Trashed};
use anyhow::{anyhow, bail, Context, Result};
use hindsight_media::{probe, trim, CancelToken, MediaInfo, Tools};
use hindsight_store::{Clip, ClipKind};
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// What replacing would do, shown before the user agrees.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplacePlan {
    /// Editor projects that use the clip and will be moved to match.
    pub projects: Vec<String>,
    /// Why it cannot be done, when it cannot.
    pub blocked: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Replaced {
    pub clip: ClipView,
    /// Ids of the editor projects that were moved to match.
    pub projects: Vec<i64>,
    /// Set when the original could not go to the Recycle Bin and was kept next to the clip.
    pub kept_original: Option<String>,
}

/// Seconds a part may reach past the kept piece and still count as inside it.
const SLACK: f64 = 0.02;

fn same_path(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.replace('/', "\\").to_lowercase();
    norm(a) == norm(b)
}

fn number(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

/// The parts of the source file a project uses, as (from, to) in seconds of the file.
fn used(doc: &Value, path: &str) -> Vec<(f64, f64)> {
    let items = |key: &str| {
        doc.get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|i| i.get("path").and_then(Value::as_str).is_some_and(|p| same_path(p, path)))
            .cloned()
            .collect::<Vec<_>>()
    };
    let mut out: Vec<(f64, f64)> =
        items("clips").iter().map(|c| (number(c, "in"), number(c, "out"))).collect();
    out.extend(items("music").iter().map(|m| {
        let from = number(m, "in");
        (from, from + number(m, "duration"))
    }));
    out
}

fn fits(parts: &[(f64, f64)], from: f64, to: f64) -> bool {
    parts.iter().all(|&(a, b)| a >= from - SLACK && b <= to + SLACK)
}

/// Moves every part that uses `path` to where the same moment is in the new file,
/// which starts `shift` seconds into the old one and is `length` seconds long.
fn retime(doc: &mut Value, path: &str, shift: f64, length: f64) -> bool {
    let round = |x: f64| (x * 1_000_000.0).round() / 1_000_000.0;
    let mut changed = false;
    for key in ["clips", "music"] {
        let Some(items) = doc.get_mut(key).and_then(Value::as_array_mut) else {
            continue;
        };
        for item in items.iter_mut() {
            if !item.get("path").and_then(Value::as_str).is_some_and(|p| same_path(p, path)) {
                continue;
            }
            let (start, end, duration) = (number(item, "in"), number(item, "out"), number(item, "duration"));
            let Some(o) = item.as_object_mut() else { continue };
            let from = round((start - shift).clamp(0.0, length));
            o.insert("in".into(), from.into());
            if key == "clips" {
                o.insert("out".into(), round((end - shift).clamp(from, length)).into());
            } else {
                o.insert("duration".into(), round(duration.min(length - from).max(0.0)).into());
            }
            if o.contains_key("sourceDuration") {
                o.insert("sourceDuration".into(), round(length).into());
            }
            changed = true;
        }
    }
    changed
}

fn usable(clip: &Clip, path: &Path) -> Result<()> {
    if clip.kind == ClipKind::Import {
        bail!("Hindsight never changes files you imported. Save the trim as a new clip instead.");
    }
    if !clip.probed {
        bail!("This clip is still being saved. Try again in a moment.");
    }
    if !path.is_file() {
        bail!("The file no longer exists: {}", clip.path);
    }
    Ok(())
}

/// Projects that use the clip: the ones that fit in [from, to] and the ones that do not.
fn projects_using(state: &AppState, path: &str, from: f64, to: f64) -> Result<(Vec<(i64, String)>, Vec<String>)> {
    let mut fit = Vec::new();
    let mut cut = Vec::new();
    for s in state.store.projects(100_000)? {
        let Some(p) = state.store.project(s.id)? else { continue };
        let parts = used(&p.doc, path);
        if parts.is_empty() {
            continue;
        }
        if fits(&parts, from, to) {
            fit.push((s.id, s.name));
        } else {
            cut.push(s.name);
        }
    }
    Ok((fit, cut))
}

fn cut_away(names: &[String]) -> String {
    let list = names.iter().map(|n| format!("\u{201c}{n}\u{201d}")).collect::<Vec<_>>().join(", ");
    let which = if names.len() == 1 { "An editor project uses" } else { "Editor projects use" };
    format!(
        "{which} parts of this clip that would be cut away: {list}. Save as a new clip instead, or change {} first.",
        if names.len() == 1 { "that project" } else { "those projects" }
    )
}

pub fn plan(state: &AppState, id: i64, in_ms: i64, out_ms: i64) -> Result<ReplacePlan> {
    let clip = state.store.clip(id)?.ok_or_else(|| anyhow!("The clip no longer exists."))?;
    let blocked = |why: String| Ok(ReplacePlan { projects: Vec::new(), blocked: Some(why) });
    if let Err(e) = usable(&clip, Path::new(&clip.path)) {
        return blocked(e.to_string());
    }
    if out_ms - in_ms < 100 {
        return blocked("The selection is too short.".into());
    }
    let (fit, cut) = projects_using(state, &clip.path, in_ms as f64 / 1000.0, out_ms as f64 / 1000.0)?;
    if !cut.is_empty() {
        return blocked(cut_away(&cut));
    }
    Ok(ReplacePlan { projects: fit.into_iter().map(|(_, n)| n).collect(), blocked: None })
}

/// The new file has to be the same video, only shorter.
fn check(before: &MediaInfo, after: &MediaInfo, wanted_ms: i64, extra_ms: i64) -> Result<()> {
    let problem = if after.video_codec.is_none() {
        Some("it has no video")
    } else if (after.width, after.height) != (before.width, before.height) {
        Some("its size is different")
    } else if after.audio_tracks != before.audio_tracks {
        Some("it does not have every audio track")
    } else if after.duration_ms < wanted_ms - 250 || after.duration_ms > wanted_ms + extra_ms + 250 {
        Some("its length is not what was asked for")
    } else {
        None
    };
    match problem {
        Some(why) => bail!("The trimmed file did not come out right ({why}), so the original was kept."),
        None => Ok(()),
    }
}

/// Removes the file when dropped, unless it was kept.
struct Scratch(Option<PathBuf>);

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Some(p) = self.0.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Puts `fresh` where `path` is and sends the old file to the Recycle Bin. The old file
/// is first renamed next to it, so if anything fails it is put straight back. Gives
/// where the old file stayed when the Recycle Bin did not take it.
fn swap_in(path: &Path, fresh: &Path, name: &str) -> Result<std::result::Result<Trashed, PathBuf>> {
    let dir = path.parent().context("The clip has no folder.")?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| "mp4".into());
    let backup = paths::unique(dir, &format!("{stem} (original)"), &ext);
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    if let Err(e) = std::fs::rename(path, &backup) {
        bail!("{name} is in use by another program, so it was not changed. Close it and try again. ({e})");
    }
    if let Err(e) = std::fs::rename(fresh, path) {
        if let Err(back) = std::fs::rename(&backup, path) {
            log::error!("replace: could not put {} back: {back}", path.display());
            bail!("The trim could not be saved, and the original is now {}. ({e})", backup.display());
        }
        bail!("The trim could not be saved, so the original was kept. ({e})");
    }
    if let (Some(t), Ok(f)) = (modified, std::fs::File::options().write(true).open(path)) {
        let _ = f.set_modified(t);
    }
    Ok(recycle(&backup).map_err(|e| {
        log::warn!("replace: the original stays at {}: {e}", backup.display());
        backup
    }))
}

/// Writes the kept piece next to the clip and checks it. Gives the new file (removed when
/// dropped), its length, and where it starts in the old file, all in seconds.
fn cut(
    tools: &Tools,
    path: &Path,
    in_ms: i64,
    out_ms: i64,
    lossless: bool,
    progress: impl FnMut(f64),
) -> Result<(Scratch, f64, f64)> {
    let before = probe(tools, path)?;
    let from = in_ms as f64 / 1000.0;
    // Where the kept piece really starts in the old file. Keeping the original
    // quality starts at the keyframe before `from`.
    let starts = if lossless { trim::first_frame(tools, path, Some(from))? } else { from };
    let dir = path.parent().context("The clip has no folder.")?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let fresh = paths::unique(dir, &format!("{stem} trimming.part"), "mp4");
    let scratch = Scratch(Some(fresh.clone()));
    trim::trim(tools, path, &before, in_ms, out_ms, lossless, &fresh, &CancelToken::default(), progress)?;
    let after = probe(tools, &fresh)?;
    let extra = ((from - starts) * 1000.0).round() as i64;
    check(&before, &after, out_ms - in_ms, extra.max(0))?;
    let length = after.duration_ms as f64 / 1000.0;
    let shift = starts - trim::first_frame(tools, &fresh, None)?;
    Ok((scratch, length, shift))
}

pub fn replace(
    state: &AppState,
    id: i64,
    in_ms: i64,
    out_ms: i64,
    lossless: bool,
    progress: impl FnMut(f64),
) -> Result<Replaced> {
    let clip = state.store.clip(id)?.ok_or_else(|| anyhow!("The clip no longer exists."))?;
    let path = PathBuf::from(&clip.path);
    usable(&clip, &path)?;
    let (from, to) = (in_ms as f64 / 1000.0, out_ms as f64 / 1000.0);
    let (_, lost) = projects_using(state, &clip.path, from, to)?;
    if !lost.is_empty() {
        bail!(cut_away(&lost));
    }
    let tools = state.library.tools()?;
    let (mut scratch, length, shift) = cut(tools, &path, in_ms, out_ms, lossless, progress)?;
    let fresh = scratch.0.clone().context("The trimmed file is missing.")?;

    // Every project must still fit in what was really kept.
    let (fit, lost) = projects_using(state, &clip.path, shift, shift + length)?;
    if !lost.is_empty() {
        bail!(cut_away(&lost));
    }

    let kept_original = {
        let _hold = state.library.hold();
        state.media.forget(&path);
        swap_in(&path, &fresh, &clip.name)?.err().map(|p| p.to_string_lossy().into_owned())
    };
    scratch.0 = None;
    state.media.replaced(&path);

    let after = probe(tools, &path)?;
    state.store.set_probe(
        id,
        after.duration_ms,
        after.width,
        after.height,
        after.fps,
        after.size,
        after.video_codec.as_deref(),
        after.audio_codec.as_deref(),
        after.audio_tracks,
    )?;
    state.store.set_trim(id, None)?;

    let mut moved = Vec::new();
    for (pid, _) in fit {
        let Some(mut p) = state.store.project(pid)? else { continue };
        if retime(&mut p.doc, &clip.path, shift, length) {
            let s = &p.summary;
            state.store.save_project(pid, &p.doc, s.duration_ms, s.clip_count, s.cover_clip)?;
            moved.push(pid);
        }
    }
    log::info!(
        "replace: {} trimmed in place to {:.2} s from {:.3} s, {} project(s) moved",
        clip.name,
        length,
        shift,
        moved.len()
    );
    state.library.changed();
    let clip = state.store.clip(id)?.ok_or_else(|| anyhow!("The clip no longer exists."))?;
    Ok(Replaced { clip: state.library.view(clip), projects: moved, kept_original })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const P: &str = r"C:\Videos\Hindsight\Clips\Game\Clip.mp4";

    fn ffmpeg() -> Option<Tools> {
        let ffmpeg = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"binaries\ffmpeg\ffmpeg.exe");
        ffmpeg.is_file().then_some(Tools { ffmpeg })
    }

    /// Every picture's time and checksum.
    fn pictures(tools: &Tools, path: &Path) -> Vec<(f64, String)> {
        use hindsight_media::process::{args, run_for_report, Priority};
        let a = args(["-hide_banner", "-copyts", "-i", &path.to_string_lossy(), "-map", "0:v:0", "-vf", "showinfo", "-f", "null", "-"]);
        run_for_report(&tools.ffmpeg, &a, Priority::Interactive)
            .unwrap()
            .lines()
            .filter(|l| l.contains(" n:"))
            .filter_map(|l| {
                let t = l.split("pts_time:").nth(1)?.split_whitespace().next()?.parse().ok()?;
                let sum = l.split("checksum:").nth(1)?.split_whitespace().next()?.to_string();
                Some((t, sum))
            })
            .collect()
    }

    fn between(all: &[(f64, String)], from: f64, to: f64) -> Vec<String> {
        all.iter().filter(|(t, _)| *t >= from - 0.01 && *t < to - 0.01).map(|(_, s)| s.clone()).collect()
    }

    /// The whole job on a real file: cut, check, move a project to match, swap the files.
    /// The project must show exactly the same pictures as before, from the new file.
    #[test]
    fn a_project_shows_the_same_pictures_after_the_clip_is_replaced() {
        use hindsight_media::process::{args, run, Priority};
        let Some(tools) = ffmpeg() else { return };
        let dir = std::env::temp_dir().join(format!("hindsight replace whole {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("Clip.mp4");
        let a = args([
            "-hide_banner", "-v", "error", "-y",
            "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=10",
            "-f", "lavfi", "-i", "sine=f=440:d=10",
            "-f", "lavfi", "-i", "sine=f=880:d=10",
            "-map", "0", "-map", "1", "-map", "2",
            "-c:v", "libx264", "-g", "60", "-keyint_min", "60", "-sc_threshold", "0",
            "-pix_fmt", "yuv420p", "-c:a", "aac",
            &clip.to_string_lossy(),
        ]);
        run(&tools.ffmpeg, &a, Priority::Interactive).unwrap();
        let path = clip.to_string_lossy().into_owned();
        let old = pictures(&tools, &clip);
        let project = json!({
            "clips": [{"path": path, "in": 3.5, "out": 6.0, "sourceDuration": 10.0}],
            "music": [{"path": path, "in": 4.0, "duration": 2.0, "sourceDuration": 10.0}]
        });

        // Keeping the original quality starts at the keyframe at 2 s, not at 3 s.
        let (scratch, length, shift) = cut(&tools, &clip, 3000, 7000, true, |_| {}).unwrap();
        let fresh = scratch.0.clone().unwrap();
        assert!(fits(&used(&project, &path), shift, shift + length));
        let mut moved = project.clone();
        assert!(retime(&mut moved, &path, shift, length));
        let (a, b) = (number(&moved["clips"][0], "in"), number(&moved["clips"][0], "out"));
        assert!(a > 1.0 && a < 2.0, "the part starts at {a}");
        let before = between(&old, 3.5, 6.0);
        assert_eq!(before.len(), 75);
        assert_eq!(between(&pictures(&tools, &fresh), a, b), before, "the same pictures, from the new file");
        assert!((number(&moved["music"][0], "in") - (4.0 - shift)).abs() < 1e-5);
        assert!((number(&moved["clips"][0], "sourceDuration") - length).abs() < 1e-5);

        // A new encode starts right at 3 s.
        let (again, length2, shift2) = cut(&tools, &clip, 3000, 7000, false, |_| {}).unwrap();
        assert!((shift2 - 3.0).abs() < 0.02, "starts at {shift2}");
        assert!((length2 - 4.0).abs() < 0.1, "lasts {length2}");
        drop(again);

        let binned = swap_in(&clip, &fresh, "Clip").unwrap().expect("the original went to the Recycle Bin");
        assert!(!fresh.exists());
        assert_eq!(between(&pictures(&tools, &clip), a, b), before, "the clip's own file now holds the cut");
        let files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(files.len(), 1, "only the clip is left: {files:?}");
        binned.restore().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn doc() -> Value {
        json!({
            "clips": [
                {"path": P, "in": 3.5, "out": 5.0, "sourceDuration": 10.0, "speed": 1},
                {"path": r"C:\other.mp4", "in": 0.0, "out": 9.0, "sourceDuration": 9.0},
                {"path": "c:/videos/hindsight/clips/game/clip.mp4", "in": 6.0, "out": 7.0, "sourceDuration": 10.0}
            ],
            "music": [{"path": P, "in": 4.0, "duration": 2.0, "sourceDuration": 10.0}],
            "texts": []
        })
    }

    #[test]
    fn finds_every_part_of_a_project_that_uses_the_file() {
        let parts = used(&doc(), P);
        assert_eq!(parts, vec![(3.5, 5.0), (6.0, 7.0), (4.0, 6.0)]);
        assert!(fits(&parts, 3.0, 7.0));
        assert!(!fits(&parts, 4.0, 7.0), "the first part starts before the cut");
        assert!(!fits(&parts, 3.0, 6.5), "a part ends after the cut");
        assert!(used(&json!({"clips": []}), P).is_empty());
    }

    #[test]
    fn moves_parts_to_the_same_moment_in_the_new_file() {
        let mut d = doc();
        // The new file starts 1.927 s into the old one and is 5.14 s long.
        assert!(retime(&mut d, P, 1.927, 5.14));
        let c = &d["clips"];
        assert!((c[0]["in"].as_f64().unwrap() - 1.573).abs() < 1e-9);
        assert!((c[0]["out"].as_f64().unwrap() - 3.073).abs() < 1e-9);
        assert_eq!(c[0]["sourceDuration"], json!(5.14));
        assert_eq!(c[1]["in"], json!(0.0), "other files are left alone");
        assert_eq!(c[1]["sourceDuration"], json!(9.0));
        assert!((c[2]["in"].as_f64().unwrap() - 4.073).abs() < 1e-9);
        let m = &d["music"][0];
        assert!((m["in"].as_f64().unwrap() - 2.073).abs() < 1e-9);
        assert_eq!(m["duration"], json!(2.0));
        assert!(!retime(&mut json!({"clips": []}), P, 1.0, 2.0));
    }

    #[test]
    fn a_new_file_must_be_the_same_video_only_shorter() {
        let info = |ms, tracks, w| MediaInfo {
            duration_ms: ms,
            width: w,
            height: 1080,
            audio_tracks: tracks,
            video_codec: Some("h264".into()),
            ..Default::default()
        };
        let before = info(30_000, 2, 1920);
        assert!(check(&before, &info(4_000, 2, 1920), 4_000, 0).is_ok());
        assert!(check(&before, &info(5_100, 2, 1920), 4_000, 1_000).is_ok(), "the keyframe start adds time");
        assert!(check(&before, &info(4_000, 1, 1920), 4_000, 0).is_err(), "a lost audio track");
        assert!(check(&before, &info(4_000, 2, 1280), 4_000, 0).is_err());
        assert!(check(&before, &info(1_000, 2, 1920), 4_000, 0).is_err());
        assert!(check(&before, &info(30_000, 2, 1920), 4_000, 0).is_err());
    }

    #[test]
    fn the_new_file_takes_the_place_of_the_old_one_which_goes_to_the_recycle_bin() {
        let dir = std::env::temp_dir().join(format!("hindsight replace {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("Clip 2026-12-13.mp4");
        let fresh = dir.join("Clip 2026-12-13 trimming.part.mp4");
        std::fs::write(&clip, b"the whole clip").unwrap();
        std::fs::write(&fresh, b"the trimmed part").unwrap();
        let binned = swap_in(&clip, &fresh, "Clip").unwrap().expect("the original went to the Recycle Bin");
        assert_eq!(std::fs::read(&clip).unwrap(), b"the trimmed part");
        assert!(!fresh.exists());
        let original = dir.join("Clip 2026-12-13 (original).mp4");
        assert!(!original.exists());
        // It can be put back from the Recycle Bin, whole.
        binned.restore().unwrap();
        assert_eq!(std::fs::read(&original).unwrap(), b"the whole clip");
        std::fs::remove_file(&original).unwrap();

        // When the new file cannot be moved in, the original stays as it was.
        let missing = dir.join("gone.part.mp4");
        assert!(swap_in(&clip, &missing, "Clip").is_err());
        assert_eq!(std::fs::read(&clip).unwrap(), b"the trimmed part");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn names_the_projects_that_stop_it() {
        assert!(cut_away(&["Montage".into()]).contains("An editor project uses"));
        assert!(cut_away(&["A".into(), "B".into()]).contains("those projects"));
    }
}
